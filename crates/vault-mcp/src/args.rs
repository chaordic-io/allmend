// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tool inputs. Each struct is one tool's arguments; its JSON schema (from schemars) is what
//! `tools/list` advertises, so the doc comments here are the documentation agents see.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Deserialize;

/// `list_vaults`: no arguments.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// `set_model` (R-3.3.112).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetModel {
    /// The model you are, as your provider writes it, e.g. `claude-opus-4-5`. Recorded with
    /// every change you make in this session.
    pub model: String,
}

/// `query_tasks`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueryTasks {
    /// A query in the vault's filter language, e.g. `is:open due:<=today #work`. Empty means
    /// every open task.
    #[serde(default)]
    pub query: String,
    /// Sort keys, e.g. `due, p` (same as a `sort:` line).
    pub sort: Option<String>,
    /// `project`, `due` or `none` (same as a `group:` line).
    pub group: Option<String>,
    /// The most tasks to return (default 100).
    pub limit: Option<usize>,
}

/// `get_task`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskById {
    /// The task's id, e.g. `t-8f2k`.
    pub id: String,
}

/// `get_task_context` (R-3.3.89).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetTaskContext {
    /// The task's id, e.g. `t-8f2k`.
    pub id: String,
    /// Found items to leave out (what the person removed): notes by path (`Venue.md`),
    /// sections as `path#heading` (`Budget.md#Events`), tasks by id (`t-8f2k`), a task without
    /// an id as `path:line` (`Inbox.md:12`). A path leaves out the note, not the tasks in it.
    /// The task and its `Context:` list are always given.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// The tiers to give (`attached`, `answers`, `linked`, `project`, `neighbours`, `related`,
    /// `recent`, `rules`); default all. The task itself is always given.
    pub include: Option<Vec<String>>,
}

/// `claim_task` (R-3.3.79).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClaimTask {
    /// The task's id, e.g. `t-8f2k`.
    pub id: String,
    /// Claim it although it is done or cancelled (it is reopened), blocked by an open task, not
    /// ready yet (before its start, else its due), or has another status. Never takes a task
    /// someone else holds, and never one your claim mode does not allow.
    #[serde(default)]
    pub force: bool,
}

/// `create_task`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTask {
    /// The task text after the checkbox; `@key(value)` tokens in it are read as fields, e.g.
    /// `Draft copy for [[Landing page]] #writing @due(2026-11-28) @p(high)`. A time without a
    /// zone (`@due(2026-11-28T15:00)`) is local in the vault's timezone and stored in UTC
    /// (`Z`); one with `Z` or an offset is that instant.
    pub text: String,
    /// The note to add it to (a vault path). Default: the inbox.
    pub note: Option<String>,
    /// A heading in `note` to add it under (created if missing).
    pub heading: Option<String>,
    /// A project key: the task goes under the project's tasks heading.
    pub project: Option<String>,
    /// A parent task id: the task becomes its last subtask.
    pub under: Option<String>,
    /// More fields: token key to value (a string), `true` for a flag. `p` is `high`, `medium`
    /// or `low`; `status` is one of the vault's statuses (`In progress`, `Blocked`, `Waiting` by
    /// default). Any other value of either is `invalid_input`.
    #[serde(default)]
    pub fields: BTreeMap<String, serde_json::Value>,
}

/// `capture`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    /// Natural language, e.g. `Call Bob tomorrow 3pm #work p1 every friday`.
    pub text: String,
    /// The language of the text, a BCP 47 tag (`en-US`, `en-GB`). Default `en-US`.
    pub locale: Option<String>,
}

