// SPDX-License-Identifier: AGPL-3.0-or-later
//! Changes to notes and tasks, expressed as span edits (R-3.1.41 to R-3.1.53).
//!
//! Every operation is pure: it reads a [`NoteSet`] (the vault's parsed notes and its inbox path)
//! and returns an [`OpOutcome`]: span edits per existing note and the content of notes to
//! create. Each edit is minimal (E12): it rewrites only the lines the operation is about, and
//! inserted lines end in LF. Ids come from an injected [`IdGen`]. Applying the edits, writing
//! files and recording the actor is the IO layer's job (`vault`); the indexer's own writes
//! ([`generate_missing_instances`], [`dedup_recurrence`]) are attributed to the actor `system`.

mod agent_completion;
mod blockers;
mod bookmarks;
mod claim;
mod comments;
mod context;
mod create;
mod links;
mod procedure;
mod project;
mod ready;
mod relocate;
mod remove;
mod rename;
pub(crate) mod resolve;
pub use resolve::FileTable;
mod series;
mod set;
mod task;

pub use agent_completion::AgentCompletion;
pub use blockers::{add_blocker, blocker_changes, check_blocker_id, remove_blocker};
pub use bookmarks::{
    BOOKMARKS_HEADING, add_bookmark, bookmark_lines, move_bookmark, remove_bookmark,
};
pub(crate) use claim::not_claimed_text;
pub use claim::{
    ClaimPlan, ClaimRefusal, ClaimRules, Claimant, Hold, ReleasePlan, StandingClaim, claim_task,
    decide_claim, decide_release, hold_of, release_task, still_stands,
};
pub use comments::{add_comment, delete_comment, edit_comment};
pub use context::{ContextChange, context_change, set_context, with_context};
#[cfg(test)]
pub(crate) use create::new_task_line;
pub(crate) use create::require_note_path;
pub use create::{NewTask, Target, add_task_lines, append_to_note, create_task};
pub use links::{relative_path, resolve_relative};
pub(crate) use procedure::then;
pub use procedure::{
    PreviewOption, PreviewSection, PreviewStep, RunPreview, RunStart, RunView, continue_pending,
    continue_run, continue_run_of, decide, hides_tasks, mark_procedure, preview_run,
    procedure_link, procedure_note, run_view, start_procedure, unmark_procedure,
};
pub use project::{
    NewProject, create_project, mark_project, plan_project, set_project_status, unmark_project,
};
pub use ready::{NotReady, ReadyClock, ReadyFrom, ready_at, ready_instant};
pub use relocate::{
    TriageMode, clear_project, move_task, new_note_for_task, promote_to_note, triage,
};
pub(crate) use relocate::{UNTITLED, free_path, portable_stem};
pub use remove::{check_new_description, delete_task, set_description};
pub use rename::{
    ensure_project_key, keep_project_keys, move_links, redirect_note_links, rename_file_links,
    rename_note_links, rename_project_key,
};
pub(crate) use series::prev_targets;
pub use series::{dedup_recurrence, generate_missing_instances, next_instance_line};
pub(crate) use series::{needs_next_instance, next_instance_step};
pub use set::{NoteSet, TaskRef};
pub(crate) use task::open_subtasks;
pub use task::{
    FieldChange, cancel, complete, complete_subtasks, ensure_id, reopen, set_due, set_due_time,
    set_status, set_task_status, stored_changes, stored_value, update_task,
};

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::format::{Edit, EditError, FormatError, ParsedNote, dominant_ending, with_ending};
use crate::ids::{IdError, IdGen, TaskId};
use crate::model::{Span, Task};
use crate::paths::{PathError, VaultPath};

/// What an operation does to one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum FileChange {
    /// Apply span edits to an existing note's current text.
    Edit {
        /// The note.
        path: VaultPath,
        /// Edits against the text the [`NoteSet`] was built from.
        edits: Vec<Edit>,
    },
    /// Create a note that does not exist yet.
    Create {
        /// The new note.
        path: VaultPath,
        /// Its whole text.
        content: String,
    },
}

impl FileChange {
    /// The file this change is for.
    #[must_use]
    pub fn path(&self) -> &VaultPath {
        match self {
            Self::Edit { path, .. } | Self::Create { path, .. } => path,
        }
    }
}

/// Something an operation did not do, and why, without failing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum OpWarning {
    /// The task has an `@id` whose value is not a valid id; it is left as written (R-3.1.42).
    InvalidId {
        /// The task.
        task: TaskRef,
        /// The value.
        value: String,
    },
    /// The task's `@every` rule could not be read, so no next instance was made.
    InvalidRecurrence {
        /// The task.
        task: TaskRef,
        /// The rule text.
        rule: String,
    },
    /// A duplicate recurrence instance was kept because it has subtasks or a description.
    DuplicateInstanceKept {
        /// The task that was not removed.
        task: TaskRef,
    },
    /// A link could not be rewritten (a reference-style link or one with a title).
    LinkNotRewritten {
        /// The note.
        path: VaultPath,
        /// The 1-based line of the link.
        line: u32,
    },
}

