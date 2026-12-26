// SPDX-License-Identifier: AGPL-3.0-or-later
//! The request and response shapes every client shares (R-3.10.2). Field names and
//! enum spellings follow `app/src/core/types.ts`; where a core type already has a serde shape
//! (`ParsedNote`, `ChangeRecord`, `Actor`, `ParseError`, spans, ids, paths, dates) it is used
//! as is, so there is one definition of each shape.

use crate::format::ParsedNote;
use crate::history::{Actor, ChangeId, ChangeOp};
use crate::ids::TaskId;
use crate::index::{Blocker, LinkedTask, Progress, RelatedTask};
use crate::merge::ConflictInfo;
use crate::model::{DateValue, Priority, Span, TaskStatus};
use crate::ops::{FieldChange, NewTask, Target};
use crate::paths::VaultPath;
use crate::project::ProjectStatus;
use crate::query::{Group, ParseError, SortKey};
use crate::vault::ContentHash;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// Dates as `YYYY-MM-DD` strings (the core's convention), written as the query's dates are and
/// read with the vault format's own date parser (R-3.1.17, R-3.10.2), so a request date is
/// exactly `YYYY-MM-DD`: forms `jiff` would also take (`20261128`, `+002026-11-28`, a date
/// with a time) are refused.
pub(crate) mod date_text {
    use jiff::civil::Date;
    use serde::Deserializer;

    use crate::model::DateValue;

    pub use crate::query::ast::date_serde::opt::serialize;

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Date>, D::Error> {
        crate::query::ast::date_serde::opt::deserialize_with(d, |text| match text.parse() {
            Ok(DateValue::Date(date)) => Ok(date),
            _ => Err("expected a date as YYYY-MM-DD"),
        })
    }
}

/// A mounted vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultSummary {
    /// The id the app gave the vault when it opened it.
    pub id: String,
    /// The vault's name (`.allmend/config.toml`).
    pub name: String,
    /// Where it lives.
    pub location: VaultLocation,
    /// The first day of its week (`week_start`, R-3.3.4): `monday` … `sunday`; the app's calendar
    /// grid starts its weeks on it.
    pub week_start: String,
    /// Its in-between task statuses, in order (`statuses`, R-3.1.65, R-3.10.24): the status
    /// menu's and `group: status`'s.
    pub statuses: Vec<String>,
    /// How many days its history keeps every change (`history_days`, R-3.3.100): Settings shows
    /// and changes it.
    pub history_days: u32,
    /// Its templates folder (`templates`, R-3.1.75), as the config names it: the app offers "Add
    /// starter templates" on that folder's row (R-3.10.50, R-3.6.146).
    pub templates: String,
}

/// Where a vault lives (`app/src/core/types.ts` `VaultSummary.location`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VaultLocation {
    /// In the browser: a picked folder or OPFS (the web client).
    Browser,
    /// A folder on local disk (the desktop shell).
    Folder {
        /// Its absolute path, as the user knows it.
        path: String,
    },
}

/// A task, addressed by note and line, and by id when it has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskAddress {
    /// The vault id.
    pub vault: String,
    /// The note.
    pub path: VaultPath,
    /// The task's line, 1-based.
    pub line: u32,
    /// Its `@id`, if any; preferred over the line when the task moved.
    pub id: Option<TaskId>,
}

/// What a title mark is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleMarkKind {
    /// A link (`[[…]]` or a markdown link).
    Link,
    /// A `#tag`.
    Tag,
}

/// A link or tag inside a task's title, as byte offsets into the title (R-3.10.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleMark {
    /// Link or tag.
    pub kind: TitleMarkKind,
    /// Bytes in the title.
    pub span: Span,
    /// The link's target as written, or the tag without `#`.
    pub target: String,
    /// A link as `resolve_link` takes it, so a click on it can open what it points at
    /// (R-3.6.13); left out of the JSON for a tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<crate::index::LinkRef>,
    /// A link's heading part, if any, so its chip can show `Title › Heading` (R-3.6.96); left
    /// out of the JSON otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// A link's own text (`[[Note|text]]`, `[text](…)`), if any, which its chip shows in place
    /// of the title (R-3.6.96); left out of the JSON otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// A project, briefly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectBrief {
    /// Its key.
    pub key: String,
    /// Its title.
    pub title: String,
}

/// One row of a task list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRow {
    /// The vault id.
    pub vault: String,
    /// The note.
    pub path: VaultPath,
    /// The line, 1-based.
    pub line: u32,
    /// `@id`.
    pub id: Option<TaskId>,
    /// The line's own checkbox (R-3.2.41): a task closed with its tree (an open task under a
    /// done or cancelled one) stays open here, while `done`, `cancelled`, `status_name` and
    /// `blocked` follow the task it closes with.
    pub status: TaskStatus,
    /// Title (tokens removed; tags and links kept).
    pub title: String,
    /// Links and tags in the title, by their bytes in it.
    pub title_marks: Vec<TitleMark>,
    /// Tags on the task line.
    pub tags: Vec<String>,
    /// The day it is due on for the viewer: a time in UTC or with an offset on the viewer's
    /// zone's day, a date or floating time as written (R-3.1.62, R-3.2.5).
    #[serde(with = "date_text")]
    pub due: Option<Date>,
    /// `HH:MM` when the due token has a time: in the viewer's zone, or as written when floating.
    pub due_time: Option<String>,
    /// `@due` as written in the note (`2026-11-28T12:00Z`), `None` without one.
    pub due_value: Option<DateValue>,
    /// Start date, on the viewer's day.
    #[serde(with = "date_text")]
    pub start: Option<Date>,
    /// Done date, on the viewer's day (an instant in their zone, R-3.1.62): the completion it
    /// counts with, so for a task closed with its tree the closing task's above it (R-3.2.41).
    #[serde(with = "date_text")]
    pub done: Option<Date>,
    /// `HH:MM` when `@done` has a time: in the viewer's zone, or as written when floating
    /// (R-3.1.46: the app, CLI and MCP stamp completions with their instant); as `done`, the
    /// completion it counts with (R-3.2.41).
    pub done_time: Option<String>,
    /// Priority (R-3.1.18).
    pub priority: Option<Priority>,
    /// The in-between status an open task shows (R-3.1.65, R-3.10.24): as the vault's config
    /// spells it, else as written; `None` without one, on done and cancelled tasks and on a task
    /// closed with its tree (R-3.2.41).
    pub status_name: Option<String>,
    /// Assignees.
    pub assignees: Vec<String>,
    /// The project.
    pub project: Option<ProjectBrief>,
    /// The title of the note the task is in.
    pub note_title: String,
    /// Headings the task is under.
    pub heading_path: Vec<String>,
    /// Cancelled date, on the viewer's day: as `done`, the completion it counts with (R-3.2.41).
    #[serde(with = "date_text")]
    pub cancelled: Option<Date>,
    /// `HH:MM` when `@cancelled` has a time, as [`TaskRow::done_time`] (R-3.2.41).
    pub cancelled_time: Option<String>,
    /// Has an `@every` rule.
    pub recurring: bool,
    /// The `@every` rule as data a client can word, when it reads as a rule (R-3.10.21).
    pub recurrence: Option<Recurrence>,
    /// How the list this row is in is grouped (its query's `group:` line), so a client can head
    /// each group: by `due` date or by `project`; `None` when the list is not grouped (R-3.6.30).
    pub group: Option<Group>,
    /// The task it is a subtask of, in the same note (R-3.2.32): a list nests it under that row,
    /// or names it ("in: …") when the parent is not in the list (R-3.6.67).
    pub parent: Option<RelatedTask>,
    /// How many tasks it is nested under in its note: 0 for a top-level task.
    pub depth: u32,
    /// How many direct subtasks are done or cancelled, of how many; `None` without subtasks.
    pub progress: Option<Progress>,
    /// Whether an open blocker blocks it (R-3.2.34, R-3.10.29): worked out, never written;
    /// `false` for a task closed with its tree (R-3.2.41).
    #[serde(default)]
    pub blocked: bool,
    /// Its `@blocked-by` values, each once in written order, with the task each resolves to
    /// (`None`: missing, R-3.1.70).
    #[serde(default)]
    pub blocked_by: Vec<Blocker>,
    /// Who holds it, when it is claimed (R-3.3.79, R-3.10.30), with `stale` when it has been
    /// unchanged for the vault's `claim_stale_minutes`: worked out, never written.
    #[serde(default)]
    pub hold: Option<crate::ops::Hold>,
    /// Whether an open task waits on it (its `@blocked-by` resolves to this one, R-3.2.34):
    /// completing it then asks for an Outcome (R-3.6.71, R-3.10.31). Worked out, never written.
    #[serde(default)]
    pub blocking: bool,
    /// The first line of its prose (R-3.1.61) as a preview card shows a line, for the row's
    /// description line (R-3.6.167): links as their text, markers dropped, at most 120
    /// characters (a cut line ends in "…"); empty without prose.
    #[serde(default)]
    pub description: Vec<PreviewPart>,
    /// How many files and notes are attached to it, as its detail lists them (R-3.6.39): the
    /// files that are not notes its line and its subtree link to (R-3.10.12) and the notes its
    /// `Context:` list links to, each once; counted for the row's paperclip.
    #[serde(default)]
    pub attachments: u32,
}

/// A task's `@every` rule as data (R-3.10.21): the canonical text, what it repeats on, and the
/// due date completing the task today would give its next instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recurrence {
    /// The canonical rule text (`monday,friday`, `2w!`).
    pub rule: String,
    /// What it repeats on.
    pub repeat: RepeatData,
    /// `!`: counted from the completion date.
    pub from_completion: bool,
    /// The next instance's due date if the task were completed today.
    #[serde(with = "date_text")]
    pub next: Option<Date>,
}

/// The default of a month rule's `every`: each month.
fn one() -> u32 {
    1
}

/// What a rule repeats on ([`crate::recurrence::Repeat`]), for clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepeatData {
    /// Every day.
    Day,
    /// Monday to Friday.
    Weekday,
    /// The listed days, in week order.
    Weekdays {
        /// `mon` … `sun`.
        days: Vec<String>,
    },
    /// Every `n` units.
    Interval {
        /// How many.
        n: u32,
        /// `day`, `week`, `month` or `year`.
        unit: String,
    },
    /// That day of every `every`th month (`month on 15`, `3m on 15`).
    MonthOn {
        /// Every how many months, 1 or more; 1 when absent.
        #[serde(default = "one")]
        every: u32,
        /// 1 to 31.
        day: u8,
    },
    /// The last day of every `every`th month (`month on last`, `3m on last`).
    MonthLast {
        /// Every how many months, 1 or more; 1 when absent.
        #[serde(default = "one")]
        every: u32,
    },
    /// An ordinal weekday of every `every`th month (`month on first monday`).
    MonthWeekday {
        /// Every how many months, 1 or more; 1 when absent.
        #[serde(default = "one")]
        every: u32,
        /// `first`, `second`, `third`, `fourth` or `last`.
        nth: String,
        /// `mon` … `sun`.
        day: String,
    },
    /// That date every year.
    YearOn {
        /// 1 to 12.
        month: u8,
        /// 1 to 31.
        day: u8,
    },
}

/// Which tasks a list shows by status: the "To do · Done · All" choice (R-3.10.18). It replaces
/// the query's own status term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusChoice {
    /// Open tasks.
    Open,
    /// Done and cancelled tasks, by completion, newest first.
    Done,
    /// Every task.
    All,
}

/// The fields a task added to a list takes from it (R-3.10.19): from the "Add task" row's list,
/// or the simple fields a view's query fixes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDefaults {
    /// `@due`, `YYYY-MM-DD`.
    #[serde(default, with = "date_text", skip_serializing_if = "Option::is_none")]
    pub due: Option<Date>,
    /// A project key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// A tag, without `#`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// A priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// A status of the vault (R-3.1.65), as its config spells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

impl TaskDefaults {
    /// Whether no field is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// A folder of the notes tree (R-3.10.14): its direct subfolders, notes and other files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderEntry {
    /// The vault id.
    pub vault: String,
    /// The folder, `""` for the vault's root.
    pub path: String,
    /// Its name (the vault's name for the root).
    pub name: String,
    /// Its direct subfolders, by path, alphabetical.
    pub folders: Vec<String>,
    /// Its direct notes, by file name (R-3.6.41).
    pub notes: Vec<NoteSummary>,
    /// Its direct files that are not notes, by file name (R-3.10.14, R-3.1.68).
    pub files: Vec<FileSummary>,
}

/// What kind of file a file that is not a note is, by its extension (R-3.10.14): what the notes
/// tree's icon shows and what opening it does (R-3.6.62).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// `.pdf`.
    Pdf,
    /// One of R-3.6.36's image extensions.
    Image,
    /// Anything else.
    Other,
}