/// `update_task`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateTask {
    /// The task's id.
    pub id: String,
    /// A new title (tokens stay as they are).
    pub title: Option<String>,
    /// Fields to change: token key to a string value (set), `true` (a flag) or `null` (remove).
    /// `start`, `due` and `remind` times without a zone are local in the vault's timezone and
    /// stored in UTC (`Z`); with `Z` or an offset they are that instant. `p` is `high`, `medium`
    /// or `low`; `status` is one of the vault's statuses (`In progress`, `Blocked`, `Waiting` by
    /// default), and setting it reopens a done or cancelled task. Any other value of either is
    /// `invalid_input`. `blocked-by` is `invalid_input` here: blockers change only through
    /// `add_blocked_by` and `remove_blocked_by`.
    #[serde(default)]
    pub fields: BTreeMap<String, serde_json::Value>,
    /// Task ids this task waits on, each added as `@blocked-by(<id>)` unless already there. The
    /// task counts as blocked while any of them is open (`is:blocked`); it is never written as
    /// a status. An id no task has is `not_found`.
    #[serde(default)]
    pub add_blocked_by: Vec<String>,
    /// Blocker ids to remove (`@blocked-by(<id>)`), whether or not a task still has them.
    #[serde(default)]
    pub remove_blocked_by: Vec<String>,
    /// The task's whole `Context:` list, replacing the one it has: links (`[[Note]]`,
    /// `[[Note#Heading]]`, `[[@t-…]]`, `[text](file.pdf)`), task ids or note names, each
    /// optionally followed by ` — ` and why; `[]` removes the list. A bullet without a link is
    /// kept only when given back exactly as `get_task` gave it; any other plain text is a note
    /// name and `[[text]]` a link (give text in `context_add_text`). Add a note you found
    /// essential to the list `get_task` gave, rather than dropping the others.
    pub context: Option<Vec<String>>,
    /// Text to add to the task's `Context:` list for whoever works on it next (a summary of
    /// what you found, a note), one bullet without a link per entry, written word for word
    /// after the list's bullets (after `context`'s when both are given) unless a bullet has
    /// that text already; `get_task_context` gives it as text. One line each, starting with
    /// words, not a link (attach a note through `context`); a leading `- ` is dropped, as the
    /// bullet is one already. Anything else is `invalid_input`.
    #[serde(default)]
    pub context_add_text: Vec<String>,
    /// The rev of the task's note from `get_task` or `read_note`; if the note changed since, the
    /// call fails with the current rev and content.
    pub expected_rev: Option<String>,
}

/// `complete_task`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompleteTask {
    /// The task's id.
    pub id: String,
    /// The completion date, `YYYY-MM-DD`, written as given. Default: the moment of the call,
    /// written in UTC (`@done(2026-11-27T16:52Z)`).
    pub date: Option<String>,
    /// The Outcome, one line, written under the task as `Outcome: <text>` in the same change
    /// (replacing one it has); `[[Note]]` links a note. Give it when the task answers a question
    /// a blocked task waits on.
    pub outcome: Option<String>,
    /// The option decided: its number among the task's direct subtasks (from 1), or its label
    /// or title. It is ticked in the same change and the other direct subtasks are cancelled;
    /// in a procedure's run the chosen branch's steps are added after the task.
    pub option: Option<String>,
    /// Complete it although it is not ready yet (before its start, else its due) or not
    /// claimed by you, which an agent is otherwise refused (`claim_refused`, reason
    /// `not_ready` or `not_claimed`). For the person running you: don't pass it on your own.
    #[serde(default)]
    pub force: bool,
}

/// `add_comment` (R-3.3.123).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddComment {
    /// The task's id.
    pub id: String,
    /// The comment: what you did, found or decided, as you go. Several lines and paragraphs are
    /// kept; `[[Note]]` links a note (the note's backlinks then name the task).
    pub text: String,
}

/// `edit_comment` (R-3.3.123).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditComment {
    /// The task's id.
    pub id: String,
    /// The comment's index in `get_task`'s `comments`, from 0.
    pub index: usize,
    /// The new text.
    pub text: String,
    /// The comment's text as you read it: the edit is refused (`conflict`) when it says
    /// something else now.
    pub expected: Option<String>,
}

/// `delete_comment` (R-3.3.123).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteComment {
    /// The task's id.
    pub id: String,
    /// The comment's index in `get_task`'s `comments`, from 0.
    pub index: usize,
    /// The comment's text as you read it: the deletion is refused (`conflict`) when it says
    /// something else now.
    pub expected: Option<String>,
}

/// `list_procedures` (R-3.3.103).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListProcedures {
    /// A project (key, title or folder name): its own procedures first, then the vault-wide
    /// ones. Default: every procedure of the vault.
    pub project: Option<String>,
}

/// `start_procedure` (R-3.3.103).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartProcedure {
    /// The procedure note (a vault path, from `list_procedures`).
    pub procedure: String,
    /// The inputs' values by name, e.g. `{"client": "Acme"}`; an input not given stays
    /// `{{name}}` in the run.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    /// The note to add the run to (a vault path). Default: the procedure's project's note when
    /// it is in a project's folder, else the inbox.
    pub note: Option<String>,
    /// A heading in `note` to add it under (created if missing).
    pub heading: Option<String>,
    /// A project key (or title or folder name): the run goes under the project's tasks heading.
    pub project: Option<String>,
    /// The run's title. Default: the procedure's title, `: ` and the first input given.
    pub title: Option<String>,
}

