// SPDX-License-Identifier: AGPL-3.0-or-later
//! Reading the index: tasks through [`TaskView`], queries with sorting and grouping, search,
//! the built-in lists (agenda, inbox, projects, views).

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::Index;
use super::blockers::Blocker;
use super::derived::{fold, words};
use super::links::LinkTarget;
use super::order::{self, CompletedAt, GroupOrder, OrderKeys};
use super::record::{FileEntry, TaskRecord};
use super::tree::{FileTree, Progress, RelatedTask};
use crate::ids::{NoteId, TaskId};
use crate::model::{DateValue, Priority, TaskStatus};
use crate::paths::VaultPath;
use crate::project::Project;
use crate::query::ast::date_serde;
use crate::query::{
    Comparison, DateAnchor, DateField, DateSpec, Expr, Group, ParseError, ProjectRef, Query,
    ResolvedQuery, SortKey, TaskView, Term, parse,
};

/// A task in the index, readable through [`TaskView`].
#[derive(Debug, Clone)]
pub struct TaskRef<'a> {
    index: &'a Index,
    entry: &'a FileEntry,
    position: usize,
    task: &'a TaskRecord,
    /// The viewer's zone, in which its dates fall on days (R-3.2.5): UTC until
    /// [`TaskRef::in_zone`] says otherwise.
    zone: TimeZone,
    /// Computed on first use: most queries never ask.
    projects: OnceCell<Vec<ProjectRef<'a>>>,
    links: OnceCell<Vec<&'a str>>,
    /// Its note's task tree (R-3.2.32), looked up once per note: every status read goes
    /// through it (R-3.2.41).
    tree: Option<&'a FileTree>,
}

/// A note's tasks with its index entry and task tree at hand ([`Index::note_tasks`]).
#[derive(Clone, Copy)]
pub(crate) struct NoteTasks<'a> {
    index: &'a Index,
    entry: &'a FileEntry,
    tree: Option<&'a FileTree>,
}

impl<'a> NoteTasks<'a> {
    /// The task at `position`, as [`Index::task`] reads it.
    pub(crate) fn task(&self, position: usize) -> Option<TaskRef<'a>> {
        self.entry
            .tasks
            .get(position)
            .map(|t| TaskRef::in_tree(self.index, self.entry, self.tree, position, t))
    }
}

impl<'a> TaskRef<'a> {
    /// The task at `position` of `entry`, its note's tree already looked up.
    fn in_tree(
        index: &'a Index,
        entry: &'a FileEntry,
        tree: Option<&'a FileTree>,
        position: usize,
        task: &'a TaskRecord,
    ) -> Self {
        Self {
            tree,
            index,
            entry,
            position,
            task,
            zone: TimeZone::UTC,
            projects: OnceCell::new(),
            links: OnceCell::new(),
        }
    }

    /// The task this one is a subtask of, as a task of the index (R-3.2.32).
    pub(super) fn parent(&self) -> Option<Self> {
        let position = self.task.parent?;
        let task = self.entry.tasks.get(position)?;
        Some(Self::in_tree(
            self.index, self.entry, self.tree, position, task,
        ))
    }