/// A file that is not a note, as the notes tree lists it (R-3.10.14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSummary {
    /// The path.
    pub path: VaultPath,
    /// The file name, with its extension.
    pub name: String,
    /// Its kind, by extension.
    pub kind: FileKind,
    /// Its size in bytes.
    pub size: u64,
}

/// A built-in view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinView {
    /// Inbox (06).
    Inbox,
    /// Today: `views/Today.md`'s query, or the default one.
    Today,
    /// Upcoming: `views/Upcoming.md`'s query, or the default one.
    Upcoming,
}

/// What to list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskQuery {
    /// A built-in view.
    Builtin {
        /// Which.
        view: BuiltinView,
    },
    /// A project's tasks (with its sub-projects').
    Project {
        /// The project key.
        key: String,
    },
    /// A query in the 02 language.
    Query {
        /// Its text.
        text: String,
        /// At most this many rows the query matches itself, the first in its order (the blocker
        /// search's matches, R-3.6.69); none is every match. Per vault when several are asked.
        /// In To do, the ticked subtasks under the kept rows come on top of the limit (R-3.2.41).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
}

/// A task list, or why the query does not parse.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskQueryResult {
    /// Whether the query parsed.
    pub ok: bool,
    /// The tasks, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Vec<TaskRow>>,
    /// The parse error, when it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ParseError>,
    /// The query's `sort:` keys, so the lists of several vaults can be merged into one order
    /// (`merge::task_results`); empty when the list is in path order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sort: Vec<SortKey>,
    /// The query's `group:` (R-3.6.30), absent when the list is not grouped; the merge of
    /// several vaults' lists groups every row by the first vault's (`merge::task_results`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Group>,
    /// With `group: status`, the vault's statuses in config order (R-3.1.65, R-3.2.25), so the
    /// merge of several vaults' lists orders the groups as the first vault does
    /// (`merge::task_results`); empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<String>,
    /// Whether the query names a status other than open, so the status choice does not apply
    /// (R-3.10.18).
    #[serde(default)]
    pub status_fixed: bool,
    /// The fields a task added to this list takes (R-3.10.19), when the list fixes any.
    #[serde(default)]
    pub defaults: Option<TaskDefaults>,
    /// In a list merged from several vaults ("All vaults"), each vault whose query did not
    /// parse, in vault order; the list holds the other vaults' tasks (R-3.6.31). Empty for one
    /// vault's own list, whose error is `error`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<VaultQueryError>,
}

/// A vault whose query did not parse, in a list merged from several vaults (R-3.6.31).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultQueryError {
    /// The vault.
    pub vault: String,
    /// Its parse error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ParseError>,
}

/// The task detail panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDetail {
    /// The task.
    pub task: TaskRow,
    /// Its prose: the description lines outside its `Comments:`, `Log:` and `Context:` lists, its
    /// Outcome and a run's `Inputs:` (R-3.1.61), which `comments`, `outcome` and the context give.
    pub description: Vec<String>,
    /// Its direct subtasks.
    pub subtasks: Vec<TaskRow>,
    /// Links to the task (by its id).
    pub backlinks: Vec<Backlink>,
    /// Changes to its note, newest first.
    pub history: Vec<ChangeEntry>,
    /// The files that are not notes linked from the task's line and its subtree, resolved, in
    /// order of appearance, each once (R-3.10.12).
    pub attachments: Vec<VaultPath>,
    /// The notes attached to it: those its `Context:` list (R-3.1.72) links to, resolved, in
    /// written order, each once (R-3.6.39; decision
    /// 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list).
    #[serde(default)]
    pub notes: Vec<AttachedNote>,
    /// Its `@remind` values, as written.
    pub reminders: Vec<String>,
    /// The tasks whose `@blocked-by` resolves to it, in path and line order (R-3.2.34).
    #[serde(default)]
    pub blocks: Vec<LinkedTask>,
    /// Its own Outcome (R-3.1.71), the text after `Outcome:`; `None` without one.
    #[serde(default)]
    pub outcome: Option<String>,
    /// Its comments (R-3.1.89): those of its `Log:` and `Comments:` lists, in line order, each
    /// `{at, author, text, line, last_line}`; the index in this list is what `edit_comment` and
    /// `delete_comment` name.
    #[serde(default)]
    pub comments: Vec<crate::format::Comment>,
    /// What each of its blockers that resolves answered, in `blocked_by` order (R-3.10.31):
    /// the decision handoff read in one call.
    #[serde(default)]
    pub answers: Vec<Answer>,
    /// The run it is in, the run's own task included (R-3.10.44); `None` outside a run.
    #[serde(default)]
    pub run: Option<RunState>,
    /// Its options when it is a decision (R-3.1.77: a direct subtask points at a section), in
    /// order; empty for any other task (R-3.10.44).
    #[serde(default)]
    pub options: Vec<DecisionOption>,
}

/// A run as a task's panel shows it (R-3.10.44; docs/proposals/procedures.md step 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunState {
    /// The run's task (the one with `@procedure`), in the same note.
    pub task: RelatedTask,
    /// The `@procedure` value, as written (trimmed).
    pub named: String,
    /// The procedure it names; `None` when that is no procedure of the vault.
    pub procedure: Option<NoteSummary>,
    /// How far along: the run's steps (its direct subtasks) closed, of how many.
    pub progress: Progress,
    /// The first open decision of the run, in document order: what the run waits on.
    pub waiting: Option<RelatedTask>,
    /// The decisions decided whose branch is not in the run yet and can be added (R-3.1.79):
    /// "Continue the run" adds them.
    pub pending: Vec<RelatedTask>,
    /// Whether the procedure's steps changed since the run started (§Q1 (a), R-3.1.81): its
    /// branches come from the procedure as it is now.
    pub changed: bool,
}

/// One option of a decision (R-3.10.44): what the decision dialog offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionOption {
    /// Its number among the decision's direct subtasks, from 1: what `complete`'s `option`
    /// takes.
    pub number: u32,
    /// Its line, 1-based.
    pub line: u32,
    /// Its title without the arrow and the section link.
    pub label: String,
    /// The section it continues with; `None` for an option that only records the choice.
    pub section: Option<String>,
    /// Whether it is ticked.
    pub ticked: bool,
}

/// What a blocker's person answered (R-3.10.31, docs/proposals/agent-collaboration.md
/// "Summary" 5): the blocker's Outcome, its ticked options (done direct subtasks) and the notes
/// those link to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// The `@blocked-by` value, trimmed: the blocker's `@id`.
    pub id: String,
    /// The blocker's Outcome (R-3.1.71), `None` without one.
    pub outcome: Option<String>,
    /// Its direct subtasks that are done (`[x]`), in note order.
    pub ticked: Vec<RelatedTask>,
    /// The notes the Outcome and the ticked options link to, each once, in order of appearance.
    pub notes: Vec<AnswerNote>,
}

/// A note an answer links to (R-3.10.31).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerNote {
    /// The note.
    pub path: VaultPath,
    /// Its title.
    pub title: String,
    /// Its whole text when it is at most [`ANSWER_NOTE_TEXT_BYTES`] bytes, else `None`.
    pub text: Option<String>,
}

/// The largest note an answer gives whole (R-3.10.31): 4 KiB (assumed 2026-11-29, not
/// confirmed), so a decision note comes with the answer and a long one is read on its own.
pub const ANSWER_NOTE_TEXT_BYTES: usize = 4096;

/// A note attached to a task (`TaskDetail::notes`, R-3.6.39).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachedNote {
    /// The note.
    pub path: VaultPath,
    /// Its title.
    pub title: String,
}

/// A file added to the vault (R-3.10.10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedAttachment {
    /// Where it is (an existing file with the same bytes, when there was one).
    pub path: VaultPath,
    /// The text to insert into the note: `![[<path>]]`.
    pub link: String,
}

/// A file in the vault that is not a note, with the notes linking to it (R-3.10.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    /// The file.
    pub path: VaultPath,
    /// Its size in bytes.
    pub size: u64,
    /// The notes with a link resolving to it, in path order.
    pub linked_from: Vec<VaultPath>,
}

/// One file that is not a note, for its page (R-3.6.63): its size and the notes linking to it
/// with their titles, without listing every file in the vault.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    /// The file.
    pub path: VaultPath,
    /// Its size in bytes.
    pub size: u64,
    /// The notes with a link resolving to it (as `linkedFrom` in [`AttachmentInfo`]), with
    /// their titles, in path order.
    pub linked_from: Vec<NoteSummary>,
}

/// The task a backlink is written in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacklinkTask {
    /// Its title.
    pub title: String,
    /// Its status.
    pub status: TaskStatus,
}

/// A note or task linking here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backlink {
    /// The vault id.
    pub vault: String,
    /// The linking note.
    pub path: VaultPath,
    /// Its title.
    pub title: String,
    /// The link's line, 1-based.
    pub line: u32,
    /// The linking line as a preview card shows a line (R-3.10.38, R-3.6.166): links as their
    /// text, markers and tokens dropped.
    pub excerpt: String,
    /// The task the link is in, if any.
    pub task: Option<BacklinkTask>,
}

/// A project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    /// The vault id.
    pub vault: String,
    /// Its key.
    pub key: String,
    /// Its title.
    pub title: String,
    /// Its `index.md` (`<folder>/index.md`), whether or not it exists yet.
    pub path: VaultPath,
    /// Its folder.
    pub folder: String,
    /// Its `index.md`, when it exists.
    pub index: Option<VaultPath>,
    /// Open tasks in it and its sub-projects: a subtask is part of its parent's work and is not
    /// counted where its parent task is in the project too, while one filed into another project
    /// by its own `@project` counts there (product owner 2026-12-04; R-3.6.60, R-3.6.61).
    pub open_tasks: usize,
    /// Its own status, the `status:` of its `index.md` (R-3.1.67, R-3.10.24); a project inside a
    /// closed one keeps its own here, and the app works out that it is closed (R-3.6.60).
    pub status: ProjectStatus,
}

/// A note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSummary {
    /// The vault id.
    pub vault: String,
    /// The path.
    pub path: VaultPath,
    /// The title.
    pub title: String,
}

/// What the "Start procedure" dialog previews (R-3.10.54): the fields `start_procedure` takes
/// (R-3.10.43), read the same way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPreviewRequest {
    /// The procedure note (letter case ignored).
    pub procedure: VaultPath,
    /// The inputs' values by name; an empty one is left as `{{name}}`, as the run keeps it.
    #[serde(default)]
    pub inputs: std::collections::BTreeMap<String, String>,
    /// Where the run would go; absent or null: the default (§Q2 (a)).
    #[serde(default)]
    pub target: Option<Target>,
    /// The run's title; absent: the procedure's title, then `: ` and the first input given.
    #[serde(default)]
    pub title: Option<String>,
}

pub use crate::ops::{PreviewOption, PreviewSection, PreviewStep, RunPreview};

/// A procedure (R-3.10.43): a note marked `type: procedure` (R-3.1.77).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcedureSummary {
    /// The vault id.
    pub vault: String,
    /// The note.
    pub path: VaultPath,
    /// Its title.
    pub title: String,
    /// The key of the project whose folder it is in, at any depth; null for a vault-wide one.
    pub project: Option<String>,
    /// Its inputs, in the order "Start procedure" asks for them.
    pub inputs: Vec<String>,
}

/// What the side panel shows of a procedure being written (R-3.10.52, R-3.6.165): the check of
/// text the editor holds, read as `Procedure::read` reads it, with the per-note problems lint
/// reports for it (R-3.1.80). `session::procedure_check` gives null for a note that is no
/// procedure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcedureCheck {
    /// The inputs `inputs:` lists, in order.
    pub inputs: Vec<String>,
    /// How many steps it has: the top-level tasks of the main path and of every section.
    pub steps: usize,
    /// Its `##` sections' names, in order.
    pub sections: Vec<String>,
    /// How many decision points it has (R-3.1.77).
    pub decisions: usize,
    /// Its per-note problems, in the order of their lines.
    pub problems: Vec<ProcedureProblem>,
}

/// One per-note problem of a procedure (R-3.1.80, R-3.10.52): `procedure-missing-section`,
/// `procedure-unknown-input` or `procedure-invalid-inputs`, as lint reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcedureProblem {
    /// Lint's code.
    pub code: crate::lint::Code,
    /// Lint's severity for the code.
    pub severity: crate::lint::Severity,
    /// The 1-based line it is on.
    pub line: u32,
    /// The section an option names, or the input a `{{…}}` names; null for `inputs:`.
    pub name: Option<String>,
}