/// `move_task`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveTask {
    /// The task's id.
    pub id: String,
    /// The note to move it to (a vault path).
    pub note: Option<String>,
    /// A heading in `note` to move it under.
    pub heading: Option<String>,
    /// A parent task id to move it under (instead of `note`).
    pub under: Option<String>,
}

/// `search`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Search {
    /// Words and `"phrases"` to look for, ranked (R-3.2.29); query terms (`#tag`, `due:`,
    /// `is:`, `project:`) filter.
    pub query: String,
    /// `notes`, `tasks`, `files` (PDF pages) or `all` (default).
    pub kind: Option<String>,
    /// The most hits to return (default 20).
    pub limit: Option<usize>,
}

/// `read_note`, `get_backlinks`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteRef {
    /// A vault path, e.g. `projects/Website relaunch.md`.
    pub path: Option<String>,
    /// A note id (`n-…`) or, for `get_backlinks`, a task id (`t-…`).
    pub id: Option<String>,
}

/// `write_note`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteNote {
    /// A vault path.
    pub path: String,
    /// The whole new content.
    pub content: String,
    /// The rev from `read_note`. Required when the note exists; omit it to create a note.
    pub expected_rev: Option<String>,
}

/// One targeted edit.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindReplace {
    /// Text that occurs exactly once in the note.
    pub find: String,
    /// What to put in its place.
    pub replace: String,
}

/// `edit_note`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditNote {
    /// A vault path.
    pub path: String,
    /// The edits, applied to the same version of the note; they may not overlap.
    pub edits: Vec<FindReplace>,
    /// The rev from `read_note`; without it the edits apply to the current content.
    pub expected_rev: Option<String>,
}

/// `append_to_note`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppendToNote {
    /// A vault path (the note is created if missing).
    pub path: String,
    /// The text to append.
    pub content: String,
    /// A heading to append under (created if missing).
    pub heading: Option<String>,
}

/// `add_attachment`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddAttachment {
    /// The note to link the file from, a vault path (created if missing). The link
    /// `![[<path>]]`, with the `path` the file got in the vault's attachments folder
    /// (`attachments` by default), is appended to it as a line of its own. Give `note` or
    /// `task`, not both.
    pub note: Option<String>,
    /// The task to attach the file to, by id: its link goes into the task's `Context:` list
    /// (made when missing, kept once), as the app's "Attach file" writes it, and `get_task`
    /// lists it under `attachments`. Give `note` or `task`, not both.
    pub task: Option<String>,
    /// The file's name, e.g. `receipt.pdf`; made portable, with ` 2`, ` 3`, … added when taken.
    pub file_name: String,
    /// The file's bytes, base64 (RFC 4648, standard alphabet, padded); at most 5 MiB decoded.
    pub content_base64: String,
    /// A heading in the note to append the link under (created if missing); with `note` only.
    pub heading: Option<String>,
}

/// `list_attachments`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListAttachments {
    /// Only the files this note links to (a vault path). Default: every file that is not a note.
    pub note: Option<String>,
}

/// `agenda`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Agenda {
    /// First day, `YYYY-MM-DD`. Default: today.
    pub from: Option<String>,
    /// Last day, `YYYY-MM-DD`. Default: seven days after `from`.
    pub to: Option<String>,
}

/// `recent_changes`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecentChanges {
    /// Only changes at or after this RFC 3339 time, e.g. `2026-11-25T09:00:00Z`.
    pub since: Option<String>,
    /// Only changes by this actor, e.g. `agent:claude` or `external`.
    pub actor: Option<String>,
    /// Only changes to this vault path.
    pub path: Option<String>,
    /// The most changes to return, newest last (default 50).
    pub limit: Option<usize>,
}

/// `note_history` (R-3.10.41): a note's versions.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteHistory {
    /// The note's vault path; a deleted note's path works too.
    pub path: String,
    /// The most versions to return, newest first (default 50).
    pub limit: Option<usize>,
}

/// `read_version` (R-3.10.41): one version's text.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadVersion {
    /// The note's vault path.
    pub path: String,
    /// The version's change id (`c-…`), from `note_history`.
    pub change: String,
}

/// `restore_version` (R-3.10.41, R-3.10.42): writes a version's text back.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreVersion {
    /// The note's vault path.
    pub path: String,
    /// The version's change id (`c-…`), from `note_history`.
    pub change: String,
    /// The note's rev from `read_note`. Required while the note exists; omit it for a deleted
    /// note.
    pub expected_rev: Option<String>,
}