    /// The index the task is in.
    pub(super) fn index(&self) -> &'a Index {
        self.index
    }

    /// Whether the task counts as open (R-3.2.41): its checkbox is open and no task above it is
    /// done or cancelled.
    pub(super) fn status_open(&self) -> bool {
        self.settled().status == TaskStatus::Open
    }

    /// The checkbox status, as the line has it, whatever the tasks above it are (R-3.2.41).
    #[must_use]
    pub fn checkbox(&self) -> TaskStatus {
        self.task.status
    }

    /// The nearest done or cancelled task above this open one, which closes it with itself
    /// (R-3.2.41); `None` for a closed task, and for one with only open tasks above it.
    fn closer(&self) -> Option<&'a TaskRecord> {
        if self.task.status != TaskStatus::Open {
            return None;
        }
        let p = self.tree()?.closer(self.position)?;
        self.entry.tasks.get(p)
    }

    /// Whether a done or cancelled task above this open one closes it (R-3.2.41).
    #[must_use]
    pub fn closed_by_ancestor(&self) -> bool {
        self.closer().is_some()
    }

    /// The task whose status and completion this one counts with (R-3.2.41): the task that
    /// closes it, else itself. The one place the rule is read; every status and completion
    /// accessor goes through it, so queries, counts and rows never disagree.
    fn settled(&self) -> &'a TaskRecord {
        self.closer().unwrap_or(self.task)
    }

    /// A subtask that counts as done or cancelled in the tree of an open top-level task
    /// (R-3.2.41, R-3.10.18): a ticked subtask of an open parent, or a task closed with one. A
    /// list's status choice goes by the top-level task, so "To do" shows it under its parent and
    /// "Done" leaves it to To do (assumed 2026-12-01, not confirmed).
    #[must_use]
    pub fn closed_in_open_tree(&self) -> bool {
        !self.status_open()
            && self.task.parent.is_some_and(|p| p < self.position)
            && self.tree().is_some_and(|t| {
                self.entry
                    .tasks
                    .get(t.root(self.position))
                    .is_some_and(|r| r.status == TaskStatus::Open)
            })
    }

    /// The title (the line without tokens).
    pub(super) fn title_text(&self) -> &'a str {
        &self.task.title
    }

    /// The `@blocked-by` values, trimmed, each once (R-3.1.70).
    pub(super) fn blocker_values(&self) -> &'a [String] {
        &self.task.blocked_by
    }

    /// The task as a viewer in `zone` sees it: its dates on that zone's days (R-3.2.5,
    /// R-3.1.62).
    #[must_use]
    pub fn in_zone(mut self, zone: &TimeZone) -> Self {
        self.zone = zone.clone();
        self
    }

    /// `@due` as written.
    #[must_use]
    pub fn due_value(&self) -> Option<DateValue> {
        self.task.due
    }

    /// `@due`'s local date and time in the task's zone (R-3.1.62): a floating time as written.
    #[must_use]
    pub fn due_local(&self) -> Option<(Date, Option<jiff::civil::Time>)> {
        self.task.due.map(|d| d.local(&self.zone))
    }

    /// The in-between status the task shows (R-3.1.65): its `@status` as the vault's statuses
    /// spell it, else as written; `None` without one and on a task that counts as done or
    /// cancelled (R-3.2.41).
    #[must_use]
    pub fn shown_status(&self) -> Option<&'a str> {
        if !self.status_open() {
            return None;
        }
        let token = self.task.status_token.as_deref()?;
        Some(crate::model::status_spelling(
            &self.index.config.statuses,
            token,
        ))
    }

    /// `@cancelled`'s date, when it has one; a task a closed task above it closes has that
    /// task's (R-3.2.41).
    #[must_use]
    pub fn cancelled(&self) -> Option<Date> {
        self.settled().cancelled.map(|d| d.local_date(&self.zone))
    }

    /// When the task was completed: `@done`, else `@cancelled` (R-3.2.25).
    #[must_use]
    pub fn completed(&self) -> Option<Date> {
        self.done().or_else(|| self.cancelled())
    }

    /// `@done`'s local date and time in the task's zone (R-3.1.62): an instant in the zone, a
    /// date without a time, a floating time as written.
    #[must_use]
    pub fn done_local(&self) -> Option<(Date, Option<jiff::civil::Time>)> {
        self.settled().done.map(|d| d.local(&self.zone))
    }

    /// `@cancelled`'s local date and time in the task's zone, as [`Self::done_local`].
    #[must_use]
    pub fn cancelled_local(&self) -> Option<(Date, Option<jiff::civil::Time>)> {
        self.settled().cancelled.map(|d| d.local(&self.zone))
    }

    /// When the task was completed, to the minute where the value has a time: `@done`, else
    /// `@cancelled`, in the task's zone (R-3.2.25, R-3.1.62).
    #[must_use]
    pub fn completed_at(&self) -> Option<CompletedAt> {
        self.done_local().or_else(|| self.cancelled_local())
    }

    fn project_refs(&self) -> &[ProjectRef<'a>] {
        self.projects.get_or_init(|| self.compute_projects())
    }

    fn link_names(&self) -> &[&'a str] {
        self.links.get_or_init(|| self.compute_links())
    }

    fn compute_projects(&self) -> Vec<ProjectRef<'a>> {
        let index = self.index;
        let project = index.task_project(&self.entry.path, self.position);
        index
            .project_chain(project)
            .into_iter()
            .map(|p| ProjectRef {
                key: p.key.as_str(),
                title: &p.title,
                closed: p.is_closed(),
            })
            .collect()
    }

    fn compute_links(&self) -> Vec<&'a str> {
        link_names(self.index, self.entry, Some(self.position))
    }

    fn tree(&self) -> Option<&'a FileTree> {
        self.tree
    }

    /// The task at `position` in this task's note, as a neighbour in its tree.
    fn related_at(&self, position: usize) -> Option<RelatedTask> {
        let t = self.entry.tasks.get(position)?;
        Some(RelatedTask {
            line: t.line,
            id: t.id.clone(),
            title: t.title.clone(),
            status: t.status,
        })
    }

    /// The task this one is a subtask of, if any (R-3.2.32).
    #[must_use]
    pub fn parent_task(&self) -> Option<RelatedTask> {
        self.related_at(self.task.parent?)
    }

    /// How many tasks this one is nested under: 0 for a top-level task (R-3.2.32).
    #[must_use]
    pub fn depth(&self) -> u32 {
        self.tree().map_or(0, |t| t.depth(self.position))
    }

    /// The direct subtasks, in file order (R-3.2.32).
    #[must_use]
    pub fn subtasks(&self) -> Vec<RelatedTask> {
        self.tree().map_or_else(Vec::new, |t| {
            t.children(self.position)
                .iter()
                .filter_map(|&i| self.related_at(i))
                .collect()
        })
    }

    /// How many direct subtasks are closed, of how many; `None` without subtasks (R-3.2.32).
    #[must_use]
    pub fn progress(&self) -> Option<Progress> {
        self.tree().and_then(|t| t.progress(self.position))
    }

    /// The note the task is in.
    #[must_use]
    pub fn note_path(&self) -> &'a VaultPath {
        &self.entry.path
    }

    /// The task's position in its note's task list.
    #[must_use]
    pub fn position(&self) -> usize {
        self.position
    }

    /// The task's line (1-based).
    #[must_use]
    pub fn line(&self) -> u32 {
        self.task.line
    }

    /// `@id`, if present and valid.
    #[must_use]
    pub fn id(&self) -> Option<&'a TaskId> {
        self.task.id.as_ref()
    }

    /// The headings the task is under, outermost first.
    #[must_use]
    pub fn heading_path(&self) -> &'a [String] {
        &self.task.heading_path
    }

    /// The project note the task belongs to (R-3.2.21).
    #[must_use]
    pub fn project(&self) -> Option<&'a VaultPath> {
        self.index
            .task_project(&self.entry.path, self.position)
            .map(|p| &p.note)
    }

    /// The key and title of the project the task belongs to.
    #[must_use]
    pub fn project_brief(&self) -> Option<(&'a str, &'a str)> {
        self.index
            .task_project(&self.entry.path, self.position)
            .map(|p| (p.key.as_str(), p.title.as_str()))
    }

    fn hit(&self, group: Option<GroupKey>) -> TaskHit {
        self.hit_in(group, self.project().cloned())
    }

    /// [`TaskRef::hit`] with the task's project already looked up.
    fn hit_in(&self, group: Option<GroupKey>, project: Option<VaultPath>) -> TaskHit {
        TaskHit {
            path: self.entry.path.clone(),
            task: self.position,
            line: self.task.line,
            id: self.task.id.clone(),
            title: self.task.title.clone(),
            status: self.task.status,
            due: self.due(),
            due_value: self.task.due,
            due_local: self
                .due_local()
                .and_then(|(d, t)| t.map(|t| format!("{d}T{:02}:{:02}", t.hour(), t.minute()))),
            priority: self.task.priority,
            status_name: self.shown_status().map(str::to_owned),
            assignees: self.task.assignees.clone(),
            project,
            parent: self.parent_task(),
            subtasks: self.subtasks(),
            depth: self.depth(),
            progress: self.progress(),
            blocked: self.is_blocked(),
            blocked_by: self.blockers(),
            group,
        }
    }
}