/// One of the "/" menu's procedure items (R-3.6.99, R-3.10.53): what `edit_procedure` inserts in
/// a procedure being written. The labels are the app's, from its catalogue; the arrow, the link
/// and the markers are the format's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProcedureOp {
    /// A decision at the cursor's line, at its list's indentation: the question with an option
    /// `yes` pointing at a new section and an option `no` that only records the choice; and at
    /// the note's end that section (`section`, or the next free name: `section 2`, …) with one
    /// step, `…`.
    Decision {
        /// The question's text (selected afterwards, so typing replaces it).
        question: String,
        /// The option that leads to the new section.
        yes: String,
        /// The option that only records the choice.
        no: String,
        /// The new section's name.
        section: String,
    },
    /// A `## ` heading with the cursor after it and an empty step under it: on the cursor's
    /// line outside a list (in its place when blank), else after the list the cursor is in.
    Section,
    /// `{{name}}` at the cursor and `name` added to `inputs:` (the key made when missing, one
    /// name made a list, the order kept, a name there already left alone).
    Input {
        /// The input's name, as typed (trimmed).
        name: String,
        /// The cursor's place in its line, in UTF-8 bytes from the line's start.
        column: usize,
    },
}

/// One replacement in the text an edit was asked of: `span` (byte offsets into that text)
/// replaced by `insert`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextChange {
    /// The bytes replaced (empty for an insertion).
    pub span: Span,
    /// Their replacement.
    pub insert: String,
}

/// What a "/" procedure item writes (R-3.10.53): its replacements in the text, in order and
/// apart, applied together as one editor change, and the selection afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcedureEdit {
    /// The replacements, in the order of their spans, none overlapping.
    pub changes: Vec<TextChange>,
    /// The selection afterwards, as byte offsets into the edited text: `start` the anchor, `end`
    /// the head (equal for a cursor).
    pub selection: Span,
}

/// A note's text, hash and parse.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteDocument {
    /// The vault id.
    pub vault: String,
    /// The text.
    pub text: String,
    /// Its hash, to pass back as `expected`.
    pub hash: ContentHash,
    /// The core's parse, with spans.
    pub parsed: ParsedNote,
}

/// What a search looks in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    /// Note titles and text.
    Notes,
    /// Headings.
    Headings,
    /// Tasks.
    Tasks,
}

/// A search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// What it is.
    pub kind: SearchKind,
    /// The vault id.
    pub vault: String,
    /// The note.
    pub path: VaultPath,
    /// The note title, heading or task title.
    pub label: String,
    /// What to write inside `[[…]]`; empty for a task without an `@id`, which is given one
    /// when chosen (`Op::EnsureId`, R-3.6.21).
    pub insert: String,
    /// For a task: where it is, so one without an `@id` can be given one.
    #[serde(default)]
    pub task: Option<TaskAddress>,
}

/// What a link is to point at (R-3.10.38).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkTo {
    /// A note, or a heading in it.
    Note {
        /// The note.
        path: VaultPath,
        /// A heading of it.
        #[serde(default)]
        heading: Option<String>,
    },
    /// A task, by its `@id`.
    Task {
        /// The task's id.
        id: TaskId,
    },
    /// A web address (`http` or `https`).
    Web {
        /// The address.
        address: String,
    },
    /// A file that is not a note (R-3.1.59), by its path (R-3.3.99).
    File {
        /// The file.
        path: VaultPath,
    },
}

/// One bookmark (R-3.3.99): a list item of the bookmarks note and its first link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bookmark {
    /// Its line in the bookmarks note, 1-based: what `unbookmark` and `move_bookmark` take.
    pub line: u32,
    /// The link as written, for its state and to open it.
    pub link: LinkQuery,
    /// The link's own text (`[[Plan|text]]`), if any.
    pub text: Option<String>,
    /// What it points at now; `missing` when nothing (shown as missing, never dropped).
    pub state: LinkState,
}

/// The vault's bookmarks (R-3.3.99), in the note's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bookmarks {
    /// The vault id.
    pub vault: String,
    /// The bookmarks note (`bookmarks` in `config.toml`), whether it exists or not.
    pub path: VaultPath,
    /// The bookmarks.
    pub items: Vec<Bookmark>,
}

/// A link as the app has it from the core's parse, to get its state (R-3.10.38).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkQuery {
    /// What kind of link it is.
    pub kind: crate::model::LinkKind,
    /// How it was written.
    pub syntax: crate::model::LinkSyntax,
    /// The target as the parse gives it (without the heading part).
    pub target: String,
    /// The heading part, if any.
    #[serde(default)]
    pub heading: Option<String>,
    /// The note it is written in, when not the call's `from`: a task list asks for all its
    /// titles' links in one call though they are written in different notes (R-3.6.96).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<VaultPath>,
}

/// What a link points at now, for its chip (R-3.10.38).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkState {
    /// A note.
    Note {
        /// Its path.
        path: VaultPath,
        /// Its title.
        title: String,
        /// For a heading link: whether the note has that heading.
        heading_found: Option<bool>,
    },
    /// A task.
    Task {
        /// Its note.
        path: VaultPath,
        /// Its line, 1-based.
        line: u32,
        /// Its title.
        title: String,
        /// Open, done or cancelled: its own checkbox (R-3.2.41).
        status: crate::model::TaskStatus,
        /// The status an open task shows (R-3.1.65); `None` for a task closed with its tree
        /// (R-3.2.41).
        status_name: Option<String>,
        /// Blocked by an open task (R-3.10.29); `false` for a task closed with its tree
        /// (R-3.2.41).
        blocked: bool,
        /// Who holds it (R-3.10.30); empty when nobody does.
        held_by: Vec<String>,
    },
    /// A file that is not a note.
    File {
        /// Its path.
        path: VaultPath,
        /// Its kind, as the notes tree gives it (R-3.10.14).
        file_kind: FileKind,
    },
    /// A web address.
    Web {
        /// The address.
        address: String,
    },
    /// Nothing in the vault.
    Missing,
}

/// What a link's preview card shows (R-3.10.38).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkPreview {
    /// A note's title, folder and first lines.
    Note {
        /// Its path.
        path: VaultPath,
        /// Its title.
        title: String,
        /// Its folder, `None` at the top.
        folder: Option<String>,
        /// Its first lines after the title, each as plain text parts.
        lines: Vec<Vec<PreviewPart>>,
    },
    /// A task's detail.
    Task {
        /// As `get_task` gives it.
        task: Box<TaskDetail>,
    },
    /// A file.
    File {
        /// Its path.
        path: VaultPath,
        /// Its kind, as the notes tree gives it (R-3.10.14).
        file_kind: FileKind,
    },
    /// A web address; nothing is fetched.
    Web {
        /// The address.
        address: String,
    },
}

/// What an embed of a note (`![[Note]]`, `![[Note#Heading]]`) draws (R-3.10.40): the note's text
/// or section, or why it draws as a link instead.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Embed {
    /// The note (or its section), to draw read-only.
    Note(Box<NoteEmbed>),
    /// Nothing in the vault, or something that is neither a note nor a file.
    Missing,
    /// The note, without the heading the embed names.
    MissingHeading {
        /// The note.
        path: VaultPath,
        /// Its title.
        title: String,
        /// The heading as written in the embed.
        heading: String,
    },
    /// A note already drawn above it (the note itself, or one that embeds it): a link.
    Cycle {
        /// The note.
        path: VaultPath,
        /// Its title.
        title: String,
    },
    /// Deeper than [`crate::session::EMBED_DEPTH`] embeds: a link.
    TooDeep {
        /// The note.
        path: VaultPath,
        /// Its title.
        title: String,
    },
    /// Past the [`crate::session::EMBED_NOTES`] notes one embed draws: a link.
    Limit {
        /// The note.
        path: VaultPath,
        /// Its title.
        title: String,
    },
    /// A file that is not a note: drawn as a file embed is (R-3.6.36).
    File {
        /// The file.
        path: VaultPath,
    },
}

/// An embedded note's text, cut and parsed (R-3.10.40).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteEmbed {
    /// The note.
    pub path: VaultPath,
    /// Its title.
    pub title: String,
    /// The heading whose section this is, as the note writes it; `None` for the whole note.
    pub heading: Option<String>,
    /// The heading's line (1-based), where "Open" puts the cursor; `None` for the whole note.
    pub line: Option<u32>,
    /// The note's line (1-based) that `text` starts at.
    pub start_line: u32,
    /// The lines drawn, as written: the whole note without its frontmatter and title heading,
    /// or the section below its heading; blank lines around it left out; at most
    /// [`crate::session::EMBED_LINES`] lines.
    pub text: String,
    /// Whether lines were cut off at the end.
    pub truncated: bool,
    /// The core's parse of `text`, its spans in `text`.
    pub parsed: ParsedNote,
    /// What each of `parsed.links` points at now, in order, resolved from the embedded note.
    pub link_states: Vec<LinkState>,
    /// The embeds alone on their lines in `text` that are not files, each drawn as this one is.
    pub embeds: Vec<EmbedAt>,
}

/// An embed inside an embedded note (R-3.10.40).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EmbedAt {
    /// Its line in the embed's `text`, 1-based.
    pub line: u32,
    /// What it draws.
    pub embed: Embed,
}

/// A piece of a preview card's line (R-3.10.38): the note's text as the core parsed it, markup
/// and task tokens left out, a link as the words its chip shows, an embed by its file's name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewPart {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
    /// A link: its text, else what it points at (a note's title, a task's title, an address).
    Link {
        /// What it shows.
        text: String,
    },
    /// An embed, named, not drawn.
    Embed {
        /// The embedded file's name.
        name: String,
    },
}

/// What a ranked search returns (R-3.2.29, R-3.2.48): notes, tasks, PDF pages, or all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    /// Notes and tasks.
    #[default]
    All,
    /// Notes only.
    Notes,
    /// Tasks only.
    Tasks,
    /// PDF pages only (R-3.2.48).
    Files,
}

/// A ranked search (R-3.2.29): the app's search page and quick open (R-3.6.54, R-3.6.55),
/// MCP `search` and `allmend search` (R-3.3.76).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchRequest {
    /// What was typed: words and `"phrases"` for the full text, query-language terms
    /// (`#tag`, `due:`, `p:`, `project:`, `is:`, 02-queries) as filters.
    pub text: String,
    /// Notes, tasks or both.
    #[serde(default)]
    pub kind: SearchScope,
    /// Quick open (R-3.6.54): notes by title and path only.
    #[serde(default)]
    pub titles: bool,
    /// The tasks' "To do · Done · All" (R-3.6.55); `null` is all. A status term in `text`
    /// wins over it.
    #[serde(default)]
    pub status: Option<StatusChoice>,
    /// Only hits in this folder (a vault path prefix, as `in:`).
    #[serde(default)]
    pub folder: Option<String>,
    /// Only hits in this project (its key) or its sub-projects, as `project:`.
    #[serde(default)]
    pub project: Option<String>,
    /// The most hits to return; `null` is 20.
    #[serde(default)]
    pub limit: Option<usize>,
    /// The device's UI language (a catalogue locale such as `de-CH`), whose stemmer the index
    /// uses; `null` keeps the session's.
    #[serde(default)]
    pub locale: Option<String>,
}

/// The kind of a ranked hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HitKind {
    /// A note.
    Note,
    /// A task.
    Task,
    /// A page of a PDF (R-3.2.48).
    File,
}

/// One ranked hit, best first (R-3.2.29).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankedHit {
    /// Note or task.
    pub kind: HitKind,
    /// The vault id.
    pub vault: String,
    /// The note (the task's note for a task), or the PDF.
    pub path: VaultPath,
    /// The line to open, 1-based: the task's line, or a note's first line with a matched word
    /// (1 when only its title or path matched); 0 for a PDF.
    pub line: u32,
    /// The note's or the task's title; a PDF's file name.
    pub title: String,
    /// The text around the matched words, whitespace collapsed to single spaces.
    pub snippet: String,
    /// The matched words in `snippet`, as UTF-8 byte spans in order.
    pub highlights: Vec<Span>,
    /// The BM25 score with the field boosts; higher is better.
    pub score: f32,
    /// A task hit's row (checkbox and chips); `null` for a note.
    pub task: Option<TaskRow>,
    /// A PDF hit's page, 1-based: its best-matching page (R-3.2.48); `null` for a note or task.
    #[serde(default)]
    pub page: Option<u32>,
    /// A PDF hit's other matching pages, best first (one hit per file); `[]` otherwise.
    #[serde(default)]
    pub more_pages: Vec<u32>,
}

/// A ranked search's answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResult {
    /// The hits, best first, at most the request's limit.
    pub hits: Vec<RankedHit>,
    /// How many hits there were before the limit.
    pub total: usize,
    /// The words and phrases searched as full text, as typed (for "No hits for …").
    pub words: Vec<String>,
    /// The canonical text of the query-language filter applied, if any.
    pub filter: Option<String>,
}

/// The search index of one vault on this device (R-3.3.76).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchIndexStatus {
    /// The vault id.
    pub vault: String,
    /// Where it lives: `disk` (`.allmend/local/search/`) or `memory` (the web build, or a
    /// vault whose index another process is writing).
    pub storage: String,
    /// The stemmer's language, `none` when the language has none.
    pub language: String,
    /// Indexed notes.
    pub notes: usize,
    /// Indexed tasks.
    pub tasks: usize,
    /// The index's size in bytes (its files on disk, or in memory).
    pub bytes: u64,
    /// When it last took in a change (RFC 3339), `null` before the first.
    pub updated: Option<String>,
    /// The PDFs' reading (R-3.2.48).
    #[serde(default)]
    pub pdfs: PdfStatus,
    /// Whether PDFs are being read now.
    #[serde(default)]
    pub scanning: bool,
}