/// `move_path` (R-3.3.124): moves or renames a note, another file or a folder.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MovePath {
    /// What to move: a note's path (`Work/Plan.md`), another file's (`Work/scan.pdf`) or a
    /// folder's (`Work/Old`), exactly as the vault spells it.
    pub from: String,
    /// The full new path: a note keeps `.md` (`Archive/2026/Roadmap.md`), a file keeps a name
    /// without `.md`, a folder is a folder path. Missing folders are made; a path that is
    /// taken is refused (`conflict`), never overwritten.
    pub to: String,
    /// For a note: its rev from `read_note`; the move is refused (`rev_mismatch`) when the note
    /// changed since.
    pub expected_rev: Option<String>,
}

/// `delete_path` (R-3.3.125): deletes a note, another file or a folder through history.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletePath {
    /// What to delete: a note's, another file's or a folder's path, exactly as the vault
    /// spells it.
    pub path: String,
    /// For a folder that holds anything (a file, or another folder): delete it with everything
    /// in it. Without it, such a folder is refused (`invalid_input`) and nothing changes.
    #[serde(default)]
    pub recursive: bool,
    /// For a note: the path of another note to point every link to this one at before it is
    /// deleted (a heading or a link's text stays as written), so no link breaks when notes are
    /// merged. Without it, links to the note are left as written.
    pub redirect_to: Option<String>,
    /// For a note: its rev from `read_note`; the delete is refused (`rev_mismatch`) when the
    /// note changed since.
    pub expected_rev: Option<String>,
}

/// `deleted_notes` (R-3.10.41).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletedNotes {
    /// Only notes deleted at or after this RFC 3339 time (default: within the vault's history
    /// retention, `history_days`).
    pub since: Option<String>,
}

/// `undo` (R-3.10.42): changes by id, or an actor's since a time.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Undo {
    /// These changes (`c-…`), undone newest first. Give this or `since`.
    pub changes: Option<Vec<String>>,
    /// Undo the changes at or after this RFC 3339 time, newest first.
    pub since: Option<String>,
    /// With `since`: only changes at or before this RFC 3339 time (default: now); pass back a
    /// dry run's `until` to undo what it showed.
    pub until: Option<String>,
    /// With `since`: whose changes, e.g. `agent:claude` (default: yours). An agent may name only
    /// itself.
    pub actor: Option<String>,
    /// With `since`: a kind of actor instead (`people`, `agents`, `devices`, `apps`); not for
    /// agents.
    pub actor_kind: Option<String>,
    /// Report what would be undone and what not, writing nothing.
    #[serde(default)]
    pub dry_run: bool,
}

/// `get_graph` (R-3.3.107): a note's neighbourhood (with `centre`), or an overview of the notes
/// `folder` and `tag` cover, clustered by sub-folder above `max_nodes`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetGraph {
    /// The centre note: a vault path or a note id (`n-…`). Without it, an overview.
    pub centre: Option<String>,
    /// Links from the centre, 1 to 3 (default 1).
    pub depth: Option<u8>,
    /// The most nodes: default 2,000; at most 2,000 for a neighbourhood, 10,000 for an overview.
    pub max_nodes: Option<usize>,
    /// The centre's tasks as nodes too.
    #[serde(default)]
    pub tasks: bool,
    /// An overview's folder (letter case ignored).
    pub folder: Option<String>,
    /// An overview's tag (nested tags included), with or without `#`.
    pub tag: Option<String>,
}

/// `vault_stats` (R-3.3.107).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VaultStats {
    /// `notes`, `tasks`, `actors` or `agents` (counts), or a note-health list: `orphans`,
    /// `broken`, `hubs` or `untouched`.
    pub kind: String,
    /// `notes`, `tasks`, `actors`, `agents`: the window in days ending today (default 28, 1 to
    /// 3,660).
    pub days: Option<u32>,
    /// `tasks`, `agents`: one project's, by key.
    pub project: Option<String>,
    /// `actors`: one actor (`agent:claude`, `user:sam`, `app`); `agents`: one agent
    /// (`agent:claude` or `claude`).
    pub actor: Option<String>,
    /// `agents`: only tasks with this tag (nested tags included), with or without `#`.
    pub tag: Option<String>,
    /// `agents`: compare on the same work (default true): only projects and tags where each
    /// agent took 5 or more tasks.
    pub same_work: Option<bool>,
    /// `agents`: one row per `agent` (default), per agent and stated `model`, or per agent,
    /// model and `client` version.
    pub by: Option<String>,
    /// `agents`: only the work stated with this model, exactly as stated.
    pub model: Option<String>,
    /// A health list: entries per page (default 50, at most 500).
    pub limit: Option<usize>,
    /// A health list: the previous page's `next`.
    pub cursor: Option<String>,
    /// `untouched`: months of 30 days without a change (default 6).
    pub months: Option<u32>,
}