impl TaskView for TaskRef<'_> {
    /// The status the task counts with (R-3.2.41): a closed task's above it closes it.
    fn status(&self) -> TaskStatus {
        self.settled().status
    }
    fn due(&self) -> Option<Date> {
        self.task.due.map(|d| d.local_date(&self.zone))
    }
    fn start(&self) -> Option<Date> {
        self.task.start.map(|d| d.local_date(&self.zone))
    }
    fn done(&self) -> Option<Date> {
        self.settled().done.map(|d| d.local_date(&self.zone))
    }
    fn priority(&self) -> Option<Priority> {
        self.task.priority
    }
    fn status_name(&self) -> Option<&str> {
        self.shown_status()
    }
    fn tags(&self) -> impl Iterator<Item = &str> {
        self.task.tags.iter().map(String::as_str)
    }
    fn path(&self) -> &str {
        self.entry.path.as_str()
    }
    fn note_title(&self) -> &str {
        &self.entry.title
    }
    fn projects(&self) -> impl Iterator<Item = ProjectRef<'_>> {
        self.project_refs().iter().copied()
    }
    fn links(&self) -> impl Iterator<Item = &str> {
        self.link_names().iter().copied()
    }
    fn assignees(&self) -> impl Iterator<Item = &str> {
        self.task.assignees.iter().map(String::as_str)
    }
    fn blocked(&self) -> bool {
        self.is_blocked()
    }
    fn vault(&self) -> &str {
        &self.index.config.vault
    }
    fn field_values(&self, name: &str) -> impl Iterator<Item = &str> {
        // A task closed with a task above it was completed with it (R-3.2.41).
        let completion = ["done", "cancelled"]
            .iter()
            .any(|k| k.eq_ignore_ascii_case(name));
        let from = if completion {
            self.settled()
        } else {
            self.task
        };
        from.tokens
            .iter()
            .filter(move |(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_deref().unwrap_or(""))
    }
    fn title(&self) -> &str {
        &self.task.title
    }
    fn description(&self) -> &str {
        &self.task.description
    }
}

/// A row of [`Index::query_list`]: the task, its group, its project, its order keys, and
/// whether it is a ticked subtask To do adds (R-3.2.41).
type Row<'a> = (
    TaskRef<'a>,
    Option<GroupKey>,
    Option<&'a Project>,
    OrderKeys<'a>,
    bool,
);

/// Drops each task To do added (one closed in an open tree) whose parent is not a row of the list
/// in the same group: it shows under its parent, never on its own (R-3.2.41). Its parent is a row
/// the query itself matched, or one To do added and kept, so a task closed with a ticked subtask
/// shows under it.
fn keep_ticked_under_shown_parents(rows: &mut Vec<Row<'_>>) {
    if !rows.iter().any(|r| r.4) {
        return;
    }
    let keep: Vec<bool> = {
        // A parent comes before its subtasks in its note, and the rows are still in note and
        // task order here (the list's sort comes after), so walking them in turn settles a
        // parent before its subtasks.
        debug_assert!(rows.windows(2).all(|w| {
            (&w[0].0.entry.path, w[0].0.position) < (&w[1].0.entry.path, w[1].0.position)
        }));
        let mut shown: HashMap<(&VaultPath, usize), &Option<GroupKey>> = rows
            .iter()
            .filter(|r| !r.4)
            .map(|r| ((&r.0.entry.path, r.0.position), &r.1))
            .collect();
        let mut keep = vec![true; rows.len()];
        for (i, (t, group, _, _, added)) in rows.iter().enumerate() {
            if !added {
                continue;
            }
            keep[i] = t
                .task
                .parent
                .and_then(|p| shown.get(&(&t.entry.path, p)))
                .is_some_and(|g| *g == group);
            if keep[i] {
                shown.insert((&t.entry.path, t.position), group);
            }
        }
        keep
    };
    let mut keep = keep.into_iter();
    rows.retain(|_| keep.next().unwrap_or(false));
}