/// How far the vault's PDFs have been read on this device (R-3.2.48).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfStatus {
    /// Every PDF in the vault (outside `.allmend/`).
    pub total: usize,
    /// Read to the end (pages skipped included).
    pub done: usize,
    /// Partly read: more pages to come.
    pub partial: usize,
    /// Not read at all yet.
    pub pending: usize,
    /// Read to the end or found not readable (encrypted, unreadable, too large to open): what
    /// "N of M read" counts (R-3.3.76), one count for the CLI and the app.
    pub read: usize,
    /// Pages skipped across every PDF.
    pub skipped_pages: usize,
    /// Pages of PDFs in the index.
    pub pages: usize,
    /// The PDFs not fully read, in path order: partly read, with pages skipped, encrypted,
    /// unreadable or too large to open.
    pub not_read: Vec<PdfNotRead>,
}

/// A PDF that was not fully read (R-3.2.48).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfNotRead {
    /// The file.
    pub path: VaultPath,
    /// Where its reading stands.
    pub state: crate::pdf::PdfState,
    /// Its pages (0 until it was opened).
    pub pages: u32,
    /// The last page read, 0 for none: pages 1 to it were read or skipped.
    pub read_to: u32,
    /// The pages skipped, and why.
    pub skipped: Vec<crate::pdf::cache::SkippedPage>,
}

/// A change the app asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Op {
    /// Mark done (a recurring task gets its next instance), with the Outcome the person wrote
    /// when it blocked others (R-3.1.71, R-3.10.31): written in the same change; absent, null
    /// or blank writes none and keeps one the task has.
    Complete {
        /// The task.
        task: TaskAddress,
        /// The Outcome, one line.
        #[serde(default)]
        outcome: Option<String>,
        /// The option decided (R-3.10.43): its number among the task's direct subtasks, from
        /// 1, or its label or title (letter case aside); ticked in the same change, the other
        /// direct subtasks not cancelled already cancelled, and a run's decision continues with
        /// its branch (R-3.1.79). Absent: none is ticked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<String>,
    },
    /// Complete every open subtask, at any depth, in one change, leaving the task itself as it
    /// is ("Complete all subtasks", R-3.10.28).
    CompleteSubtasks {
        /// The parent task.
        task: TaskAddress,
    },
    /// Mark cancelled.
    Cancel {
        /// The task.
        task: TaskAddress,
    },
    /// Mark open again.
    Reopen {
        /// The task.
        task: TaskAddress,
    },
    /// Replace the title.
    SetTitle {
        /// The task.
        task: TaskAddress,
        /// The new title.
        title: String,
    },
    /// Replace the title as the app's edit box does, reading its project as capture does
    /// (R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md): the first `#Name` or
    /// `#"Quoted name"` of `title` that is not a tag the task has already
    /// ([`super::Session::title_project`] previews it) is taken out of the title and names the
    /// task's project. An existing project gets the task as triage gives it one (R-3.1.48: a
    /// top-level Inbox task moves into the project, any other gets `@project(key)`); one that
    /// does not exist needs `unknown_project`: `create` makes it (named `project_name`, else as
    /// typed, in `project_folder`) and files the task there, `drop` leaves the task's project as
    /// it is; without an answer the op is `invalid` (field `unknown_project`) and nothing is
    /// written. A title with no such phrase is `set_title`.
    EditTitle {
        /// The task.
        task: TaskAddress,
        /// The new title, as typed.
        title: String,
        /// The answer for a project that does not exist.
        #[serde(default)]
        unknown_project: Option<UnknownProject>,
        /// The name `create` gives the project; absent or null: the name typed.
        #[serde(default)]
        project_name: Option<String>,
        /// The folder `create` makes the project in (`""`, the default: the vault's root).
        #[serde(default)]
        project_folder: String,
    },
    /// Set or clear the due date; a time the task's `@due` has is kept (R-3.6.14).
    SetDue {
        /// The task.
        task: TaskAddress,
        /// `YYYY-MM-DD`, or `None` to clear.
        #[serde(with = "date_text")]
        due: Option<Date>,
    },
    /// Set or clear the time of the task's `@due`, keeping only its date as the caller sees
    /// it: the time is local in the caller's zone and written in UTC (R-3.6.14, R-3.1.62).
    SetDueTime {
        /// The task.
        task: TaskAddress,
        /// `HH:MM`, or `None` to keep only the date.
        time: Option<String>,
    },
    /// Set or clear the priority.
    SetPriority {
        /// The task.
        task: TaskAddress,
        /// The level, or `None`.
        priority: Option<Priority>,
    },
    /// The status menu's choice (R-3.1.66): a status of the vault sets `@status`, `None` removes
    /// it (the checked choice chosen again); either reopens a closed task.
    SetStatus {
        /// The task.
        task: TaskAddress,
        /// A status of the vault, or `None` for no status.
        status: Option<String>,
    },
    /// Give the task an `@id` when it has none (R-3.10.38): a line-local write, in history; the
    /// result's `task` carries the id.
    EnsureId {
        /// The task.
        task: TaskAddress,
    },
    /// Make `blocker` a blocker of `task` (R-3.10.29): `@blocked-by(<its id>)` on the task's
    /// line, the blocker given an `@id` when it has none.
    AddBlocker {
        /// The blocked task.
        task: TaskAddress,
        /// The task it waits on.
        blocker: TaskAddress,
    },
    /// Remove every `@blocked-by(<id>)` from the task's line (R-3.10.29).
    RemoveBlocker {
        /// The blocked task.
        task: TaskAddress,
        /// The blocker's id as the task's `@blocked-by` has it.
        id: String,
    },
    /// Take the task (R-3.10.30, "Take this"): the conditional claim, refused when someone else
    /// holds it, it is closed or blocked or has another status (unless `force`).
    ClaimTask {
        /// The task.
        task: TaskAddress,
        /// Claim a closed (reopening it) or blocked task, or one with another status.
        #[serde(default)]
        force: bool,
    },
    /// Release the task's claim ("Release claim", R-3.10.30): its claim status removed and the
    /// assignee the claim added taken off.
    ReleaseClaim {
        /// The task.
        task: TaskAddress,
    },
    /// Set a project's `status:` (R-3.1.67), with `complete_open` completing its open tasks
    /// first.
    SetProjectStatus {
        /// The project's folder.
        folder: String,
        /// The status.
        status: ProjectStatus,
        /// Complete the project's open tasks first.
        #[serde(default)]
        complete_open: bool,
    },
    /// Triage into a project (01 "Triage").
    SetProject {
        /// The task.
        task: TaskAddress,
        /// The project key.
        project: String,
    },
    /// Take a task out of its project: "No project" in the project picker
    /// (docs/proposals/open-vaults-and-unknown-projects.md §3). Its `@project` token goes; a
    /// top-level task whose project is the folder it is in moves to the Inbox, as triage moves
    /// one out of it (R-3.1.48). A subtask that has its parent's project is `invalid`; a task
    /// with no project is left as it is.
    ClearProject {
        /// The task.
        task: TaskAddress,
    },
    /// Move a task with its subtree to the end of a note.
    Move {
        /// The task.
        task: TaskAddress,
        /// Not supported yet: must be `None`.
        before: Option<TaskAddress>,
        /// The note.
        note: VaultPath,
    },
    /// Change a task's title and tokens; untouched text and unknown tokens stay.
    UpdateTask {
        /// The task.
        task: TaskAddress,
        /// The changes, in order.
        changes: Vec<FieldChange>,
    },
    /// Add a task (it gets an `@id`) to the inbox, a note, a project or under a task.
    CreateTask {
        /// The task.
        task: NewTask,
        /// Where it goes.
        target: Target,
    },
    /// Targeted find/replace edits to a note; each `find` must occur exactly once.
    EditNote {
        /// The note.
        path: VaultPath,
        /// The hash the caller read, if it wants the edit refused when the note changed.
        expected: Option<ContentHash>,
        /// The edits, applied in order.
        edits: Vec<FindReplace>,
    },
    /// Append text to a note (created if missing), optionally under a heading.
    AppendToNote {
        /// The note.
        path: VaultPath,
        /// The text.
        text: String,
        /// The heading (added at the end if missing).
        heading: Option<String>,
    },
    /// Turn a task into a note.
    PromoteToNote {
        /// The task.
        task: TaskAddress,
    },
    /// "New note for this task" (R-3.6.160): a note titled after the task in its project's
    /// folder, else its note's folder, linked into its `Context:` list in the same change;
    /// `created` is the note.
    NewNoteForTask {
        /// The task.
        task: TaskAddress,
    },
    /// Set or clear a task's `@every` rule from its parts (R-3.10.21); the core writes the
    /// canonical text.
    SetRepeat {
        /// The task.
        task: TaskAddress,
        /// What it repeats on, as `TaskRow.recurrence.repeat`; `None` removes the rule.
        repeat: Option<RepeatData>,
        /// `!`: count from the completion date.
        #[serde(default)]
        from_completion: bool,
    },
    /// Remove a task with its subtree and description.
    DeleteTask {
        /// The task.
        task: TaskAddress,
    },
    /// Replace a task's prose (`[]` removes it), keeping its `Comments:`, `Log:` and `Context:`
    /// lists, its Outcome and a run's `Inputs:` as written (R-3.1.61).
    SetDescription {
        /// The task.
        task: TaskAddress,
        /// The lines, without indentation.
        lines: Vec<String>,
    },
    /// Edit the task's `Context:` list (R-3.10.34, R-3.1.72), as "Give this to an agent" and
    /// "Edit context" do (R-3.6.85): every bullet stays as written but those an entry of `remove`
    /// names; each entry of `add` (a link, a task id or a note name, made an entry as
    /// `context_entry` does) that names none of them is appended, then each text of `add_text`
    /// as a bullet without a link. `assign` (`agent:<name>`) is
    /// added to its `@assign` in the same change, the task given an `@id`.
    SetContext {
        /// The task.
        task: TaskAddress,
        /// Links to attach, in order.
        #[serde(default)]
        add: Vec<String>,
        /// Text for the agent to add, each a bullet without a link, written as given (a note
        /// for the agent, R-3.6.85), after `add`: trimmed, a leading list marker dropped; one
        /// with a line break, or that would read back as a link, a task or a quote, `invalid`
        /// (`format::context_text`).
        #[serde(default)]
        add_text: Vec<String>,
        /// Links (or a bullet without a link, exactly as written) to take off.
        #[serde(default)]
        remove: Vec<String>,
        /// An assignee to add with it.
        #[serde(default)]
        assign: Option<String>,
    },
    /// Add a comment to the task (R-3.1.89, R-3.10.51): a bullet of its `Comments:` list (made
    /// when missing) with the time now, local in the vault's zone, and the caller as its author;
    /// a blank text, or one that would read back as other markdown, is `invalid`.
    AddComment {
        /// The task.
        task: TaskAddress,
        /// The comment; several lines and paragraphs are kept.
        text: String,
    },
    /// Change the text of the caller's own comment `index` (R-3.1.89, R-3.10.51): another
    /// author's is `invalid` with the refusal `notOwnComment`; with `expected`, a comment whose
    /// text is no longer that is `conflict`; no comment at `index` is `notFound`.
    EditComment {
        /// The task.
        task: TaskAddress,
        /// The comment's index in `TaskDetail.comments`.
        index: usize,
        /// The new text.
        text: String,
        /// The comment's text as read, to write only while it still says that.
        #[serde(default)]
        expected: Option<String>,
    },
    /// Delete the caller's own comment `index` (R-3.1.89, R-3.10.51), as `edit_comment` checks
    /// it; the `Comments:` line goes with the last comment.
    DeleteComment {
        /// The task.
        task: TaskAddress,
        /// The comment's index in `TaskDetail.comments`.
        index: usize,
        /// The comment's text as read, to delete only while it still says that.
        #[serde(default)]
        expected: Option<String>,
    },
    /// Create a project folder with its `index.md` marked `type: project` (R-3.3.58) in
    /// `folder`; `created` is its `index.md`.
    CreateProject {
        /// The project's name: the folder's name and the note's title.
        name: String,
        /// The folder to make it in (`""`, the default: the vault's root; R-3.6.43).
        #[serde(default)]
        folder: String,
        /// Its key, written into its `index.md` (R-3.1.37): a project made for a `@project(key)`
        /// token keeps the token's value, so the token matches it
        /// (docs/proposals/open-vaults-and-unknown-projects.md §Q8). Absent or null: the key
        /// its folder's name gives (R-3.3.58). A key taken already or not valid is `invalid`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// Make a folder a project: `type: project` in its `index.md`, created when missing
    /// (R-3.10.22); `created` is the `index.md` when it was made.
    MarkProject {
        /// The folder.
        folder: String,
    },
    /// Make a project folder a plain folder again: its `type: project` line goes (R-3.10.22).
    UnmarkProject {
        /// The folder.
        folder: String,
    },
    /// Create a saved view (R-3.10.23): `<views folder>/<name>.md` holding `# <name>` and a
    /// `query` block with `query`; a query that does not parse is `invalid`, a view of that file
    /// name `conflict`. `created` is its path. "Save as view" (R-3.6.55) uses it.
    CreateView {
        /// The view's name, as typed: its heading; the file name is made portable from it.
        name: String,
        /// The query's text (R-3.2.17).
        query: String,
    },
    /// Create a note titled `name` in `folder` (`""`: the vault's root); with `template`, the
    /// note holds that template's expansion (R-3.1.76) instead of `# <name>` (R-3.10.15).
    CreateNote {
        /// The folder.
        folder: String,
        /// The title; the file name is made portable from it.
        name: String,
        /// The template note to make it from (R-3.10.39).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template: Option<VaultPath>,
    },
    /// Start a procedure (R-3.1.78, R-3.10.43): one task for the run with the procedure's main
    /// path as its subtasks, filled in from `inputs`; `task` in the result is the run's task.
    StartProcedure {
        /// The procedure note (letter case ignored).
        procedure: VaultPath,
        /// The inputs' values by name (as `inputs:` writes them, or any spelling of the name
        /// a `{{…}}` would match); a name the procedure lacks is `invalid` (field `inputs`).
        #[serde(default)]
        inputs: std::collections::BTreeMap<String, String>,
        /// Where the run goes; absent or null: the procedure's project's note when it is in a
        /// project's folder, else the Inbox (§Q2 (a)).
        #[serde(default)]
        target: Option<Target>,
        /// The run's title; absent: the procedure's title, then `: ` and the first input given.
        #[serde(default)]
        title: Option<String>,
    },
    /// "Continue the run" (R-3.10.44): adds every pending branch of the run `task` is in (a
    /// decision decided in a plain editor, R-3.1.79), as `lint --fix` does for the vault; a task
    /// in no run, or a run with nothing pending, writes nothing.
    ContinueRun {
        /// Any task of the run: its task, a step or a decision.
        task: TaskAddress,
    },
    /// Mark a note a procedure (R-3.10.43): `type: procedure` in its frontmatter; a procedure
    /// already writes nothing, another `type:` is `invalid`.
    MarkProcedure {
        /// The note (letter case ignored).
        note: VaultPath,
    },
    /// "New procedure" (R-3.1.90, R-3.10.43): a note titled `name` in `folder` (`""`: the
    /// vault's root), named and numbered as `create_note` names a note (R-3.10.15), holding the
    /// example procedure in the language `locale` picks, marked `type: procedure`, in one change;
    /// `created` is its path. `mark_procedure` never writes the example.
    CreateProcedure {
        /// The folder.
        folder: String,
        /// The title; the file name is made portable from it.
        name: String,
        /// The language to write the example in, a locale tag (`de-CH`); any tag picks one.
        locale: String,
    },
    /// Make a procedure a plain note again (R-3.10.43): its `type: procedure` line goes; a
    /// note that is no procedure writes nothing.
    UnmarkProcedure {
        /// The note (letter case ignored).
        note: VaultPath,
    },
    /// Add a template's tasks (R-3.1.76: each top-level task with its subtasks and
    /// description, ids dropped, variables filled in) where `create_task` would put a task at
    /// `target`, in one change (R-3.10.39).
    AddTasksFromTemplate {
        /// The template note.
        template: VaultPath,
        /// Where the tasks go.
        target: Target,
    },
    /// Set `daily_template` in `config.toml` (R-3.3.98), or remove it (`null`).
    SetDailyTemplate {
        /// The template note; `null` removes the key.
        #[serde(default)]
        template: Option<VaultPath>,
    },
    /// Add the starter templates (R-3.1.88, R-3.10.50) of the set `locale` picks that the
    /// templates folder lacks, in one operation (a history change per note, in `changes`);
    /// nothing is written when none is missing, and no note is overwritten. `files` in the
    /// result lists the notes written (empty: all of them are there already). They go into the
    /// templates folder as an existing folder spells it. `invalid` where the storage folds case
    /// and a parent folder is spelt otherwise (R-3.10.16), or a starter name cannot be written
    /// in the templates folder.
    AddStarterTemplates {
        /// The language to write them in, a locale tag (`de-CH`); any tag picks a set.
        locale: String,
    },
    /// Set `history_days` in `config.toml` (R-3.3.100), or remove it (`null`, the default).
    SetHistoryDays {
        /// Days, from 30 to 3650; `null` removes the key.
        #[serde(default)]
        days: Option<u32>,
    },
    /// Bookmark a note, a heading, a view or a file (R-3.3.99): a list item with its link
    /// appended to the bookmarks note, which is made when missing; nothing is written when it is
    /// bookmarked already.
    Bookmark {
        /// What to bookmark: a note (with a heading) or a file.
        target: LinkTo,
    },
    /// Remove the bookmark on `line` of the bookmarks note (R-3.3.99): that one line, when its
    /// link is still `link`.
    Unbookmark {
        /// The bookmark's line, 1-based, as `bookmarks()` gives it.
        line: u32,
        /// Its link as `bookmarks()` gives it; a bookmark on `line` with another link (the note
        /// changed since it was read) is `invalid` with field `link`, and nothing is written.
        link: LinkQuery,
    },
    /// Move the bookmark on `line` to just before the bookmark on `before`, or after the last
    /// one (`null`) (R-3.3.99), when its link is still `link`.
    MoveBookmark {
        /// The bookmark's line, 1-based.
        line: u32,
        /// Its link as `bookmarks()` gives it; checked as `Unbookmark`'s.
        link: LinkQuery,
        /// The bookmark it goes before; `null`: the end of the list.
        #[serde(default)]
        before: Option<u32>,
    },
    /// Open the daily note for `date` (R-3.3.98): the note at the `daily_note` pattern's path for
    /// that day (R-3.1.74), returned in `created`. It is written, holding `# YYYY-MM-DD`, only
    /// when no note has that path (letter case ignored), so opening it again, or on another
    /// device, makes no second note; an existing one is left as it is. A pattern that names no
    /// note is `invalid` with the field `daily_note`.
    OpenDailyNote {
        /// The day, `YYYY-MM-DD`; absent or null: today as the session sees it.
        #[serde(default, with = "date_text")]
        date: Option<Date>,
    },
    /// Create an empty folder (R-3.10.15); `created` is its path.
    CreateFolder {
        /// The folder.
        path: String,
    },
    /// Rename a note; links to it are rewritten (R-3.1.49).
    RenameNote {
        /// The note.
        path: VaultPath,
        /// Its new path.
        to: VaultPath,
    },
    /// Move a note into a folder, keeping its file name; links are rewritten.
    MoveNote {
        /// The note.
        path: VaultPath,
        /// The folder (`""`: the root).
        folder: String,
    },
    /// Rename or move a folder with every file in it; links are rewritten.
    RenameFolder {
        /// The folder.
        from: String,
        /// Its new path.
        to: String,
    },
    /// Rename a note in its folder to a name as typed (R-3.6.42): the core makes the file name
    /// portable as `create_note` does (R-3.10.15), then renames it as `rename_note` does; its
    /// heading is left as written. The new path is returned in `created`.
    RenameNoteAs {
        /// The note.
        path: VaultPath,
        /// The new name, without `.md`.
        name: String,
    },
    /// Rename a folder in its parent to a name as typed (R-3.6.42): the core makes the name
    /// portable as `create_folder` does (R-3.10.15), then renames it as `rename_folder` does; the
    /// new path is returned in `created`.
    RenameFolderAs {
        /// The folder.
        from: String,
        /// The new name.
        name: String,
    },
    /// Delete a note through history (undoable).
    DeleteNote {
        /// The note.
        path: VaultPath,
    },
    /// Delete a folder with every file in it through history (undoable).
    DeleteFolder {
        /// The folder.
        path: String,
    },
    /// Rename a file that is not a note in its folder to a name as typed (R-3.10.25): made
    /// portable, links to it rewritten; the new path is returned in `created`.
    RenameFile {
        /// The file.
        path: VaultPath,
        /// The new name, with its extension.
        name: String,
    },
    /// Move a file that is not a note into a folder, keeping its name; links to it are
    /// rewritten (R-3.10.25). The new path is returned in `created`.
    MoveFile {
        /// The file.
        path: VaultPath,
        /// The folder (`""`: the root).
        folder: String,
    },
    /// Delete a file that is not a note through history (undoable); links to it are left as
    /// written (R-3.10.25).
    DeleteFile {
        /// The file.
        path: VaultPath,
    },
    /// Resolve an open conflict (R-3.6.24) as one write of only its lines, undoable: `mine`
    /// removes the callout, `both` turns the quote into plain text below, `theirs` replaces
    /// the local text with the quote (refused, `conflict`, when the local text is not known
    /// any more). For a conflict copy: `mine` deletes the copy, `theirs` puts the copy's
    /// content in place and deletes the copy, `both` is `invalid`.
    ResolveConflict {
        /// The vault id.
        vault: String,
        /// The note (for a copy: the file it is a copy of).
        path: VaultPath,
        /// The conflict's `id`.
        conflict: String,
        /// What to keep.
        keep: ConflictKeep,
    },
    /// Replace a note's text. `expected` is the hash the text was edited from; when the note
    /// has changed since, the edit is merged onto the current text (R-3.10.6).
    WriteNote {
        /// The vault id.
        vault: String,
        /// The note.
        path: VaultPath,
        /// The hash the app read; `None` creates the note.
        expected: Option<ContentHash>,
        /// The new text.
        text: String,
    },
    /// [`Op::WriteNote`] of a live co-editing session's text (R-3.6.177): its history record
    /// also names the session and everyone else whose typing went into it, so the Changes
    /// feed names them and undoes the session as a whole (§Q16 (a)).
    WriteLiveNote {
        /// The vault id.
        vault: String,
        /// The note.
        path: VaultPath,
        /// The hash the app read; `None` creates the note.
        expected: Option<ContentHash>,
        /// The new text.
        text: String,
        /// The session's id: 1 to 128 of `A-Z a-z 0-9 . _ : -`, the same in all its writes.
        session: String,
        /// Everyone else whose typing went into it (`user:` actors; the writer is left out).
        #[serde(default)]
        coauthors: Vec<Actor>,
    },
}

