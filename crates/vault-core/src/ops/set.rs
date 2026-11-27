//! The vault as operations see it: parsed notes, the inbox, projects, ids and link resolution.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::OpError;
use super::resolve::{self, LinkTables, Table};
use crate::format::ParsedNote;
use crate::ids::TaskId;
use crate::model::{Link, LinkKind, LinkSyntax, Note, Task};
use crate::paths::VaultPath;
use crate::project::{ProjectIssue, Projects};

/// A task, by its note and its index in that note's task list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TaskRef {
    /// The note.
    pub path: VaultPath,
    /// Index into [`ParsedNote::tasks`].
    pub index: usize,
}

/// The vault's notes, read-only, with the lookups operations need.
#[derive(Debug)]
pub struct NoteSet<'a> {
    notes: Vec<&'a ParsedNote>,
    inbox: VaultPath,
    projects_dir: VaultPath,
    projects: Projects,
    project_issues: Vec<ProjectIssue>,
    taken: HashSet<String>,
    /// Built on first use, so a set made for one operation does not pay for them.
    lookups: OnceLock<Lookups>,
}

/// Maps from the keys links and task ids resolve by to the notes (in path order) or the first
/// task with that key, so resolving a link is a lookup, not a scan of the vault (R-3.1.49).
#[derive(Debug, Default)]
struct Lookups {
    /// Folded path, file name and stem, and title ([`Table`]), to notes in path order.
    by_path: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
    by_title: HashMap<String, Vec<usize>>,
    /// Task id to (note, task).
    tasks: HashMap<String, (usize, usize)>,
}

impl Lookups {
    fn new(notes: &[&ParsedNote]) -> Self {
        let mut l = Self::default();
        for (i, n) in notes.iter().enumerate() {
            for table in [Table::Path, Table::Name, Table::Title] {
                for key in resolve::keys(&n.path, &n.title, table) {
                    let list = l.table_mut(table).entry(key).or_default();
                    if list.last() != Some(&i) {
                        list.push(i);
                    }
                }
            }
            for (k, t) in n.tasks.iter().enumerate() {
                if let Some(id) = t.id() {
                    l.tasks.entry(id.as_str().to_owned()).or_insert((i, k));
                }
            }
        }
        l
    }

    fn table(&self, table: Table) -> &HashMap<String, Vec<usize>> {
        match table {
            Table::Path => &self.by_path,
            Table::Name => &self.by_name,
            Table::Title => &self.by_title,
        }
    }

    fn table_mut(&mut self, table: Table) -> &mut HashMap<String, Vec<usize>> {
        match table {
            Table::Path => &mut self.by_path,
            Table::Name => &mut self.by_name,
            Table::Title => &mut self.by_title,
        }
    }
}

impl LinkTables for NoteSet<'_> {
    fn first(
        &self,
        table: Table,
        key: &str,
        prefer: &dyn Fn(&VaultPath) -> bool,
    ) -> Option<VaultPath> {
        let list = self.lookups().table(table).get(key)?;
        let path = |&i: &usize| &self.notes[i].path;
        list.iter()
            .map(path)
            .find(|p| prefer(p))
            .or_else(|| list.first().map(path))
            .cloned()
    }
}

impl<'a> NoteSet<'a> {
    /// A view over `notes` (any order; duplicates by path keep the first) with the configured
    /// inbox path.
    #[must_use]
    pub fn new(notes: &'a [ParsedNote], inbox: VaultPath) -> Self {
        Self::from_refs(notes, inbox)
    }

    /// [`NoteSet::new`] over borrowed notes, so a caller that keeps its notes elsewhere (the
    /// session's map) builds a set without copying them.
    #[must_use]
    pub fn from_refs(notes: impl IntoIterator<Item = &'a ParsedNote>, inbox: VaultPath) -> Self {
        let projects =
            VaultPath::new(crate::vault::DEFAULT_PROJECTS).unwrap_or_else(|_| unreachable!());
        Self::configured(notes, inbox, &projects)
    }

    /// [`NoteSet::from_refs`] with the vault's projects folder (`projects` in config.toml,
    /// R-3.1.36).
    #[must_use]
    pub fn configured(
        notes: impl IntoIterator<Item = &'a ParsedNote>,
        inbox: VaultPath,
        projects_dir: &VaultPath,
    ) -> Self {
        let mut list: Vec<&ParsedNote> = notes.into_iter().collect();
        list.sort_by(|a, b| a.path.cmp(&b.path));
        list.dedup_by(|a, b| a.path == b.path);
        let models: Vec<Note> = list.iter().map(|n| n.note()).collect();
        let (projects, project_issues) = Projects::resolve(&models, projects_dir);
        let taken = crate::ids::taken_ids(list.iter().copied());
        Self {
            notes: list,
            inbox,
            projects_dir: projects_dir.clone(),
            projects,
            project_issues,
            taken,
            lookups: OnceLock::new(),
        }
    }