/// How a list's status choice treats a subtask that counts as done or cancelled in the tree of
/// an open top-level task (R-3.10.18, R-3.2.41): the choice applies by tree, the top-level
/// task's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeRule<'q> {
    /// The query as written: such a subtask is listed when the query matches it.
    AsWritten,
    /// "To do": such a subtask is listed, ticked, where its parent is listed in the same group
    /// and `ticked` (the list's query asking for done and cancelled tasks) matches it.
    ToDo {
        /// The list's query with its status term asking for done and cancelled tasks.
        ticked: &'q ResolvedQuery,
    },
    /// "Done": such a subtask is not listed; its tree is not done.
    Done,
}

/// The open tasks a list leaves out (R-3.2.31): those of a project that is closed, or inside a
/// closed one, unless a `project:` term names it or a project above it. The hidden projects are
/// worked out once per query; a note's location project is looked up only when one of its tasks
/// has already matched, at most once per note, and never in a vault without a closed project.
struct Hidden<'a> {
    index: &'a Index,
    /// The hidden projects' notes.
    projects: HashSet<&'a VaultPath>,
    /// Per note, filled the first time one of its tasks is asked about: whether its location's
    /// project is hidden when none of its tasks carries `@project`, `None` when one does (each
    /// task is then looked up on its own).
    at: RefCell<HashMap<&'a VaultPath, Option<bool>>>,
}

impl<'a> Hidden<'a> {
    fn new(index: &'a Index, query: &ResolvedQuery) -> Self {
        let named = query.project_names();
        let is_named = |p: &crate::project::Project| {
            named
                .iter()
                .any(|n| crate::query::eval::names_project(p.key.as_str(), &p.title, n))
        };
        let projects: HashSet<&VaultPath> = index
            .projects
            .list
            .iter()
            .filter(|p| {
                let chain = index.project_chain(Some(p));
                chain.iter().any(|c| c.is_closed()) && !chain.iter().any(|c| is_named(c))
            })
            .map(|p| &p.note)
            .collect();
        Self {
            index,
            projects,
            at: RefCell::new(HashMap::new()),
        }
    }

    fn hides(&self, t: &TaskRef<'a>) -> bool {
        if self.projects.is_empty() || !t.status_open() {
            return false;
        }
        let e = t.entry;
        let cached = self.at.borrow().get(&e.path).copied();
        let at = cached.unwrap_or_else(|| {
            let at = e.tasks.iter().all(|t| t.project_token.is_none()).then(|| {
                self.index
                    .projects
                    .project_at(&e.path)
                    .is_some_and(|p| self.projects.contains(&p.note))
            });
            self.at.borrow_mut().insert(&e.path, at);
            at
        });
        at.unwrap_or_else(|| {
            self.index
                .task_project(&e.path, t.position)
                .is_some_and(|p| self.projects.contains(&p.note))
        })
    }
}

/// A task in a result list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskHit {
    /// The note the task is in.
    pub path: VaultPath,
    /// Its position in the note's task list.
    pub task: usize,
    /// Its line, 1-based.
    pub line: u32,
    /// `@id`, if any.
    pub id: Option<TaskId>,
    /// The title.
    pub title: String,
    /// The status.
    pub status: TaskStatus,
    /// The day it is due on in the query's zone (R-3.2.5).
    #[serde(with = "date_serde::opt")]
    pub due: Option<Date>,
    /// `@due` as written: `Z` and offset times are instants, others floating (R-3.1.62).
    pub due_value: Option<DateValue>,
    /// `@due`'s local date and time in the query's zone (`YYYY-MM-DDTHH:MM`), when it has a
    /// time; a floating time as written.
    pub due_local: Option<String>,
    /// The priority.
    pub priority: Option<Priority>,
    /// The in-between status an open task shows (R-3.1.65, R-3.10.24), else `None`.
    pub status_name: Option<String>,
    /// The `@assign` handles (R-3.1.18): people and agents (`agent:<name>`) alike (R-3.2.33).
    pub assignees: Vec<String>,
    /// The project note it belongs to.
    pub project: Option<VaultPath>,
    /// The task it is a subtask of, in the same note (R-3.2.32).
    pub parent: Option<RelatedTask>,
    /// Its direct subtasks, in file order (R-3.2.32).
    pub subtasks: Vec<RelatedTask>,
    /// How many tasks it is nested under: 0 for a top-level task.
    pub depth: u32,
    /// How many direct subtasks are done or cancelled, of how many; `None` without subtasks.
    pub progress: Option<Progress>,
    /// Whether an open blocker blocks it (R-3.2.34).
    pub blocked: bool,
    /// Its `@blocked-by` values, each once in written order, resolved (R-3.2.34).
    pub blocked_by: Vec<Blocker>,
    /// Its group, when the query has `group: project` or `group: due`.
    pub group: Option<GroupKey>,
}

/// The group a task falls in (R-3.2.25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKey {
    /// `group: project`: the project note, or `None` for tasks with no project.
    Project(Option<VaultPath>),
    /// `group: due`: the due date, or `None` for tasks with no due date.
    Due(#[serde(with = "date_serde::opt")] Option<Date>),
    /// `group: done`: the completion date, or `None` for tasks not completed.
    Done(#[serde(with = "date_serde::opt")] Option<Date>),
    /// `group: status`: the checkbox and the in-between status shown (R-3.2.25).
    Status {
        /// The checkbox status.
        status: TaskStatus,
        /// The in-between status an open task shows, else `None`.
        name: Option<String>,
    },
}

/// Which documents [`Index::search`] looks in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    /// Notes only (title and body).
    Notes,
    /// Tasks only (title and description).
    Tasks,
    /// Both.
    All,
}