/// A change to a note that may not have reached the storage: its text before and after
/// (`None`: no note). Replayed with [`crate::session::Session::replay`] (R-3.10.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteIntent {
    /// The note.
    pub path: VaultPath,
    /// Its text before the change.
    pub base: Option<String>,
    /// Its text after the change.
    pub text: Option<String>,
}

/// One find/replace edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindReplace {
    /// Text that must occur exactly once.
    pub find: String,
    /// Its replacement.
    pub replace: String,
}

/// A note whose write was merged onto a newer version (R-3.10.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteMerge {
    /// The note.
    pub path: VaultPath,
    /// The conflict callouts the merge wrote into it.
    pub conflicts: Vec<ConflictInfo>,
}

/// A written file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenFile {
    /// The file.
    pub path: VaultPath,
    /// Its new hash (`None`: removed).
    pub hash: Option<ContentHash>,
}

/// What applying ops did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ApplyResult {
    /// The files written, in order.
    pub files: Vec<WrittenFile>,
    /// The last history change, for undo.
    pub change: Option<ChangeId>,
    /// Every history change the ops made, in order; undo them newest first.
    pub changes: Vec<ChangeId>,
    /// The next instance of a completed recurring task.
    pub next: Option<TaskRow>,
    /// The note a promotion or create made, the folder `create_folder` made; the new path of a
    /// note or folder renamed to a name (`rename_note_as`, `rename_folder_as`); the daily note
    /// `open_daily_note` opened, made or found (R-3.3.98).
    pub created: Option<VaultPath>,
    /// The task the last op acted on or created, where it is now.
    pub task: Option<TaskAddress>,
    /// Writes that were merged onto a newer version of their note.
    pub merges: Vec<NoteMerge>,
    /// Who held the task the last op changed, in the version the write replaced, when someone
    /// did (R-3.10.30): the app tells the person when that moved underneath them ("Sam took
    /// this task a moment ago").
    #[serde(default)]
    pub held_before: Option<crate::ops::Hold>,
}

/// Quick capture parsed as typed: the capture module's own shape (SPEC 3.7).
pub type CapturePreview = crate::capture::Capture;