    /// Every note, in path order.
    #[must_use]
    pub fn notes(&self) -> &[&'a ParsedNote] {
        &self.notes
    }

    /// The configured inbox note's path.
    #[must_use]
    pub fn inbox(&self) -> &VaultPath {
        &self.inbox
    }

    /// The projects folder (R-3.1.36).
    #[must_use]
    pub fn projects_dir(&self) -> &VaultPath {
        &self.projects_dir
    }

    /// A note inside `folder` at any depth, ignoring letter case (R-3.1.3), if any: whether the
    /// folder is taken for a new project.
    #[must_use]
    pub fn note_in_folder(&self, folder: &VaultPath) -> Option<&'a ParsedNote> {
        let prefix = format!("{}/", folder.case_key());
        self.notes()
            .iter()
            .copied()
            .find(|n| n.path.case_key().starts_with(&prefix))
    }

    /// The problems found while resolving the projects (R-3.1.36): duplicate and invalid keys.
    #[must_use]
    pub fn project_issues(&self) -> &[ProjectIssue] {
        &self.project_issues
    }

    /// The vault's projects.
    #[must_use]
    pub fn projects(&self) -> &Projects {
        &self.projects
    }

    /// The note at `path`.
    #[must_use]
    pub fn get(&self, path: &VaultPath) -> Option<&'a ParsedNote> {
        self.notes
            .binary_search_by(|n| n.path.cmp(path))
            .ok()
            .map(|i| self.notes[i])
    }

    /// The note at `path`, or [`OpError::NoSuchNote`].
    pub(crate) fn note(&self, path: &VaultPath) -> Result<&'a ParsedNote, OpError> {
        self.get(path)
            .ok_or_else(|| OpError::NoSuchNote(path.clone()))
    }

    /// The note and task `r` points at.
    pub(crate) fn task(&self, r: &TaskRef) -> Result<(&'a ParsedNote, &'a Task), OpError> {
        let n = self.note(&r.path)?;
        let t = n.tasks.get(r.index).ok_or_else(|| OpError::NoSuchTask {
            path: r.path.clone(),
            index: r.index,
        })?;
        Ok((n, t))
    }

    /// The first task (in path order) whose `@id` is `id`.
    #[must_use]
    pub fn find_task(&self, id: &TaskId) -> Option<TaskRef> {
        let &(n, index) = self.lookups().tasks.get(id.as_str())?;
        Some(TaskRef {
            path: self.notes[n].path.clone(),
            index,
        })
    }

    fn lookups(&self) -> &Lookups {
        self.lookups.get_or_init(|| Lookups::new(&self.notes))
    }

    /// Whether `id` is written anywhere: as a note or task id, a `@prev` value or a `[[@...]]`
    /// target.
    #[must_use]
    pub fn id_taken(&self, id: &str) -> bool {
        self.taken.contains(id)
    }

    /// Resolves a wiki target to a note by the one resolver ([`resolve::resolve_wiki`],
    /// R-3.1.49): by path, then by file name, then by title, ignoring letter case.
    #[must_use]
    pub fn resolve_wiki(&self, target: &str) -> Option<&'a ParsedNote> {
        resolve::resolve_wiki(self, target).and_then(|p| self.get(&p))
    }

    /// The note a link in the note at `from` points at (R-3.1.49), if it is a note of this
    /// set. Task links and external links resolve to nothing here; a heading link without a
    /// target points at `from` itself. Markdown destinations are relative to `from`'s folder.
    #[must_use]
    pub fn resolve_link(&self, from: &VaultPath, link: &Link) -> Option<&'a ParsedNote> {
        if matches!(link.kind, LinkKind::Task | LinkKind::External) {
            return None;
        }
        if link.target.is_empty() {
            return self.get(from);
        }
        let path = match link.syntax {
            LinkSyntax::Wiki => resolve::resolve_wiki(self, &link.target),
            LinkSyntax::Markdown => resolve::resolve_markdown(self, from, &link.target),
        }?;
        self.get(&path)
    }
}