/// The result of an operation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpOutcome {
    /// One change per file, in path order; empty when there is nothing to do.
    pub changes: Vec<FileChange>,
    /// The id of the task the operation created or acted on, if it has one.
    pub task_id: Option<TaskId>,
    /// The id of a task created as a side effect (the next instance of a recurring task).
    pub created_id: Option<TaskId>,
    /// What was not done.
    pub warnings: Vec<OpWarning>,
}

/// Why an operation failed. Nothing is changed when it fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpError {
    /// There is no note at this path.
    #[error("no note at `{0}`")]
    NoSuchNote(VaultPath),
    /// The note has no such task.
    #[error("`{path}` has no task {index}")]
    NoSuchTask {
        /// The note.
        path: VaultPath,
        /// The task index.
        index: usize,
    },
    /// No task has this `@id` (any more: it was removed while the operation was retried).
    #[error("no task has the id `{0}`")]
    NoTaskWithId(String),
    /// No project has this key.
    #[error("no project has the key `{0}`")]
    UnknownProject(String),
    /// The key is already used by another project.
    #[error("the key `{0}` is already used by another project")]
    KeyTaken(String),
    /// The key cannot be used.
    #[error("`{0}` is not a valid project key")]
    InvalidKey(String),
    /// The task has an invalid `@id` value, which is never overwritten (R-3.1.42).
    #[error("the task's id `{0}` is not valid; it is left as written")]
    InvalidId(String),
    /// The lines cannot be written as a task's description (R-3.1.61).
    #[error("`{0}` cannot be written as a task description")]
    InvalidDescription(String),
    /// The text cannot be written as a task's Outcome (R-3.1.71): it has a line break, or the
    /// line would not read back as the Outcome.
    #[error(transparent)]
    InvalidOutcome(crate::format::OutcomeError),
    /// The entries cannot be written as a task's context list (R-3.1.72): one has a line
    /// break or starts with no link, or the list would not read back.
    #[error(transparent)]
    InvalidContext(crate::format::ContextError),
    /// The comment cannot be written (R-3.1.89): a blank text, one that would read back as
    /// other markdown, no room in the task's description, or no comment at that index.
    #[error(transparent)]
    InvalidComment(crate::format::CommentError),
    /// The comment is someone else's: only its author edits or deletes it (R-3.1.89).
    #[error(
        "comment {index} is not yours ({}): only its author can edit or delete it",
        author.as_deref().map_or_else(|| "it names no author".to_owned(), |a| format!("written by {a}"))
    )]
    NotOwnComment {
        /// The comment's index.
        index: usize,
        /// Its author, `None` for a work log entry without one.
        author: Option<String>,
    },
    /// The comment's text is not what the caller read (R-3.1.89): it changed since, or the
    /// comments before it did; nothing was written.
    #[error("comment {0} changed since it was read; read the task again")]
    CommentChanged(usize),
    /// The title cannot be written on a task line.
    #[error("`{0}` cannot be written as a task title")]
    InvalidTitle(String),
    /// Note operations write only notes: `.md` files outside hidden folders (R-3.1.57).
    #[error("`{0}` is not a note: only `.md` files outside hidden folders can be written")]
    NotANote(VaultPath),
    /// A section heading must be one non-empty line (R-3.1.41, R-3.1.43).
    #[error("`{0}` cannot be written as a heading")]
    InvalidHeading(String),
    /// Only a due date can be given a time (R-3.6.14).
    #[error("the task has no due date to give a time")]
    NoDue,
    /// A task cannot be moved into its own subtree.
    #[error("a task cannot be moved into its own subtree")]
    IntoOwnSubtree,
    /// A task cannot be its own blocker (R-3.10.29).
    #[error("a task cannot block itself")]
    OwnBlocker,
    /// The blocker's `@id` is one more than one task has (lint's `duplicate-id`, R-3.1.30), so a
    /// `@blocked-by` with it would not name the blocker alone (R-3.10.29, R-3.3.78).
    #[error(
        "`{0}` is the id of more than one task (lint's `duplicate-id`), so `@blocked-by({0})` \
         would not point at this blocker alone; run `allmend lint --fix` to give each task its \
         own id, then add the blocker again"
    )]
    DuplicateBlockerId(String),
    /// An agent completes a task that is not ready yet (R-3.3.79): before its start, else its
    /// due. Nothing was written.
    #[error("{0}")]
    NotReady(Box<NotReady>),
    /// An agent completes a task it does not hold (R-3.3.79): who holds it, if anyone.
    /// Nothing was written.
    #[error("{}", not_claimed_text(.0.as_deref()))]
    NotClaimed(Option<Box<Hold>>),
    /// A file already exists at the path.
    #[error("`{0}` already exists")]
    Exists(VaultPath),
    /// A rename or move would take a project's `index.md` to a name that is no project note,
    /// which would end the project (R-3.10.16).
    #[error(
        "`{path}` is the index note of the project `{project}` (key `{key}`); renamed to `{to}` \
         it would no longer be one, so rename or move the project's folder instead"
    )]
    ProjectIndex {
        /// The project's `index.md`.
        path: VaultPath,
        /// Where it was to go.
        to: VaultPath,
        /// The project's title.
        project: String,
        /// The project's key.
        key: String,
    },
    /// The folder is a project already, so it cannot be marked (R-3.10.22).
    #[error("`{0}` is a project already")]
    AlreadyProject(VaultPath),
    /// The folder is no project, so it cannot be unmarked (R-3.10.22).
    #[error("`{0}` is not a project")]
    NotAProject(VaultPath),
    /// The folder's `index.md` has a `type:` naming something else, which marking it would
    /// replace; it is left as it is (R-3.10.22).
    #[error("`{note}` is marked `type: {kind}`; it is left as it is, not made a project")]
    OtherType {
        /// The folder's `index.md`.
        note: VaultPath,
        /// Its `type:` as read (empty when it is not a string).
        kind: String,
    },
    /// The note is not a procedure: its frontmatter has no `type: procedure` (R-3.1.77).
    #[error("`{0}` is not a procedure (it has no `type: procedure`)")]
    NotAProcedure(VaultPath),
    /// A run goes into the tasks of the vault, never into a procedure, whose tasks are none
    /// (R-3.1.78).
    #[error("`{0}` is a procedure; a run's tasks go into another note")]
    IntoProcedure(VaultPath),
    /// The procedure has no input of this name (R-3.1.78).
    #[error("the procedure has no input `{0}`")]
    UnknownInput(String),
    /// The input's value cannot be written into the run (R-3.1.78): it has a line break, or it
    /// would change the steps (add a token, a task or a list item).
    #[error("the value of the input `{0}` cannot be written into the run: {1}")]
    InvalidInput(String, &'static str),
    /// The inputs' values cannot be written into the run, though no one value alone is the
    /// cause (R-3.1.78): together they would change the steps, or the run would not read back.
    #[error("the inputs' values cannot be written into the run: {0}")]
    InvalidInputs(&'static str),
    /// The decision has no option of this number or name (R-3.1.79).
    #[error("the task has no option `{0}`")]
    NoSuchOption(String),
    /// A template has no task to add (R-3.10.39).
    #[error("the template `{0}` has no tasks")]
    NoTasks(VaultPath),
    /// The line of the bookmarks note is no bookmark (R-3.3.99): it changed since it was read.
    #[error("line {line} of `{path}` is not a bookmark")]
    NotABookmark {
        /// The bookmarks note.
        path: VaultPath,
        /// The line.
        line: u32,
    },
    /// The bookmark on the line has another link than the caller read there (R-3.3.99): the note
    /// changed since it was read, and that line holds another bookmark now.
    #[error("line {line} of `{path}` holds another bookmark now; read the bookmarks again")]
    OtherBookmark {
        /// The bookmarks note.
        path: VaultPath,
        /// The line.
        line: u32,
    },
    /// There is no file (other than a note) at this path.
    #[error("no file at `{0}`")]
    NoSuchFile(VaultPath),
    /// Attachment operations take files that are not notes and not under `.allmend/`
    /// (R-3.1.59).
    #[error("`{0}` is a note or under `{dir}/`, not an attachment", dir = crate::paths::VAULT_DIR)]
    NotAnAttachment(VaultPath),
    /// A token or frontmatter edit failed.
    #[error(transparent)]
    Format(#[from] FormatError),
    /// Edits could not be combined.
    #[error(transparent)]
    Edit(#[from] EditError),
    /// No id could be generated.
    #[error(transparent)]
    Id(#[from] IdError),
    /// A path could not be built.
    #[error(transparent)]
    Path(#[from] PathError),
}

/// `outcome` with the lines it adds to each note ending in that note's [`dominant_ending`]
/// (R-3.1.4): every terminator in an insertion (an edit of an empty range) is made the note's
/// ending, so a note in CRLF gets CRLF lines from `create_task`, `append_to_note`, a move, a
/// recurrence's next instance, a new frontmatter field or `lint --fix`, and a note in LF gets LF.
/// Replacements of existing text keep their terminators (an edit of a line keeps the one it had),
/// and new notes are written as the operation made them (LF). The session runs every operation's
/// outcome through this, the one place, before it writes.
#[must_use]
pub fn adopt_line_endings(set: &NoteSet<'_>, mut outcome: OpOutcome) -> OpOutcome {
    for change in &mut outcome.changes {
        let FileChange::Edit { path, edits } = change else {
            continue;
        };
        let Some(note) = set.get(path) else {
            continue;
        };
        let source = note.source();
        let ending = dominant_ending(source);
        for edit in edits.iter_mut().filter(|e| e.range.is_empty()) {
            if let std::borrow::Cow::Owned(text) = with_ending(&edit.replacement, ending) {
                edit.replacement = text;
            }
            // An LF right after a lone CR would read as one CRLF break with it (R-3.4.2), losing
            // the line the insertion starts with: that terminator is a CR, like the line before
            // it, as `keep_line_endings` does.
            let at = edit.range.start;
            let lone_cr_before = source.as_bytes()[..at].ends_with(b"\r")
                && source.as_bytes().get(at) != Some(&b'\n');
            if lone_cr_before && edit.replacement.starts_with('\n') {
                edit.replacement.replace_range(..1, "\r");
            }
        }
    }
    outcome
}

/// Edits and creations gathered per file, in path order.
#[derive(Debug, Default)]
pub(crate) struct Changes {
    edits: BTreeMap<VaultPath, Vec<Edit>>,
    creates: BTreeMap<VaultPath, String>,
}

impl Changes {
    pub(crate) fn edit(&mut self, path: &VaultPath, edit: Edit) {
        self.edits.entry(path.clone()).or_default().push(edit);
    }

    /// Deletes a task's description lines, each with its line ending.
    pub(crate) fn delete_description(&mut self, path: &VaultPath, note: &ParsedNote, task: &Task) {
        for d in &task.description {
            let end = note.line(d.line).map_or(d.span.end, |l| l.end);
            self.edit(path, Edit::delete(Span::new(d.span.start, end)));
        }
    }

    /// Appends text to a note being created (several insertions into one missing note).
    pub(crate) fn create(&mut self, path: &VaultPath, text: &str) {
        self.creates.entry(path.clone()).or_default().push_str(text);
    }

    pub(crate) fn into_vec(self) -> Vec<FileChange> {
        let mut out: Vec<FileChange> = self
            .edits
            .into_iter()
            .filter(|(_, e)| !e.is_empty())
            .map(|(path, edits)| FileChange::Edit { path, edits })
            .chain(
                self.creates
                    .into_iter()
                    .map(|(path, content)| FileChange::Create { path, content }),
            )
            .collect();
        out.sort_by(|a, b| a.path().cmp(b.path()));
        out
    }
}

/// Generates task ids unused in the vault and by this operation.
pub(crate) struct Ids<'a> {
    set: &'a NoteSet<'a>,
    fresh: HashSet<String>,
    id_gen: &'a mut dyn IdGen,
}

impl<'a> Ids<'a> {
    pub(crate) fn new(set: &'a NoteSet<'a>, id_gen: &'a mut dyn IdGen) -> Self {
        Self {
            set,
            fresh: HashSet::new(),
            id_gen,
        }
    }

    /// Marks `id` as used, so it is never generated.
    pub(crate) fn reserve(&mut self, id: &str) {
        self.fresh.insert(id.to_owned());
    }

    pub(crate) fn task_id(&mut self) -> Result<TaskId, IdError> {
        let (set, fresh) = (self.set, &self.fresh);
        let taken = |s: &str| set.id_taken(s) || fresh.contains(s);
        let id = TaskId::generate(self.id_gen, &taken)?;
        self.fresh.insert(id.as_str().to_owned());
        Ok(id)
    }
}

#[cfg(test)]
/// Every edit is an insertion at a line boundary, a replacement of one task line's text, or a
/// deletion of whole lines (R-3.1.41), as every in-place operation's edits are.
pub(crate) fn line_local(note: &crate::format::ParsedNote, edits: &[crate::format::Edit]) -> bool {
    let starts: Vec<usize> = note
        .lines()
        .iter()
        .map(|l| l.start)
        .chain([note.source().len()])
        .collect();
    let task_lines: Vec<crate::model::Span> =
        note.tasks.iter().map(|t| t.location.line_span).collect();
    edits.iter().all(|e| {
        let r = e.range;
        (r.is_empty() && starts.contains(&r.start))
            || task_lines.contains(&r)
            || (starts.contains(&r.start) && starts.contains(&r.end) && e.replacement.is_empty())
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests;