/// A capture to save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRequest {
    /// The vault id.
    pub vault: String,
    /// What was typed.
    pub text: String,
    /// Chips turned back into text.
    pub ignored: Vec<Span>,
    /// The locale whose grammar parses it.
    pub locale: String,
    /// The user's date format order (`dmy`, `mdy`, `ymd`), which numeric dates are read in
    /// instead of the locale's; absent or null: the locale's (R-3.7.12).
    #[serde(default)]
    pub date_order: Option<crate::capture::DateOrder>,
    /// The fields the list it was added in gives it (R-3.10.19); what was typed wins.
    #[serde(default)]
    pub defaults: Option<TaskDefaults>,
    /// The folder a new `#Name` project is made in (`""`, the default: the vault's root;
    /// R-3.7.15, R-3.6.43).
    #[serde(default)]
    pub project_folder: String,
    /// The task the new one goes under, as its last subtask ("Add subtask", R-3.6.158): then
    /// `>Name` and `#Name` are read as title text, never as where it goes, and the defaults'
    /// project is not used. Absent or null: where the text and the defaults say.
    #[serde(default)]
    pub parent: Option<TaskAddress>,
    /// The new task's description, one entry per line, written as written under it in the same
    /// save (R-3.10.8, R-3.6.167): nothing in it is read as a token; blank lines are dropped.
    #[serde(default)]
    pub description: Vec<String>,
    /// The answer to "Create project “Name”?" for a project the text names that does not exist
    /// (the preview's `project` with `exists: false`; R-3.7.15): `create` makes it and files the
    /// task there, `drop` saves the task without a project. Absent or null: a new `#Name` is
    /// created, as before, and a typed `@project(key)` naming no project is refused (`invalid`,
    /// field `unknown_project`), so no save writes a project that does not exist
    /// (docs/proposals/open-vaults-and-unknown-projects.md). Ignored when the project exists.
    #[serde(default)]
    pub unknown_project: Option<UnknownProject>,
    /// The name of the project `create` makes (one line): absent or null, the `#Name` as typed,
    /// or the token's value. A project made from a typed `@project(key)` keeps `key` as its key
    /// whatever its name, so the token matches it.
    #[serde(default)]
    pub project_name: Option<String>,
}

/// The answer to "Create project “Name”?" for a project typed in a capture or a title edit that
/// does not exist yet (R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnknownProject {
    /// Make it, a top-level project unless a folder is given, and file the task there.
    Create,
    /// Save the task without a project: no `@project` token, the `#Name` taken out of the title.
    Drop,
}

/// A saved capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureResult {
    /// The new task.
    pub task: TaskAddress,
    /// The key of the project a `#Name` created, if it did.
    pub created_project: Option<String>,
    /// Whether the task went to the vault's Inbox (no `>Name`, `#Name` or list project), so
    /// the app says where it went from what was saved, not from a preview.
    pub inbox: bool,
    /// Every history change the save made, in order.
    pub changes: Vec<ChangeId>,
}

/// One entry of the Changes feed: the history record, plus what the feed shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeEntry {
    /// The change id.
    pub id: ChangeId,
    /// The vault id.
    pub vault: String,
    /// Who made it (the core's actor string: `app`, `agent:<name>`, …).
    pub actor: Actor,
    /// When, RFC 3339 in UTC.
    pub at: String,
    /// What it did to the file.
    pub op: ChangeOp,
    /// The files it touched (a rename lists the old path too).
    pub paths: Vec<VaultPath>,
    /// Whether undo can still restore the before-version directly.
    pub undoable: bool,
    /// Review mode does not exist yet: always `true`.
    pub reviewed: bool,
    /// When this outside write removed text another author's change of the last few minutes
    /// added (R-3.3.81, R-3.10.32): those changes, and whether their text is back; `None`
    /// otherwise.
    #[serde(default)]
    pub overwrote: Option<Overwrite>,
    /// What it did to the note's tasks (R-3.3.95, R-3.10.35), in order.
    #[serde(default)]
    pub events: Vec<ActivityEvent>,
    /// For a live co-editing session's write: everyone else whose typing went into it
    /// (R-3.6.177), sorted; empty otherwise.
    #[serde(default)]
    pub coauthors: Vec<Actor>,
    /// For a live co-editing session's write: the session's id, the same in all of its
    /// writes, so the feed groups and undoes them as one (R-3.6.177); `None` otherwise.
    #[serde(default)]
    pub session: Option<String>,
}

/// One event of a change's activity (R-3.10.35).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEvent {
    /// What happened to the task.
    pub kind: crate::history::EventKind,
    /// The task's `@id`, if it has one.
    pub task: Option<String>,
    /// The task's title as of the change.
    pub title: String,
    /// The new status or due date (as written), or the assignee added (`assigned`) or taken off
    /// (`unassigned`); `None` when cleared or for other kinds.
    pub value: Option<String>,
    /// For a blocker event, the `@blocked-by` value.
    pub blocker: Option<String>,
    /// The blocker's title in the vault now, if a task has that id.
    pub blocker_title: Option<String>,
    /// For `blocker_added`: the blocker is a decision a person is to answer now (R-3.6.71).
    pub asks: bool,
    /// For `context`: the bullets added to the task's `Context:` list, in written order.
    pub context: Vec<String>,
}

/// What an outside write replaced (R-3.10.32): the Changes feed flags it with Restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overwrite {
    /// The changes whose added text it removed, oldest first.
    pub changes: Vec<OverwrittenChange>,
    /// Whether every line it removed of theirs is in the note again (restored, or put back by
    /// hand): the feed then offers no Restore.
    pub restored: bool,
}

/// One change an outside write replaced (R-3.10.32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverwrittenChange {
    /// The change.
    pub id: ChangeId,
    /// Who made it.
    pub actor: Actor,
    /// When, RFC 3339 in UTC.
    pub at: String,
}

/// Which changes to list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryFilter {
    /// RFC 3339; only changes at or after it.
    pub since: Option<String>,
    /// `people` (`user:` actors, and `app` and `cli`, which a person drives), `agents`, `devices`
    /// or `apps` (other apps: `external` edits the watcher saw). `system` changes are listed
    /// only unfiltered (R-3.10.7).
    pub actor_kind: Option<String>,
    /// Only changes by this actor (`agent:claude`): an agent in any letter case of its name,
    /// as claims fold it (review question vault-core-session#2), anyone else exactly (R-3.10.7,
    /// R-3.10.33); with `actor_kind`, both apply.
    #[serde(default)]
    pub actor: Option<Actor>,
    /// Only changes that touched this note.
    pub path: Option<VaultPath>,
    /// Only changes in review mode not yet marked as reviewed (R-3.6.23), applied before `limit`.
    #[serde(default)]
    pub unreviewed: bool,
    /// At most this many (newest first), after every other filter; the feed pages by asking for
    /// more (R-3.6.23).
    pub limit: Option<usize>,
}

/// One version of a note (R-3.10.41): one change history keeps of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteVersion {
    /// The change that made it, the id `read_version` and `restore_version` take.
    pub change: ChangeId,
    /// Who made it.
    pub actor: Actor,
    /// When, RFC 3339 in UTC.
    pub at: String,
    /// What the change did to the note.
    pub op: ChangeOp,
    /// Where the note was then (a rename: its new path).
    pub path: VaultPath,
    /// For a rename or move, the path before.
    pub from: Option<VaultPath>,
    /// The version's content hash: the text after the change; for a delete, the text it removed.
    pub hash: Option<ContentHash>,
    /// How many changes compaction merged into it (0: one change; R-3.3.12).
    pub merged: u32,
    /// The change it undid, if it was an undo.
    pub undoes: Option<ChangeId>,
    /// The version it brought back, if it was a restore, and that version's time.
    pub restores: Option<ChangeId>,
    /// The restored version's time, when history still has it.
    pub restores_at: Option<String>,
    /// Whether history still has its text (`read_version` gives it).
    pub available: bool,
    /// Whether it is the note's text now.
    pub current: bool,
    /// What it did to the note's tasks (R-3.3.95), in order.
    pub events: Vec<ActivityEvent>,
}

/// One entry of a note's History (R-3.10.41; version-history §Q-a 2 (a)): an author's run of
/// changes with no gap over 15 minutes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionGroup {
    /// Who made them.
    pub actor: Actor,
    /// The oldest change's time.
    pub start: String,
    /// The newest change's time.
    pub end: String,
    /// The versions, newest first; the first is the entry's version.
    pub versions: Vec<NoteVersion>,
}

/// A note's versions, newest first (R-3.10.41).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteVersions {
    /// The vault id.
    pub vault: String,
    /// The note's path, as the vault spells it.
    pub path: VaultPath,
    /// The entries, newest first.
    pub groups: Vec<VersionGroup>,
    /// Whether history has older versions than the `limit` gave.
    pub more: bool,
}

/// The text of one version (R-3.10.41).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VersionText {
    /// The change.
    pub change: ChangeId,
    /// Where the note was then.
    pub path: VaultPath,
    /// Its text.
    pub text: String,
    /// Its hash.
    pub hash: ContentHash,
    /// The core's parse of `text`, so the app draws it without parsing markdown (E12).
    pub parsed: ParsedNote,
    /// "Compare with current": the lines from this version to the note's text now, in order
    /// (a deleted note's text now is empty).
    pub compare: Vec<DiffLine>,
}

/// One line of a comparison (R-3.10.41).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    /// Whether the line is in both, only in the older text, or only in the newer.
    pub kind: DiffKind,
    /// The line, without its ending.
    pub text: String,
}

/// Where a compared line is (R-3.10.41).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    /// In both.
    Same,
    /// Only in the older text (the version).
    Removed,
    /// Only in the newer text (the note now).
    Added,
}

/// A note deleted within the retention period (R-3.10.41), for "Recently deleted".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedNote {
    /// The vault id.
    pub vault: String,
    /// Where it was.
    pub path: VaultPath,
    /// Its title when it was deleted (its first heading, else its file name), when history
    /// still has its text.
    pub title: Option<String>,
    /// When, RFC 3339 in UTC.
    pub deleted_at: String,
    /// Who deleted it.
    pub actor: Actor,
    /// The delete's change: `restore_version` with it brings the note back.
    pub change: ChangeId,
}

/// Which changes to undo at once (R-3.10.42; docs/proposals/version-history.md step 3): one
/// actor's, or one kind of actor's, at or after `since` and at or before `until`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoSince {
    /// RFC 3339: the oldest change to undo is at or after it.
    pub since: String,
    /// RFC 3339: only changes at or before it (default: now), so a confirmed undo covers what
    /// its dry run showed and nothing made after it.
    #[serde(default)]
    pub until: Option<String>,
    /// Only this actor's changes (an agent in any letter case of its name, R-3.10.7).
    #[serde(default)]
    pub actor: Option<Actor>,
    /// Only this kind's (`people`, `agents`, `devices`, `apps`, as the feed's filter, R-3.10.7);
    /// with `actor`, both apply. One of the two is needed.
    #[serde(default)]
    pub actor_kind: Option<String>,
}

/// What a bulk undo did, or, in a dry run, would do (R-3.10.42).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkUndo {
    /// The vault id.
    pub vault: String,
    /// Whether nothing was written: what a run now would do.
    pub dry_run: bool,
    /// RFC 3339: the newest time a change could have to be covered (`until`, or when it ran);
    /// pass it back as `until` to undo what a dry run showed.
    pub until: String,
    /// The changes undone (would be undone), newest first.
    pub undone: Vec<UndoneChange>,
    /// The changes left as they are, newest first, each with why.
    pub skipped: Vec<SkippedChange>,
}

/// A change a bulk undo took back (R-3.10.42).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoneChange {
    /// The change.
    pub change: ChangeId,
    /// Who made it.
    pub actor: Actor,
    /// When, RFC 3339 in UTC.
    pub at: String,
    /// What it did.
    pub op: ChangeOp,
    /// The file (a rename: its new path).
    pub path: VaultPath,
    /// For a rename, the path before (where the undo puts it back).
    pub from: Option<VaultPath>,
    /// The undo's own change, which undo takes back in turn; `None` in a dry run.
    pub undo: Option<ChangeId>,
    /// Whether the file had moved on and the change was taken back on top of the newer text
    /// with the clean 3-way merge (R-3.10.7).
    pub merged: bool,
}

/// Why a bulk undo left a change as it is (R-3.10.42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// The file changed since in the same place: taking the change back would need a conflict
    /// callout, or the file was removed since. Nothing was written (§Q-a 4 (a)).
    MovedOn,
    /// It is undone already (an undo of it stands), or the file no longer holds what it did.
    AlreadyUndone,
    /// History no longer has the text it needs (compacted or removed).
    Unavailable,
    /// Reading or writing the file failed; `message` says how.
    Failed,
}

/// A change a bulk undo left as it is (R-3.10.42).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedChange {
    /// The change.
    pub change: ChangeId,
    /// Who made it.
    pub actor: Actor,
    /// When, RFC 3339 in UTC.
    pub at: String,
    /// What it did.
    pub op: ChangeOp,
    /// The file (a rename: its new path).
    pub path: VaultPath,
    /// Why it was left.
    pub reason: SkipReason,
    /// For `failed`, what went wrong, in English, for logs.
    pub message: Option<String>,
}