/// A full-text search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// The note.
    pub path: VaultPath,
    /// The task, for a task hit.
    pub task: Option<usize>,
    /// The note's or task's title.
    pub title: String,
}

/// A heading found by [`Index::search_headings`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadingHit {
    /// The note.
    pub path: VaultPath,
    /// The note's title.
    pub note_title: String,
    /// The heading's line, 1-based.
    pub line: u32,
    /// The heading's text.
    pub text: String,
}

/// A note's summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteInfo {
    /// The path.
    pub path: VaultPath,
    /// The title.
    pub title: String,
    /// The frontmatter `id`.
    pub id: Option<NoteId>,
    /// The frontmatter `type`.
    pub note_type: Option<String>,
    /// Frontmatter and body tags, each once.
    pub tags: Vec<String>,
    /// How many tasks it holds.
    pub tasks: usize,
}

/// A project note (R-3.2.21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// The project's `index.md`, whether or not it exists yet.
    pub path: VaultPath,
    /// Whether its `index.md` exists.
    pub has_index: bool,
    /// Its title.
    pub title: String,
    /// Its key (from the frontmatter, or generated from the title by `crate::project`).
    pub key: String,
    /// Its own status, from the frontmatter `status` (`Project::project_status`, R-3.1.67).
    pub status: crate::project::ProjectStatus,
    /// Its folder.
    pub folder: VaultPath,
    /// The project it rolls up into.
    pub parent: Option<VaultPath>,
}

/// A saved view: a note under the views folder with its `query` blocks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewInfo {
    /// The note.
    pub path: VaultPath,
    /// Its title (the view's name).
    pub title: String,
    /// Its `query` blocks, in order.
    pub queries: Vec<ViewQuery>,
}

/// One `query` block of a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewQuery {
    /// The block's first line in the note.
    pub line: u32,
    /// The block's text.
    pub text: String,
    /// The parsed query, or why it does not parse.
    pub parsed: Result<Query, ParseError>,
}