/// An agent's activity in a vault by local day (R-3.10.37).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentActivity {
    /// The vault id.
    pub vault: String,
    /// Its name, as its newest change spells it.
    pub name: String,
    /// The 7 local days ending today, oldest first.
    pub days: Vec<DayActivity>,
    /// Since the start of this week (the vault's `week_start`).
    pub week: ActivityCounts,
}

/// One local day of [`AgentActivity`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayActivity {
    /// The day, `YYYY-MM-DD`.
    pub day: String,
    /// What it did that day.
    #[serde(flatten)]
    pub counts: ActivityCounts,
}

/// What an agent did in a span of time (R-3.10.37).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityCounts {
    /// Tasks it completed.
    pub completed: usize,
    /// Tasks it created.
    pub created: usize,
    /// Notes it changed, each once per day.
    pub edited: usize,
    /// Blockers it added that ask a person now.
    pub asked: usize,
}

/// Which reads to list for the Agents timeline (R-3.10.36).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadsFilter {
    /// RFC 3339; only reads at or after it.
    #[serde(default)]
    pub since: Option<String>,
    /// Only this actor's reads (`agent:claude`, the name in any letter case).
    #[serde(default)]
    pub actor: Option<String>,
}

/// One actor's reads for one task on one UTC day (R-3.10.36).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentReads {
    /// The vault id, so groups from several vaults stay apart.
    pub vault: String,
    /// Who read: `agent:<name>`.
    pub actor: String,
    /// The task held while reading, if any.
    pub task: Option<String>,
    /// That task's title in the vault now, if a task has that id.
    pub task_title: Option<String>,
    /// The UTC day, `YYYY-MM-DD`.
    pub day: String,
    /// The reads, oldest first.
    pub reads: Vec<ReadItem>,
}

/// One read in [`AgentReads`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadItem {
    /// When, RFC 3339 in UTC.
    pub time: String,
    /// What was read.
    pub kind: crate::vault::reads::ReadKind,
    /// The note, for `note` and `backlinks`.
    pub path: Option<String>,
    /// The task's `@id`, for `task` and `context`.
    pub id: Option<String>,
}

/// One agent known in a vault, for the Agents page (R-3.3.88, R-3.10.33).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSummary {
    /// The vault id.
    pub vault: String,
    /// Its name, as in `agent:<name>`.
    pub name: String,
    /// Its display name, `[agents.<name>] label`, when set.
    pub label: Option<String>,
    /// Its colour: `[agents.<name>] color`, else the one generated from its name.
    pub color: crate::vault::AgentColor,
    /// Whether `config.toml` sets the colour.
    pub color_set: bool,
    /// Its claim mode (R-3.3.79).
    pub claim: crate::vault::ClaimMode,
    /// Whether `config.toml` has an `[agents.<name>]` table for it.
    pub configured: bool,
    /// When it last used the vault on this device (R-3.3.83), if it has.
    pub presence: Option<AgentPresence>,
    /// When it last changed the vault, RFC 3339, if history has a change by it.
    pub last_change: Option<String>,
    /// Open tasks it holds, the hold not stale.
    pub working: Vec<TaskRow>,
    /// Open tasks it holds whose hold is stale.
    pub stale: Vec<TaskRow>,
    /// The decisions its open tasks wait on, each with those tasks.
    pub waiting: Vec<WaitingDecision>,
    /// Open tasks given to it that it doesn't hold and that wait on no decision.
    pub assigned: Vec<TaskRow>,
    /// How many there are of each, the lists holding at most 50.
    pub counts: AgentCounts,
}

/// An agent's presence on this device (R-3.3.83).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPresence {
    /// When it was last seen, RFC 3339.
    pub last_seen: String,
    /// The MCP client's name, when it gave one.
    pub client: Option<String>,
    /// Whether its server offers only the read tools.
    pub read_only: bool,
    /// How it reached the vault's folder (R-3.3.83): `local`, `fuse`, `9p` or `unknown`;
    /// `None` when its presence doesn't say.
    pub mount: Option<String>,
}

/// A decision a person is to answer (R-3.6.71) and the agent's tasks waiting on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingDecision {
    /// The open blocker assigned to nobody, or to no agent.
    pub decision: TaskRow,
    /// The agent's open tasks it blocks, in path order.
    pub waiting: Vec<TaskRow>,
}

/// How many tasks each section of an agent's card has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCounts {
    /// Held, not stale.
    pub working: usize,
    /// Held, stale.
    pub stale: usize,
    /// Distinct decisions waiting on a person.
    pub waiting: usize,
    /// Given, not held, waiting on no decision.
    pub assigned: usize,
}

/// What a text for whoever works on a task would be written as (R-3.1.72), as "Add a note for
/// the agent" asks before listing it (R-3.6.85): the verdict of `format::context_text`, so the
/// app parses no markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContextTextCheck {
    /// Written as this bullet text: trimmed, a leading list marker taken off.
    Text {
        /// The bullet's text.
        text: String,
    },
    /// Writes nothing: blank, or only list markers (`-`).
    Empty,
    /// Starts with a link to a note, a heading, a task or a file: it would be attached as that
    /// link, not kept as text.
    Link,
    /// The bullet would read back as a task, a quote, a heading or other markdown, not as this
    /// text.
    Markdown,
    /// Has a line break: a bullet is one line.
    LineBreak,
}

/// Whether an entry of the people list is a person or an agent (R-3.10.45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonKind {
    /// A person: a collaborator, a member, or a person handle in use.
    Person,
    /// An agent, assigned as `agent:<name>`.
    Agent,
}

/// Where an entry of the people list comes from (R-3.10.45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonSource {
    /// A member of the vault on its sync server, from the device's member cache.
    Member,
    /// A collaborator in the local-only vault's `.allmend/members.json`.
    Collaborator,
    /// An agent with an `[agents.<name>]` table in `config.toml`.
    AgentConfig,
    /// Assigned to a task (or, for an agent, holding one).
    InUse,
    /// An agent history has a change by.
    History,
    /// An agent with presence on this device.
    Presence,
}

/// One entry of the people list: whom a task in the vault can be assigned to (R-3.10.45).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// The vault id.
    pub vault: String,
    /// The handle as written in `@assign(…)`: `sam`, `agent:claude`.
    pub handle: String,
    /// The display name: a collaborator's or member's `name`, an agent's `label`.
    pub name: Option<String>,
    /// A person or an agent.
    pub kind: PersonKind,
    /// Where it comes from, in [`PersonSource`] order.
    pub sources: Vec<PersonSource>,
    /// A member's role, from the cache.
    pub role: Option<String>,
    /// A person handle in use in a vault on a sync server that no member has, only against a
    /// member cache this device has and can read (R-3.10.45).
    pub former: bool,
    /// An agent's colour, as on its card (R-3.3.88).
    pub color: Option<crate::vault::AgentColor>,
    /// How many open tasks are assigned to it.
    pub open_tasks: usize,
}

/// A local vault's collaborators file as Settings → People shows it (R-3.10.45, R-3.6.123).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeopleFile {
    /// The vault id.
    pub vault: String,
    /// Whether the vault is on a sync server (it has a remote): its people are its members and
    /// the file's collaborators are leftovers.
    pub synced: bool,
    /// The collaborators in `.allmend/members.json`, in handle order.
    pub collaborators: Vec<Collaborator>,
    /// Why the file can't be read, when it can't: it is never saved over until "Start a new
    /// list" moves it aside.
    pub damaged: Option<String>,
    /// The entries of the file that were skipped, each with why.
    pub skipped: Vec<String>,
    /// When the member cache was last replaced from the server (RFC 3339), in a synced vault.
    pub members_as_of: Option<String>,
}

/// One collaborator in `.allmend/members.json` (R-3.1.82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collaborator {
    /// Its handle.
    pub handle: String,
    /// Its display name, when valid.
    pub name: Option<String>,
    /// How many open tasks are assigned to it.
    pub open_tasks: usize,
}

/// What `graph` draws (R-3.10.47, R-3.2.37): a note's neighbourhood, or an overview of the notes
/// a filter covers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphRequest {
    /// The centre note: its neighbourhood. Without one, an overview of `filter`.
    #[serde(default)]
    pub centre: Option<VaultPath>,
    /// How many links from the centre (1 to 3; default 1).
    #[serde(default)]
    pub depth: Option<u8>,
    /// The most nodes in the answer (default and at most [`crate::index::GRAPH_MAX_NODES`] for
    /// a neighbourhood; up to 10,000 for an overview, default 2,000).
    #[serde(default)]
    pub max_nodes: Option<usize>,
    /// Whether the centre's tasks are nodes too.
    #[serde(default)]
    pub tasks: bool,
    /// Which notes an overview covers.
    #[serde(default)]
    pub filter: crate::index::GraphFilter,
}

/// Which note-health list `note_health` gives (R-3.2.36).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthKind {
    /// Notes with no link in or out.
    Orphans,
    /// Links naming no note, task or file.
    Broken,
    /// Notes with the most links in.
    Hubs,
    /// Notes history has no change of for `months`.
    Untouched,
}

/// A page of a note-health list (R-3.10.47).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthRequest {
    /// Which list.
    pub kind: HealthKind,
    /// The most entries (default 50, at most 500).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Where the page starts: the previous page's `next`.
    #[serde(default)]
    pub cursor: Option<String>,
    /// For `untouched`: how many months without a change (default 6, at least 1).
    #[serde(default)]
    pub months: Option<u32>,
}

/// One entry of a note-health list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthItem {
    /// The note (for a broken link, the note it is written in).
    pub path: VaultPath,
    /// The note's title.
    pub title: String,
    /// For a hub, its links in.
    pub backlinks: Option<u32>,
    /// For a broken link, the link.
    pub link: Option<crate::index::BrokenLink>,
    /// For an untouched note, its last change in history; `None` when history has none.
    pub last_change: Option<jiff::Timestamp>,
}

/// A page of a note-health list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthPage {
    /// Which list.
    pub kind: HealthKind,
    /// The entries.
    pub items: Vec<HealthItem>,
    /// The cursor of the next page; `None` on the last.
    pub next: Option<String>,
}

/// Which stats `stats` gives (R-3.2.38, R-3.2.39).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatsKind {
    /// The link graph's counts.
    Notes,
    /// Tasks by status, overdue, and done per day.
    Tasks,
    /// Per actor: changes and what they did to tasks, from history.
    Actors,
    /// Each agent's track record (R-3.2.42 to R-3.2.45): what it took and finished, how long it
    /// took, and what people had to do afterwards.
    Agents,
}

/// How `stats { kind: agents }` makes its rows (R-3.2.47).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreBy {
    /// One row per agent.
    #[default]
    Agent,
    /// One row per agent and stated model.
    Model,
    /// One row per agent, stated model, client and client version.
    Client,
}

/// What `stats` answers (R-3.10.47).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsRequest {
    /// Which stats.
    pub kind: StatsKind,
    /// The window, in days ending today (default 28, 1 to 3,660).
    #[serde(default)]
    pub days: Option<u32>,
    /// For `tasks`: only this project's tasks (by key, as `project:` matches, R-3.2.21).
    #[serde(default)]
    pub project: Option<String>,
    /// For `actors`: only this actor (`agent:claude`, `user:sam`, `app`); for `agents`, only
    /// this agent (`agent:claude` or `claude`).
    #[serde(default)]
    pub actor: Option<String>,
    /// For `agents`: only tasks with this tag (nested tags included; a leading `#` ignored).
    #[serde(default)]
    pub tag: Option<String>,
    /// For `agents`: compare on the same work (R-3.2.45; default on, §Q5 (a)).
    #[serde(default)]
    pub same_work: Option<bool>,
    /// For `agents`: the rows, per agent (default), per agent and model, or per agent, model and
    /// client version (R-3.2.47).
    #[serde(default)]
    pub by: Option<ScoreBy>,
    /// For `agents`: only the work stated with this model, exactly as stated (R-3.2.47).
    #[serde(default)]
    pub model: Option<String>,
}

impl From<&crate::format::StatsSpec> for StatsRequest {
    /// A `stats` block's request (R-3.1.85), answered as any other.
    fn from(spec: &crate::format::StatsSpec) -> Self {
        use crate::format::StatsBlockKind;
        Self {
            kind: match spec.kind {
                StatsBlockKind::Notes => StatsKind::Notes,
                StatsBlockKind::Tasks => StatsKind::Tasks,
                StatsBlockKind::Actors => StatsKind::Actors,
            },
            days: spec.days,
            project: spec.project.clone(),
            actor: spec.actor.clone(),
            tag: None,
            same_work: None,
            by: None,
            model: None,
        }
    }
}

/// A count on one day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayCount {
    /// The day.
    pub day: Date,
    /// The count.
    pub count: u32,
}

/// One actor's counts over the window (R-3.2.39).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorStats {
    /// The actor, as history writes it.
    pub actor: String,
    /// Its totals over the window.
    pub totals: crate::history::DayCounts,
    /// Its counts per day, only days with a change, in order.
    pub days: Vec<ActorDay>,
}

/// One actor's counts on one day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorDay {
    /// The day (UTC).
    pub day: Date,
    /// What the actor did.
    pub counts: crate::history::DayCounts,
}

/// What one agent took, and how each taking ended (R-3.2.42).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkCounts {
    /// Distinct tasks it claimed, or completed without claiming.
    pub taken: u32,
    /// Of those, completed without a claim (shown apart).
    pub unclaimed: u32,
    /// It completed them.
    pub finished: u32,
    /// Released, cancelled, removed, or closed by someone else.
    pub handed_back: u32,
    /// Of `handed_back`, released by someone else.
    pub released_by_others: u32,
    /// Of `handed_back`, completed or cancelled by someone else.
    pub closed_by_others: u32,
    /// Counted as closed with a closed task above it (R-3.2.41); left out of the rate.
    pub closed_with_parent: u32,
    /// None of these yet.
    pub still_open: u32,
    /// Held and unchanged for the stale time at some point (R-3.3.79).
    pub went_stale: u32,
    /// Changed by another app (`external`) while it held them.
    pub external: u32,
}

/// One project's or tag's share of an agent's work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkGroup {
    /// `project:<key>` or `#<tag>`.
    pub group: String,
    /// The counts of the tasks in it.
    pub counts: WorkCounts,
}

/// One agent's track record over a window (R-3.2.42 to R-3.2.45).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentScorecard {
    /// The agent, as its newest change spells it (`agent:claude`).
    pub agent: String,
    /// By model or client: the row's stated model (`None`: not stated); by agent `None`
    /// (R-3.2.47).
    pub model: Option<String>,
    /// By client: the row's MCP client; else `None`.
    pub client: Option<String>,
    /// By client: the client's version; else `None`.
    pub client_version: Option<String>,
    /// The models stated in the row's work (its changes and takings), in order.
    pub models: Vec<String>,
    /// Whether some of the row's work stated no model.
    pub model_unstated: bool,
    /// Its claim mode (R-3.3.79), a condition that changes what it can take.
    pub claim: crate::vault::ClaimMode,
    /// What it took and how that ended.
    pub work: WorkCounts,
    /// Finished ÷ (finished + handed back).
    pub finish_rate: crate::history::scorecard::Rate,
    /// Claim to done of the claimed tasks it finished.
    pub claim_to_done: Option<crate::history::scorecard::Spread>,
    /// The same less the time waiting on people.
    pub working_time: Option<crate::history::scorecard::Spread>,
    /// The time its finished tasks waited on people, summed, in minutes.
    pub waiting_minutes: i64,
    /// Questions for a person it asked on the tasks it took.
    pub questions: u32,
    /// Of those, answered (the question completed or cancelled).
    pub answered: u32,
    /// The people's answer time (context, not the agent's score).
    pub answer_time: Option<crate::history::scorecard::Spread>,
    /// Of its finished tasks another open task was blocked by, those with an Outcome.
    pub outcomes: crate::history::scorecard::Rate,
    /// Of its finished tasks settled (14 days on), those another actor reopened.
    pub reopened: crate::history::scorecard::Rate,
    /// Finished tasks still within the 14 days.
    pub reopened_pending: u32,
    /// Its finished tasks another actor reopened so far within 14 days, settled or not: a count
    /// that only grows.
    pub reopened_count: u32,
    /// Its changes in the window (UTC days).
    pub changes: u32,
    /// Of its changes on settled days, those another actor undid within 14 days.
    pub undone: crate::history::scorecard::Rate,
    /// Changes on days not yet settled.
    pub undone_pending: u32,
    /// Its changes another actor undid so far within 14 days, settled days or not.
    pub undone_count: u32,
    /// Of the lines it added on settled days, those another actor removed or changed within 7.
    pub reworked: crate::history::scorecard::Rate,
    /// Lines added on days not yet settled.
    pub reworked_pending: u32,
    /// Its lines another actor removed or changed so far within 7 days, settled days or not.
    pub reworked_count: u32,
    /// Of its changes to notes, those that left a note lint code its before-version didn't have.
    pub lint: crate::history::scorecard::Rate,
    /// Those codes, with how many changes introduced each.
    pub lint_codes: std::collections::BTreeMap<String, u32>,
    /// Tasks finished per week (UTC; each week's first day), the window's weeks oldest first.
    pub finished_per_week: Vec<DayCount>,
    /// Its work per project and tag, in group order.
    pub groups: Vec<WorkGroup>,
    /// With "compare on the same work": the share of its taken tasks the comparison covers.
    pub coverage: Option<crate::history::scorecard::Rate>,
}

/// What `stats` gives, by kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Stats {
    /// The link graph's counts (R-3.2.36); broken links leave out links to attachments.
    Notes {
        /// The counts.
        #[serde(flatten)]
        counts: crate::index::GraphCounts,
    },
    /// Tasks (R-3.2.38).
    Tasks {
        /// The window's first day (the viewer's).
        from: Date,
        /// Its last day: today.
        to: Date,
        /// The project, when asked for one.
        project: Option<String>,
        /// By status now, and overdue today.
        totals: crate::index::TaskTotals,
        /// Done per day over the window, every day.
        done_per_day: Vec<DayCount>,
    },
    /// Per actor (R-3.2.39).
    Actors {
        /// The window's first day (UTC).
        from: Date,
        /// Its last day (UTC): today.
        to: Date,
        /// Each actor with a change in the window, in actor order.
        actors: Vec<ActorStats>,
    },
    /// Each agent's track record (R-3.2.42 to R-3.2.45).
    Agents {
        /// The window's first day (UTC).
        from: Date,
        /// Its last day (UTC): today.
        to: Date,
        /// The project, when asked for one.
        project: Option<String>,
        /// The tag, when asked for one.
        tag: Option<String>,
        /// With "compare on the same work" and more than one agent: the projects and tags the
        /// comparison covers (empty: none in common); `None` without it.
        same_work: Option<Vec<String>>,
        /// Each agent with a change or a taken task in the window, in name order.
        agents: Vec<AgentScorecard>,
    },
}

/// Where a conflict a sync tool or git left comes from (R-3.6.142).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SyncConflictSource {
    /// A sync tool's conflict copy of the note (R-3.1.86).
    Copy {
        /// The copy.
        copy: VaultPath,
        /// The tool whose naming it has.
        tool: crate::sync_tools::SyncTool,
    },
    /// git's conflict markers in the note (R-3.1.87), with the labels git wrote.
    Markers {
        /// After `<<<<<<<` (`HEAD`).
        ours: String,
        /// After `>>>>>>>`.
        theirs: String,
    },
}

/// A conflict a sync tool or git left, for the conflict card (R-3.6.142).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConflict {
    /// The vault id.
    pub vault: String,
    /// The note.
    pub path: VaultPath,
    /// Its title.
    pub note_title: String,
    /// A copy or git's markers.
    pub source: SyncConflictSource,
    /// The note's version (with markers: git's first side).
    pub this_text: String,
    /// The note file's hash, to pass back.
    pub this_hash: ContentHash,
    /// The copy's version (with markers: git's other side).
    pub other_text: String,
    /// The copy's hash (with markers: the note's), to pass back.
    pub other_hash: ContentHash,
    /// What Merge writes (R-3.4.31; with markers and a base, R-3.4.1 to R-3.4.14).
    pub merged: String,
    /// How many conflict callouts Merge writes.
    pub merge_conflicts: usize,
}

/// What to keep of a conflict a sync tool or git left (R-3.6.142).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictChoice {
    /// Both, merged: what both have once, clashes in a conflict callout.
    Merge,
    /// The note's version.
    KeepThis,
    /// The copy's version (with markers: git's other side).
    KeepOther,
}

/// Resolving a conflict a sync tool or git left (R-3.6.142).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolveSyncConflict {
    /// The note.
    pub path: VaultPath,
    /// The conflict copy; none for git's markers.
    #[serde(default)]
    pub copy: Option<VaultPath>,
    /// What to keep.
    pub choice: SyncConflictChoice,
    /// The note's hash as shown.
    pub this_hash: ContentHash,
    /// The copy's hash as shown (with markers: the note's).
    pub other_hash: ContentHash,
}

/// What an open conflict is (R-3.6.24): a conflict callout (R-3.4.13) by what it is about, or a
/// conflict copy of a file that is not a note (R-3.4.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// Both sides changed the same lines (R-3.4.10).
    Text,
    /// Both sides changed a task's title (R-3.4.8).
    Title,
    /// Both sides changed the same frontmatter entry (R-3.4.11).
    Frontmatter,
    /// A file that is not a note, with its conflict copy beside it (R-3.4.15).
    Copy,
}

impl From<crate::merge::ConflictKind> for ConflictKind {
    fn from(k: crate::merge::ConflictKind) -> Self {
        match k {
            crate::merge::ConflictKind::Text => Self::Text,
            crate::merge::ConflictKind::Title => Self::Title,
            crate::merge::ConflictKind::Frontmatter => Self::Frontmatter,
        }
    }
}

/// One side of an open conflict (R-3.6.24): its text, who wrote it and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictSide {
    /// The side's text (empty for a file that is not a note).
    pub text: String,
    /// Who: an actor (`device:…`, `user:…`, `app`), or the name a callout's header gives
    /// (`conflict copy (Dropbox)`).
    pub actor: String,
    /// When that side was written.
    pub at: jiff::Timestamp,
}

/// An open conflict, for the conflict cards (R-3.6.22, R-3.6.24).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// What `resolve_conflict` names it by: the same while the callout's lines are the same,
    /// wherever they move in the note.
    pub id: String,
    /// The vault id.
    pub vault: String,
    /// The note (for a copy: the file it is a copy of).
    pub path: VaultPath,
    /// The note's title (for a copy: the file's name).
    pub note_title: String,
    /// What it is.
    pub kind: ConflictKind,
    /// The callout's bytes in the note (a copy: empty).
    pub span: Span,
    /// The callout's 1-based `[!conflict]` line (a copy: 0).
    pub line: u32,
    /// The version in place (R-3.4.13: the local side).
    pub mine: ConflictSide,
    /// The quoted version (a copy: the copy's).
    pub theirs: ConflictSide,
    /// Whether "Keep theirs" can be done: the local text the callout stands against is known
    /// and still in place (§Q10 (a): else "Edit the note to choose").
    pub keep_theirs: bool,
    /// For a copy: the copy.
    pub copy: Option<VaultPath>,
}

pub use crate::merge::callout::Keep as ConflictKeep;

/// The notice about the sync tools a vault's folder is in (R-3.6.141).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncNotice {
    /// The vault id.
    pub vault: String,
    /// The tools found, git left out (`.allmend/.gitignore` covers it).
    pub tools: Vec<crate::sync_tools::SyncTool>,
    /// The tools that can't be told to leave `.allmend/local` alone.
    pub cannot_exclude: Vec<crate::sync_tools::SyncTool>,
    /// Whether Dropbox is told to leave `.allmend/local` alone (its ignore attribute is set).
    pub dropbox_excluded: bool,
    /// Whether this open made `.allmend/local` and set Dropbox's ignore attribute on it
    /// (R-3.3.118): the notice says so.
    pub dropbox_excluded_now: bool,
    /// The line for the Syncthing folder's `.stignore`, when it is not there yet.
    pub stignore_line: Option<String>,
    /// Another computer's state this open found in `.allmend/local` (R-3.3.116).
    pub foreign: Option<crate::vault::Foreign>,
    /// The one-time fix, to run in the vault's folder, when the git repository the vault is in
    /// already tracks files under `.allmend/local/` (R-3.3.122, R-3.6.153); Allmend never runs it.
    pub git_untrack: Option<String>,
}

/// What setting up git's merge for a vault writes (R-3.3.120), shown before it is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSetup {
    /// The vault id.
    pub vault: String,
    /// The repository's top folder.
    pub repository: String,
    /// Whether the vault's `.gitattributes` needs the line (it lacks it).
    pub attributes_needed: bool,
    /// The line it gets.
    pub attributes_line: String,
    /// The repository's config file.
    pub config: String,
    /// Whether the config needs the driver: it has no `[merge "allmend"]`, or one whose
    /// driver is not this program's (R-3.3.120).
    pub config_needed: bool,
    /// The driver the config's `[merge "allmend"]` names now when it is not this program's
    /// (an allmend that moved): its `driver` line is rewritten; empty when it names none.
    /// `None` when there is no such section or it names this program.
    pub config_driver: Option<String>,
    /// The section it gets.
    pub config_section: String,
    /// Whether this call wrote it.
    pub written: bool,
}