impl Index {
    /// Every task, in path and document order; a template's and a procedure's are none
    /// (R-3.1.75, R-3.1.77).
    pub fn tasks(&self) -> impl Iterator<Item = TaskRef<'_>> {
        self.files
            .values()
            .filter(|e| !self.hides_tasks(e))
            .flat_map(move |e| {
                let tree = self.derived.trees.get(&e.path);
                e.tasks
                    .iter()
                    .enumerate()
                    .map(move |(i, t)| TaskRef::in_tree(self, e, tree, i, t))
            })
    }

    /// One task by note and position.
    #[must_use]
    pub fn task(&self, path: &VaultPath, position: usize) -> Option<TaskRef<'_>> {
        self.note_tasks(path)?.task(position)
    }

    /// A note's tasks, its entry and task tree looked up once for many reads by position
    /// (ranked search's filter reads tens of thousands of tasks, R-3.2.29).
    pub(crate) fn note_tasks(&self, path: &VaultPath) -> Option<NoteTasks<'_>> {
        let entry = self.files.get(path)?;
        Some(NoteTasks {
            index: self,
            entry,
            tree: self.derived.trees.get(path),
        })
    }

    /// The task with this `@id` (the first in path order if two share it).
    #[must_use]
    pub fn task_by_id(&self, id: &TaskId) -> Option<TaskRef<'_>> {
        let (p, i) = self.derived.task_ids.get(id)?.first()?;
        self.task(p, *i)
    }

    /// For each name in `keys`, how many open tasks `project:<name>` matches, less those that are
    /// part of a matched parent's work (R-3.2.11: a task counts for its project and every
    /// ancestor; a name matches a project's key or title, ignoring case): a subtask is part of its parent's work and is not counted for a
    /// project its parent task is in too (product owner 2026-12-04; R-3.6.60); one filed into
    /// another project by its own `@project` counts there (review questions
    /// vault-core-session#1, vault-core-query-index#1), so every open task a project lists is
    /// covered by exactly one counted task. In one pass over the tasks.
    #[must_use]
    pub fn open_task_counts(&self, keys: &[&str]) -> Vec<usize> {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, k) in keys.iter().enumerate() {
            by_name.entry(fold(k)).or_default().push(i);
        }
        let mut counts = vec![0; keys.len()];
        let mut hit = BTreeSet::new();
        for t in self.tasks().filter(|t| t.status() == TaskStatus::Open) {
            hit.clear();
            let parent = t.parent();
            let parents: Vec<&str> = parent
                .as_ref()
                .map_or_else(Vec::new, |p| p.projects().map(|p| p.key).collect());
            for p in t.projects().filter(|p| !parents.contains(&p.key)) {
                for name in [p.key, p.title] {
                    hit.extend(by_name.get(&fold(name)).into_iter().flatten().copied());
                }
            }
            for &i in &hit {
                counts[i] += 1;
            }
        }
        counts
    }

    /// The tasks matching `query`, sorted and grouped by its `sort:` and `group:` lines
    /// (R-3.2.25). `me` is the caller's handle for `assign:me`; `zone` is the viewer's, whose
    /// days timed values fall on (R-3.2.5).
    #[must_use]
    pub fn query(&self, query: &ResolvedQuery, me: &str, zone: &TimeZone) -> Vec<TaskHit> {
        self.query_list(query, TreeRule::AsWritten, me, zone)
    }

    /// [`Index::query`] for a list with a status choice (R-3.10.18), which applies by tree
    /// (R-3.2.41): `rule` says how the choice treats a done or cancelled subtask whose parent
    /// counts as open.
    #[must_use]
    pub fn query_list(
        &self,
        query: &ResolvedQuery,
        rule: TreeRule<'_>,
        me: &str,
        zone: &TimeZone,
    ) -> Vec<TaskHit> {
        let by_title = query.sort.contains(&SortKey::Title);
        let by_project = query.sort.contains(&SortKey::Project);
        // Each row's sort and group keys are computed once, not in every comparison, and each
        // project's folded title once per query.
        let mut project_titles: HashMap<&VaultPath, String> = HashMap::new();
        let need_project = by_project || query.group == Some(Group::Project);
        let hidden = Hidden::new(self, query);
        // The project whose folder holds the note, looked up once per note: the tasks come note
        // by note, and every row needs its project (R-3.2.28: a scan of the projects per task
        // made a list of every open task miss its 50 ms).
        let mut location: Option<(&VaultPath, Option<&Project>)> = None;
        let mut rows: Vec<Row<'_>> = self
            .tasks()
            .map(|t| t.in_zone(zone))
            // Each listed task, with whether it is a ticked subtask To do adds: kept below only
            // where its parent is listed in the same group.
            .filter_map(|t| {
                let ticked = t.closed_in_open_tree();
                let added = match rule {
                    TreeRule::Done if ticked => None,
                    TreeRule::ToDo { ticked: q } if ticked && !query.matches(&t, me) => {
                        q.matches(&t, me).then_some(true)
                    }
                    _ => (query.matches(&t, me) && !hidden.hides(&t)).then_some(false),
                };
                added.map(|added| (t, added))
            })
            .map(|(t, added)| {
                let project = self.task_project_in(t.entry, t.position, || match location {
                    Some((path, project)) if path == &t.entry.path => project,
                    _ => {
                        let project = self.projects.project_at(&t.entry.path);
                        location = Some((&t.entry.path, project));
                        project
                    }
                });
                // Folded only for a list that sorts or groups by project.
                let project_title = project.filter(|_| need_project).map(|p| {
                    project_titles
                        .entry(&p.note)
                        .or_insert_with(|| fold(&p.title))
                        .clone()
                });
                let completed = t.completed();
                let completed_at = t.completed_at();
                let (group, order) = match query.group {
                    Some(Group::Project) => (
                        Some(GroupKey::Project(project.map(|p| p.note.clone()))),
                        Some(GroupOrder::Project(project.map(|p| p.key.as_str()))),
                    ),
                    Some(Group::Due) => {
                        (Some(GroupKey::Due(t.due())), Some(GroupOrder::Due(t.due())))
                    }
                    Some(Group::Done) => (
                        Some(GroupKey::Done(completed)),
                        Some(GroupOrder::Done(completed)),
                    ),
                    Some(Group::Status) => {
                        // By the row's own checkbox, as the app heads it and a merge of several
                        // vaults orders it (R-3.2.41: rows give the line's checkbox).
                        let name = t.shown_status();
                        (
                            Some(GroupKey::Status {
                                status: t.task.status,
                                name: name.map(str::to_owned),
                            }),
                            Some(GroupOrder::Status(order::status_rank(
                                t.task.status,
                                name,
                                &self.config.statuses,
                            ))),
                        )
                    }
                    Some(Group::None) | None => (None, None),
                };
                let keys = OrderKeys {
                    group: order,
                    due: t.due(),
                    start: t.start(),
                    done: t.done(),
                    completed: completed_at,
                    priority: t.task.priority,
                    title: if by_title {
                        fold(&t.task.title)
                    } else {
                        String::new()
                    },
                    path: &t.entry.path,
                    project_title,
                };
                (t, group, project, keys, added)
            })
            .collect();
        keep_ticked_under_shown_parents(&mut rows);
        // Ties go by path and position: the rows are in that order here (the files by path, each
        // note's tasks in turn), and a stable sort keeps it, without comparing paths. The rows'
        // numbers are sorted, not the rows, which are large to move (R-3.2.28: with few distinct
        // keys, as a due date's, most comparisons tie; comparing the paths and moving the rows
        // made a list of every open task miss its 50 ms).
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by(|&a, &b| order::compare(&query.sort, &rows[a].3, &rows[b].3));
        let mut rows: Vec<Option<Row<'_>>> = rows.into_iter().map(Some).collect();
        order
            .into_iter()
            .filter_map(|i| rows.get_mut(i).and_then(Option::take))
            .map(|(t, g, project, _, _)| t.hit_in(g, project.map(|p| p.note.clone())))
            .collect()
    }

    /// The tasks of one note, in document order, whatever their status; none for a template
    /// or a procedure (R-3.1.75, R-3.1.77).
    #[must_use]
    pub fn tasks_in_note(&self, path: &VaultPath) -> Vec<TaskHit> {
        if self.tasks_hidden(path) {
            return Vec::new();
        }
        self.note_tasks(path).map_or_else(Vec::new, |n| {
            (0..n.entry.tasks.len())
                .filter_map(|i| n.task(i))
                .map(|t| t.hit(None))
                .collect()
        })
    }

    /// Open tasks due from `from` to `to`, both included, sorted by due date (R-3.2.26).
    #[must_use]
    pub fn agenda(&self, from: Date, to: Date, me: &str, zone: &TimeZone) -> Vec<TaskHit> {
        let due = |op, d| {
            Expr::Term(Term::Date {
                field: DateField::Due,
                spec: DateSpec::Compare {
                    op,
                    anchor: DateAnchor::Date(d),
                },
            })
        };
        let q = Query {
            filter: Some(Expr::And(vec![
                due(Comparison::Ge, from),
                due(Comparison::Le, to),
            ])),
            sort: vec![SortKey::Due, SortKey::Priority],
            group: None,
        };
        self.query(
            &q.resolve_dates(from, jiff::civil::Weekday::Monday),
            me,
            zone,
        )
    }

    /// The Inbox (06): open tasks with no project and no `@start` after `today` (R-3.2.26).
    #[must_use]
    pub fn inbox(&self, today: Date, me: &str, zone: &TimeZone) -> Vec<TaskHit> {
        let q = Query::inbox().resolve_dates(today, jiff::civil::Weekday::Monday);
        self.query(&q, me, zone)
    }

    /// The resolved projects (R-3.1.36).
    #[must_use]
    pub fn projects_resolved(&self) -> &crate::project::Projects {
        &self.projects
    }

    /// Every project note, in path order.
    #[must_use]
    pub fn projects(&self) -> Vec<ProjectInfo> {
        self.projects
            .list
            .iter()
            .map(|p| ProjectInfo {
                path: p.note.clone(),
                title: p.title.clone(),
                key: p.key.as_str().to_owned(),
                status: p.project_status(),
                folder: p.folder.clone(),
                has_index: p.has_index,
                parent: self.parent_project(p).map(|q| q.note.clone()),
            })
            .collect()
    }

    /// The notes under the views folder, with their `query` blocks parsed (R-3.2.26).
    #[must_use]
    pub fn views(&self) -> Vec<ViewInfo> {
        let prefix = format!("{}/", self.config.views_dir.trim_end_matches('/'));
        self.files
            .values()
            .filter(|e| e.path.as_str().starts_with(&prefix))
            .map(|e| ViewInfo {
                path: e.path.clone(),
                title: e.title.clone(),
                queries: e
                    .queries
                    .iter()
                    .map(|(line, text)| ViewQuery {
                        line: *line,
                        text: text.clone(),
                        parsed: parse(text),
                    })
                    .collect(),
            })
            .collect()
    }

    /// A note's summary.
    #[must_use]
    pub fn note(&self, path: &VaultPath) -> Option<NoteInfo> {
        self.files.get(path).map(|e| NoteInfo {
            path: e.path.clone(),
            title: e.title.clone(),
            id: e.id.clone(),
            note_type: e.note_type.clone(),
            tags: e.tags.clone(),
            tasks: e.tasks.len(),
        })
    }

    /// A note's frontmatter and body tags, each once (as [`Index::note`] lists them).
    pub(crate) fn note_tags(&self, path: &VaultPath) -> Option<impl Iterator<Item = &str>> {
        self.files
            .get(path)
            .map(|e| e.tags.iter().map(String::as_str))
    }

    /// Every note's summary, in path order.
    #[must_use]
    pub fn notes(&self) -> Vec<NoteInfo> {
        self.files.keys().filter_map(|p| self.note(p)).collect()
    }

    /// The names a note's links match in `links:` (R-3.2.12), for ranked search's filter on
    /// notes (R-3.2.29).
    pub(crate) fn note_link_names(&self, path: &VaultPath) -> Vec<&str> {
        self.files
            .get(path)
            .map_or_else(Vec::new, |e| link_names(self, e, None))
    }

    /// The projects a note is in by location, nearest first, each with its key and title
    /// (R-3.2.21), for ranked search's `project:` on notes (R-3.2.29).
    pub(crate) fn note_projects(&self, path: &VaultPath) -> Vec<(&str, &str)> {
        self.project_chain(self.projects.project_at(path))
            .into_iter()
            .map(|p| (p.key.as_str(), p.title.as_str()))
            .collect()
    }

    /// A note's text as indexed.
    #[must_use]
    pub fn source(&self, path: &VaultPath) -> Option<&str> {
        self.files.get(path).map(|e| e.source.as_str())
    }

    /// Headings whose words start with every word of `text` (as [`Index::search`] matches),
    /// in path and line order (R-3.2.24).
    #[must_use]
    pub fn search_headings(&self, text: &str) -> Vec<HeadingHit> {
        prefix_matches(&self.derived.heading_terms, text)
            .into_iter()
            .filter_map(|(path, i)| {
                let e = self.files.get(path)?;
                let (line, heading) = e.headings.get(*i)?;
                Some(HeadingHit {
                    path: e.path.clone(),
                    note_title: e.title.clone(),
                    line: *line,
                    text: heading.clone(),
                })
            })
            .collect()
    }

    /// Every note carrying `tag` or a tag nested under it, case-insensitively, in path order.
    #[must_use]
    pub fn notes_tagged(&self, tag: &str) -> Vec<VaultPath> {
        let q = fold(tag);
        self.files
            .values()
            .filter(|e| {
                e.tags
                    .iter()
                    .any(|t| crate::model::fold::nested_within(&fold(t), &q))
            })
            .map(|e| e.path.clone())
            .collect()
    }

    /// Full-text search (R-3.2.24): every word of `text` must start a word of the document.
    /// Results are in path order, each note before its tasks.
    #[must_use]
    pub fn search(&self, text: &str, kind: SearchKind) -> Vec<SearchHit> {
        prefix_matches(&self.derived.terms, text)
            .into_iter()
            .filter(|(_, task)| match kind {
                SearchKind::Notes => task.is_none(),
                SearchKind::Tasks => task.is_some(),
                SearchKind::All => true,
            })
            .filter_map(|(path, task)| {
                let e = self.files.get(path)?;
                let title = match task {
                    Some(i) => e.tasks.get(*i)?.title.clone(),
                    None => e.title.clone(),
                };
                Some(SearchHit {
                    path: path.clone(),
                    task: *task,
                    title,
                })
            })
            .collect()
    }
}

/// The values of `terms` (folded word to the documents holding it) whose documents hold, for
/// every word of `text`, a word it starts (R-3.2.24), in their order; none for a text of no words.
fn prefix_matches<'a, V: Ord>(
    terms: &'a BTreeMap<String, BTreeSet<V>>,
    text: &str,
) -> BTreeSet<&'a V> {
    let mut result: Option<BTreeSet<&V>> = None;
    for word in words(text) {
        let docs: BTreeSet<&V> = terms
            .range::<str, _>((
                std::ops::Bound::Included(word.as_str()),
                std::ops::Bound::Unbounded,
            ))
            .take_while(|(term, _)| term.starts_with(&word))
            .flat_map(|(_, docs)| docs.iter())
            .collect();
        result = Some(match result {
            None => docs,
            Some(prev) => prev.intersection(&docs).copied().collect(),
        });
    }
    result.unwrap_or_default()
}

/// The names the links of a note's task (`Some(position)`), or of the whole note (`None`),
/// match in `links:` (R-3.2.12): each link's target, and every name of the note it resolves to.
pub(crate) fn link_names<'a>(
    index: &'a Index,
    entry: &'a FileEntry,
    task: Option<usize>,
) -> Vec<&'a str> {
    let mut links = Vec::new();
    for l in entry
        .links
        .iter()
        .filter(|l| task.is_none() || l.task == task)
    {
        if matches!(
            l.kind,
            crate::model::LinkKind::Task | crate::model::LinkKind::External
        ) {
            continue;
        }
        links.push(l.target.as_str());
        if let Some(LinkTarget::Note(p)) = index.resolve(&entry.path, l)
            && let Some((key, target)) = index.files.get_key_value(&p)
        {
            // Every name that resolves to the note (R-3.2.22), of its title, its path with
            // and without `.md`, its file name and its stem: a stem or title another note
            // shares resolves to the first in path order, so it names only that one.
            let s = key.as_str();
            let names = [
                target.title.as_str(),
                s,
                s.strip_suffix(".md").unwrap_or(s),
                key.file_name(),
                key.file_stem(),
            ];
            links.extend(
                names
                    .into_iter()
                    .filter(|n| index.resolve_name(n).as_ref() == Some(key)),
            );
        }
    }
    links
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests fail loudly by design

    use jiff::civil::{Weekday, date};

    use super::*;
    use crate::index::IndexConfig;

    fn index() -> Index {
        let files = [
            (
                "Trips/index.md",
                "---\ntype: project\nstatus: archived\n---\n# Trips\n",
            ),
            ("Trips/Rome.md", "# Rome\n\n- [ ] Book hotel\n"),
            ("Trips/Plain.md", "# Plain\n\nNo tasks here.\n"),
            ("Work/index.md", "---\ntype: project\n---\n# Work\n"),
            ("Work/Spec.md", "# Spec\n\n- [ ] Write spec\n- [ ] Review\n"),
        ];
        Index::build(
            IndexConfig {
                vault: "Personal".into(),
                views_dir: "views".into(),
                statuses: crate::vault::default_statuses(),
                ..IndexConfig::default()
            },
            files
                .iter()
                .map(|(p, c)| (VaultPath::new(p).unwrap(), (*c).to_owned())),
        )
    }

    fn rq(text: &str) -> ResolvedQuery {
        parse(text)
            .unwrap()
            .resolve_dates(date(2026, 11, 25), Weekday::Monday)
    }

    #[test]
    fn hidden_looks_up_only_the_notes_of_matched_tasks() {
        // R-3.2.31, R-3.2.28: with a closed project in the vault, a query that matches nothing
        // looks up no note's project, and one that matches looks up only the notes of the
        // tasks it matched, once each (regression: every note was looked up on every query).
        let ix = index();
        let none = Hidden::new(&ix, &rq("nosuchword"));
        assert_eq!(none.projects.len(), 1);
        assert!(none.at.borrow().is_empty());

        let q = rq("spec or review");
        let hidden = Hidden::new(&ix, &q);
        let matched: Vec<_> = ix.tasks().filter(|t| q.matches(t, "sam")).collect();
        assert_eq!(matched.len(), 2);
        assert!(matched.iter().all(|t| !hidden.hides(t)));
        let at = hidden.at.borrow();
        assert_eq!(at.len(), 1);
        assert_eq!(
            at.get(&VaultPath::new("Work/Spec.md").unwrap()),
            Some(&Some(false))
        );

        let q = rq("hotel");
        let hidden = Hidden::new(&ix, &q);
        let rome = ix.tasks().find(|t| q.matches(t, "sam")).unwrap();
        assert!(hidden.hides(&rome));
        assert_eq!(hidden.at.borrow().len(), 1);
    }
}
