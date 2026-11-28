//! The tools, over one open vault, independent of the MCP transport (R-3.3.40 to R-3.3.47).
//!
//! [`VaultService::call`] runs one tool with JSON arguments as an actor and returns its JSON
//! result. Vault access (the index, operations through compare-and-swap with retries, note
//! writes by rev, history, undo) is `vault_core::session`'s; this layer parses and checks the
//! arguments, maps errors to the tools' codes and shapes the JSON.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vault_core::format::{Edit, FindReplaceError, find_replace_edits, parse_task_line};
use vault_core::history::{Actor, ChangeFilter, ChangeId, ChangeRecord};
use vault_core::ids::{NoteId, TaskId};
use vault_core::index::BacklinkTarget;
use vault_core::model::{DateValue, Frontmatter};
use vault_core::ops::{self, FieldChange, NewTask, NoteSet, OpError, Target, TaskRef};
use vault_core::paths::VaultPath;
use vault_core::query;
use vault_core::session::api::{SearchRequest, SearchScope};
use vault_core::session::{ApiError, Applied, NoteWrite, OpFn, Session, SessionError, WriteMode};
use vault_core::vault::{ContentHash, UndoOutcome, Vault, VaultConfig, VaultError};

use crate::ToolError;
use crate::args;

/// One tool's name, description and whether it only reads.
#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    /// The tool name.
    pub name: &'static str,
    /// What it does, for `tools/list`.
    pub description: &'static str,
    /// Whether it never writes (the only tools a read-only server offers, R-3.3.42).
    pub read_only: bool,
    /// Whether it can replace or delete a note's existing text (`write_note`, `edit_note`): MCP
    /// clients may ask the user before such a call (R-3.3.40).
    pub destructive: bool,
}

/// Every tool, in the order of 03's table, plus `capture`.
pub const TOOLS: [ToolSpec; 18] = [
    ToolSpec {
        name: "list_vaults",
        description: "The vaults this server serves.",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "query_tasks",
        description: "Tasks matching a query in the vault's filter language (`is:open due:<=today #work`), with sort and group. Each task has `due_value` as written (a time with `Z` or an offset is an instant; one without a zone is floating, shown as written everywhere), and `due` and `due_local` in the vault's timezone.",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "get_task",
        description: "One task by id: fields as written, description, subtasks, project, backlinks, and its note's rev; `local` gives each `Z` or offset time in the vault's `timezone`.",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "create_task",
        description: "Adds a task (text with optional @key(value) tokens) to the inbox, a note, a project or under a task. Returns its id. Times (`2026-11-28T15:00`) are local times in the vault's timezone and are stored in UTC (`Z`); a time with `Z` or an offset is that instant.",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "capture",
        description: "Adds a task from natural language (`Call Bob tomorrow 3pm #work p1`) to the inbox, or to the note or project named with >Name.",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "update_task",
        description: "Changes a task's title and fields (set, flag, remove). Untouched text and unknown tokens stay as they are. Times for start, due and remind are local times in the vault's timezone, stored in UTC (`Z`); a time with `Z` or an offset is that instant; a value the task already has stays as written.",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "complete_task",
        description: "Marks a task done, stamped with the moment in UTC (or the `date` given); a recurring task gets its next instance above it, counted from that day in the vault's timezone, its times keeping their local time of day.",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "move_task",
        description: "Moves a task with its subtasks and description to a note, heading or parent task.",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "search",
        description: "Ranked full-text search over notes and tasks, best first, with snippets and highlighted words: words, \"phrases\", and query terms (#tag, due:, is:, project:) that filter. Returns {hits, total, words, filter}.",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "read_note",
        description: "A note's markdown and its rev (pass the rev back as expected_rev when writing).",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "write_note",
        description: "Replaces a note's whole content (creates it if missing). Needs expected_rev for an existing note; prefer edit_note.",
        read_only: false,
        destructive: true,
    },
    ToolSpec {
        name: "edit_note",
        description: "Targeted find/replace edits to a note; each find must occur exactly once.",
        read_only: false,
        destructive: true,
    },
    ToolSpec {
        name: "append_to_note",
        description: "Appends text to a note, optionally under a heading (created if missing).",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "add_attachment",
        description: "Adds a file (base64, at most 5 MiB) to the vault's attachments folder (`attachments` unless the vault's config names another) and appends its link ![[<path>]] to a note, with the `path` it returns. A file with the same bytes already there is reused.",
        read_only: false,
        destructive: false,
    },
    ToolSpec {
        name: "list_attachments",
        description: "The vault's files that are not notes (paths and sizes, never their content), each with the notes linking to it; optionally only those one note links to.",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "get_backlinks",
        description: "Links to a note (by path or id) or a task (by id).",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "agenda",
        description: "Tasks due between two days, by day in the vault's timezone.",
        read_only: true,
        destructive: false,
    },
    ToolSpec {
        name: "recent_changes",
        description: "The vault's change history: who changed which file, when.",
        read_only: true,
        destructive: false,
    },
];

/// The tools over one open vault: argument parsing and validation, error codes and JSON
/// results, over a [`Session`].
#[derive(Debug, Clone)]
pub struct VaultService {
    session: Arc<Mutex<Session>>,
    /// Whether the last re-read in [`VaultService::refreshed`] failed, so a failure that
    /// persists across requests is logged as an error once, when it starts (E9).
    reread_failing: Arc<AtomicBool>,
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::new("invalid_input", message)
}

fn not_found(message: impl Into<String>) -> ToolError {
    ToolError::new("not_found", message)
}

fn vault_error(e: &VaultError) -> ToolError {
    match e {
        VaultError::NotInitialised => ToolError::new("vault_not_initialised", e.to_string()),
        VaultError::EditMissing(p) => not_found(format!("no note at `{p}`")),
        VaultError::UnknownChange(_) => not_found(e.to_string()),
        _ => ToolError::new("vault_error", e.to_string()),
    }
}

fn op_error(e: &OpError) -> ToolError {
    match e {
        OpError::NoSuchNote(_)
        | OpError::NoSuchFile(_)
        | OpError::NoSuchTask { .. }
        | OpError::NoTaskWithId(_)
        | OpError::UnknownProject(_) => not_found(e.to_string()),
        _ => invalid(e.to_string()),
    }
}

impl From<SessionError> for ToolError {
    fn from(e: SessionError) -> Self {
        let message = e.to_string();
        match e {
            SessionError::RevMismatch { path, rev, content } => {
                ToolError::rev_mismatch(&path, rev.as_ref(), content.as_deref())
            }
            SessionError::Conflict => ToolError::new("conflict", message),
            SessionError::PartialWrite { written } => ToolError::new("partial_write", message)
                .with_data(
                    json!({ "written": written.iter().map(VaultPath::as_str).collect::<Vec<_>>() }),
                ),
            SessionError::Op(op) => op_error(&op),
            SessionError::Edit(_) => invalid(message),
            SessionError::Vault(v) => vault_error(&v),
        }
    }
}

impl From<ApiError> for ToolError {
    fn from(e: ApiError) -> Self {
        if e.message == VaultError::NotInitialised.to_string() {
            return ToolError::new("vault_not_initialised", e.message);
        }
        let code = match e.code {
            "notFound" => "not_found",
            "invalid" => "invalid_input",
            "conflict" => "conflict",
            _ => "vault_error",
        };
        ToolError::new(code, e.message)
    }
}

fn parse_args<T: DeserializeOwned>(args: Value) -> Result<T, ToolError> {
    let args = if args.is_null() { json!({}) } else { args };
    serde_json::from_value(args).map_err(|e| invalid(format!("invalid arguments: {e}")))
}

fn vault_path(s: &str) -> Result<VaultPath, ToolError> {
    VaultPath::new(s).map_err(|e| invalid(e.to_string()))
}

fn task_id(s: &str) -> Result<TaskId, ToolError> {
    TaskId::parse(s.trim().trim_start_matches('@')).map_err(|e| invalid(e.to_string()))
}

fn date(s: &str) -> Result<Date, ToolError> {
    s.parse()
        .map_err(|_| invalid(format!("`{s}` is not a date (YYYY-MM-DD)")))
}

fn rev(s: &str) -> Result<ContentHash, ToolError> {
    s.parse()
        .map_err(|_| invalid(format!("`{s}` is not a rev")))
}

fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// Field changes from a `fields` map (R-3.3.45): a string or number sets, `true` sets a flag,
/// `null` removes.
fn field_changes(fields: &BTreeMap<String, Value>) -> Result<Vec<FieldChange>, ToolError> {
    fields
        .iter()
        .map(|(key, v)| match v {
            Value::String(s) => Ok(FieldChange::Set {
                key: key.clone(),
                value: Some(s.clone()),
            }),
            Value::Bool(true) => Ok(FieldChange::Set {
                key: key.clone(),
                value: None,
            }),
            Value::Null => Ok(FieldChange::Remove { key: key.clone() }),
            Value::Number(n) => Ok(FieldChange::Set {
                key: key.clone(),
                value: Some(n.to_string()),
            }),
            other => Err(invalid(format!(
                "field `{key}`: expected a string, true or null, not {other}"
            ))),
        })
        .collect()
}

/// The session's notes as a set, borrowed (no copy), for lookups that need them all.
fn note_set(s: &Session) -> NoteSet<'_> {
    NoteSet::from_refs(s.notes(), s.config().inbox.clone())
}

fn find_task(set: &NoteSet<'_>, id: &TaskId) -> Result<TaskRef, ToolError> {
    set.find_task(id)
        .ok_or_else(|| not_found(format!("no task has the id `{id}`")))
}

impl VaultService {
    /// The tools over `vault`.
    #[must_use]
    pub fn new(vault: Vault) -> Self {
        let name = vault.config().name.clone();
        Self::from_session(Session::from_vault(&name, vault))
    }

    /// The tools over an open session.
    #[must_use]
    pub fn from_session(session: Session) -> Self {
        Self::shared(Arc::new(Mutex::new(session)))
    }

    /// The tools over a session shared with others (mimirbased's per-vault sessions).
    #[must_use]
    pub fn shared(session: Arc<Mutex<Session>>) -> Self {
        Self {
            session,
            reread_failing: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The shared session.
    #[must_use]
    pub fn handle(&self) -> Arc<Mutex<Session>> {
        Arc::clone(&self.session)
    }

    /// The session as it is.
    pub fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session, re-read from the files first, so changes by other programs are seen
    /// (R-3.3.44): what a long-running stdio server does before each request.
    pub fn refreshed(&self) -> MutexGuard<'_, Session> {
        let mut s = self.session();
        // A note that could not be re-read keeps its last version and the request goes on; the
        // failed read is logged here, where it is handled, and retried on the next request. A
        // failure that persists is an error once, when it starts, not on every request (E9).
        match s.refresh() {
            Ok(()) => {
                if self.reread_failing.swap(false, Ordering::SeqCst) {
                    tracing::info!("re-reading the vault works again");
                }
            }
            Err(e) => {
                if self.reread_failing.swap(true, Ordering::SeqCst) {
                    tracing::debug!(error = %e, "re-reading the vault still fails");
                } else {
                    tracing::error!(error = %e, "re-reading the vault failed");
                }
            }
        }
        s
    }

    /// Runs an operation and writes it as `actor` (R-3.3.44); with `expected`, only if the note
    /// still has that rev (R-3.3.43). Returns the JSON result of a write tool.
    ///
    /// # Errors
    /// The operation's error, `rev_mismatch`, `conflict`, `partial_write`, `vault_error`.
    pub fn run_op(
        s: &mut Session,
        actor: &Actor,
        expected: Option<(&VaultPath, &str)>,
        op: &OpFn<'_>,
    ) -> Result<Value, ToolError> {
        let expected = expected.map(|(p, r)| rev(r).map(|r| (p, r))).transpose()?;
        let applied = s.run_op(actor, expected.as_ref().map(|(p, r)| (*p, r)), op)?;
        Ok(outcome_json(&applied))
    }

    /// Undoes a change as `actor` (R-3.3.60, R-3.10.7).
    ///
    /// # Errors
    /// An unknown change (`not_found`); storage errors.
    pub fn undo(&self, id: &ChangeId, actor: &Actor) -> Result<UndoOutcome, ToolError> {
        Ok(self.session().undo_change(id, actor)?)
    }

    /// Runs tool `name` with `args` as `actor` (R-3.3.40). `read_only` refuses every tool that
    /// writes (R-3.3.42).
    ///
    /// # Errors
    /// A [`ToolError`] with a stable code: `invalid_input`, `invalid_query`, `not_found`,
    /// `rev_mismatch`, `conflict`, `partial_write`, `read_only`, `unknown_tool`, `vault_error`.
    pub fn call(
        &self,
        name: &str,
        args: Value,
        actor: &Actor,
        read_only: bool,
    ) -> Result<Value, ToolError> {
        let spec = TOOLS
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| ToolError::new("unknown_tool", format!("no tool `{name}`")))?;
        if read_only && !spec.read_only {
            return Err(ToolError::new(
                "read_only",
                format!("`{name}` writes, and this server is read-only"),
            ));
        }
        let mut guard = self.session();
        let s = &mut *guard;
        match name {
            "list_vaults" => {
                parse_args::<args::NoArgs>(args)?;
                let name = s.config().name.clone();
                Ok(json!({ "vaults": [vault_json(&name, &name, read_only, s.config())] }))
            }
            "query_tasks" => query_tasks(s, parse_args(args)?, actor),
            "get_task" => get_task(s, &parse_args(args)?),
            "create_task" => create_task(s, &parse_args(args)?, actor),
            "capture" => capture(s, &parse_args(args)?, actor),
            "update_task" => update_task(s, &parse_args(args)?, actor),
            "complete_task" => complete_task(s, &parse_args(args)?, actor),
            "move_task" => move_task(s, &parse_args(args)?, actor),
            "search" => search(s, &parse_args(args)?),
            "read_note" => read_note(s, &parse_args(args)?),
            "write_note" => write_note(s, &parse_args(args)?, actor),
            "edit_note" => edit_note(s, &parse_args(args)?, actor),
            "append_to_note" => append_to_note(s, &parse_args(args)?, actor),
            "add_attachment" => add_attachment(s, &parse_args(args)?, actor),
            "list_attachments" => list_attachments(s, &parse_args(args)?),
            "get_backlinks" => get_backlinks(s, &parse_args(args)?),
            "agenda" => agenda(s, &parse_args(args)?, actor),
            _ => recent_changes(s, &parse_args(args)?),
        }
    }

    /// The vault's notes, for `resources/list`.
    ///
    /// # Errors
    /// Storage errors.
    pub fn note_paths(&self) -> Result<Vec<VaultPath>, ToolError> {
        Ok(self.session().notes().map(|n| n.path.clone()).collect())
    }

    /// A note's text, for `resources/read`.
    ///
    /// # Errors
    /// [`ToolError`] `not_found`.
    pub fn note_text(&self, path: &VaultPath) -> Result<String, ToolError> {
        self.session()
            .note(path)
            .map(|n| n.source().to_owned())
            .ok_or_else(|| not_found(format!("no note at `{path}`")))
    }

    /// The vault's name.
    #[must_use]
    pub fn vault_name(&self) -> String {
        self.session().config().name.clone()
    }
}

/// The `list_vaults` entry of one vault (R-3.3.48): its id (the name on stdio), name, access,
/// inbox and timezone. The one shape `dispatch` and [`VaultService::call`] both return.
#[must_use]
pub fn vault_json(id: &str, name: &str, read_only: bool, c: &VaultConfig) -> Value {
    json!({ "id": id, "name": name, "read_only": read_only, "inbox": c.inbox, "timezone": c.timezone })
}

fn query_tasks(s: &Session, a: args::QueryTasks, actor: &Actor) -> Result<Value, ToolError> {
    let mut text = if a.query.trim().is_empty() {
        "is:open".to_owned()
    } else {
        a.query
    };
    if let Some(sort) = &a.sort {
        let _ = write!(text, "\nsort: {sort}");
    }
    if let Some(group) = &a.group {
        let _ = write!(text, "\ngroup: {group}");
    }
    let q = query::parse(&text).map_err(|e| ToolError::new("invalid_query", e.to_string()))?;
    let now = s.now_zoned();
    let resolved = q.resolve_dates(now.date(), s.config().week_start);
    let mut hits = s.index().query(&resolved, &me(actor), now.time_zone());
    let total = hits.len();
    hits.truncate(a.limit.unwrap_or(100));
    Ok(json!({ "total": total, "tasks": hits }))
}

/// The session's zone and its IANA name, or, when it has none (a fixed offset, a POSIX `TZ`
/// string), the vault's zone and name (UTC if the vault's is unknown), so a reported name always
/// matches the zone times were shown in (R-3.3.45).
fn named_zone(s: &Session) -> (TimeZone, String) {
    let named = |zone: TimeZone| zone.iana_name().map(str::to_owned).map(|name| (zone, name));
    named(s.zone())
        .or_else(|| TimeZone::get(&s.config().timezone).ok().and_then(named))
        .unwrap_or_else(|| (TimeZone::UTC, "UTC".to_owned()))
}

fn get_task(s: &Session, a: &args::TaskById) -> Result<Value, ToolError> {
    let id = task_id(&a.id)?;
    let set = note_set(s);
    let r = find_task(&set, &id)?;
    let note = s
        .note(&r.path)
        .ok_or_else(|| not_found("the note is gone"))?;
    let task = &note.tasks[r.index];
    let subtasks: Vec<Value> = task
        .subtasks
        .iter()
        .map(|&i| json!({ "id": note.tasks[i].id(), "title": note.tasks[i].title, "status": note.tasks[i].status }))
        .collect();
    // Each instant (a `Z` or offset time) rendered in the session's zone (R-3.1.62), reported
    // by name in `timezone` (R-3.3.45). A zone with no IANA name (a fixed offset, a POSIX `TZ`
    // string) cannot be named, so `local` then uses the vault's zone (UTC if unknown), which can.
    let (zone, zone_name) = named_zone(s);
    let local: serde_json::Map<String, Value> = ["start", "due", "remind"]
        .iter()
        .filter_map(|key| {
            let shown: Vec<Value> = task
                .tokens_with(key)
                .filter_map(|t| t.value.as_deref()?.parse::<DateValue>().ok())
                .filter(|v| v.instant().is_some())
                .map(|v| json!(v.shown_in(&zone).to_string()))
                .collect();
            match shown.len() {
                0 => None,
                1 if *key != "remind" => Some(((*key).to_owned(), shown[0].clone())),
                _ => Some(((*key).to_owned(), Value::Array(shown))),
            }
        })
        .collect();
    Ok(json!({
        "path": r.path,
        "index": r.index,
        "rev": s.rev(&r.path).map(|h| h.to_hex()),
        // The zone `local` is given in (R-3.3.45): the session's, which may differ from the
        // vault's (the CLI shows times in the system's zone).
        "timezone": zone_name,
        "local": local,
        "task": task,
        "subtasks": subtasks,
        "project": set.projects().project_of(note, r.index),
        "backlinks": s.index().backlinks(&BacklinkTarget::Task(id.clone())),
    }))
}

fn target(
    s: &Session,
    note: Option<&str>,
    heading: Option<&str>,
    project: Option<&str>,
    under: Option<&str>,
) -> Result<Target, ToolError> {
    if let Some(under) = under {
        return Ok(Target::Under {
            parent: find_task(&note_set(s), &task_id(under)?)?,
        });
    }
    if let Some(name) = project {
        // By key, else by title or folder name ignoring case and accents (R-3.3.45); an
        // unknown one is refused by the op with its key.
        let set = note_set(s);
        let key = set
            .projects()
            .by_key(name)
            .or_else(|| set.projects().by_name(name))
            .map_or_else(|| name.to_owned(), |p| p.key.as_str().to_owned());
        return Ok(Target::Project {
            key,
            section: heading.map(str::to_owned),
        });
    }
    match note {
        Some(n) => Ok(Target::Note {
            path: vault_path(n)?,
            heading: heading.map(str::to_owned),
        }),
        None if heading.is_some() => Ok(Target::Note {
            path: s.config().inbox.clone(),
            heading: heading.map(str::to_owned),
        }),
        None => Ok(Target::Inbox),
    }
}

fn create_task(s: &mut Session, a: &args::CreateTask, actor: &Actor) -> Result<Value, ToolError> {
    let text = a.text.trim();
    if text.contains(['\n', '\r']) {
        return Err(invalid("the task text must be one line"));
    }
    let line = parse_task_line(&format!("- [ ] {text}"))
        .ok_or_else(|| invalid("the text cannot be a task"))?;
    let mut tokens: Vec<(String, Option<String>)> =
        line.tokens.into_iter().map(|t| (t.key, t.value)).collect();
    // `p` must be a level and `status` one of the vault's (R-3.1.18, R-3.1.66).
    for c in s.checked_fields(field_changes(&a.fields)?)? {
        match c {
            FieldChange::Set { key, value } => tokens.push((key, value)),
            // R-3.3.45: a new task's fields are a string, a number or `true`.
            FieldChange::Remove { key } => {
                return Err(invalid(format!(
                    "field `{key}`: null removes a field; a new task has none to remove (use update_task)"
                )));
            }
            FieldChange::Title { .. } | FieldChange::Add { .. } => {}
        }
    }
    let mut task = NewTask {
        title: line.title,
        tokens,
    };
    // Times are local in the vault's zone, stored in UTC (R-3.1.62).
    task.store_times(&s.zone());
    let target = target(
        s,
        a.note.as_deref(),
        a.heading.as_deref(),
        a.project.as_deref(),
        a.under.as_deref(),
    )?;
    VaultService::run_op(s, actor, None, &|set, g| {
        ops::create_task(set, &task, &target, g)
    })
}

fn capture(s: &mut Session, a: &args::Capture, actor: &Actor) -> Result<Value, ToolError> {
    let request = vault_core::session::api::CaptureRequest {
        vault: String::new(),
        text: a.text.clone(),
        ignored: Vec::new(),
        locale: a.locale.clone().unwrap_or_else(|| "en-US".to_owned()),
        date_order: None, // agents write ISO dates; the locale's order reads any other
        defaults: None,
        project_folder: String::new(), // a new `#Name` project is made at the vault's root (R-3.3.58)
    };
    let prepared = s.prepare_capture(&request, actor)?;
    let (task, target) = (&prepared.task, &prepared.target);
    let mut out = VaultService::run_op(s, actor, None, &|set, g| {
        ops::create_task(set, task, target, g)
    })?;
    // The writes that created the `#Name` project come first, as `Session::capture` lists
    // them, so every change made is in the result and can be undone.
    let mut changes = Vec::with_capacity(prepared.changes.len());
    for id in &prepared.changes {
        let record = s
            .vault()
            .history()
            .get(id)
            .map_err(|e| vault_error(&e.into()))?
            .ok_or_else(|| {
                ToolError::new("vault_error", format!("change {id} is not in history"))
            })?;
        changes.push(change_json(&record));
    }
    if let Some(Value::Array(written)) = out.get_mut("changes") {
        changes.append(written);
    }
    out["changes"] = Value::Array(changes);
    out["title"] = json!(task.title);
    if let Some(key) = &prepared.created_project {
        out["created_project"] = json!(key);
    }
    Ok(out)
}

fn update_task(s: &mut Session, a: &args::UpdateTask, actor: &Actor) -> Result<Value, ToolError> {
    let id = task_id(&a.id)?;
    let mut changes = field_changes(&a.fields)?;
    if let Some(t) = &a.title {
        changes.insert(0, FieldChange::Title { title: t.clone() });
    }
    // `p` must be a level and `status` one of the vault's, which setting reopens a closed task
    // (R-3.1.66, R-3.3.45).
    let changes = s.checked_fields(changes)?;
    let path = find_task(&note_set(s), &id)?.path;
    let expected = a.expected_rev.as_deref().map(|r| (&path, r));
    let zone = s.zone();
    VaultService::run_op(s, actor, expected, &|set, g| {
        let r = set
            .find_task(&id)
            .ok_or_else(|| OpError::NoTaskWithId(id.to_string()))?;
        // Times are local in the vault's zone, stored in UTC; values the task has stay
        // (R-3.1.62).
        let t = set.get(&r.path).and_then(|n| n.tasks.get(r.index));
        let changes = ops::stored_changes(&changes, t, &zone);
        ops::update_task(set, &r, &changes, g)
    })
}

fn complete_task(
    s: &mut Session,
    a: &args::CompleteTask,
    actor: &Actor,
) -> Result<Value, ToolError> {
    let id = task_id(&a.id)?;
    // A date the agent gives is written as that date; otherwise the completion's instant in
    // UTC, to the minute (R-3.1.46, R-3.1.62).
    let when = match a.date.as_deref().map(date).transpose()? {
        Some(day) => DateValue::Date(day),
        None => s.completion_stamp(),
    };
    find_task(&note_set(s), &id)?;
    let zone = s.zone();
    VaultService::run_op(s, actor, None, &|set, g| {
        let r = set
            .find_task(&id)
            .ok_or_else(|| OpError::NoTaskWithId(id.to_string()))?;
        ops::complete(set, &r, &when, &zone, g)
    })
}

fn move_task(s: &mut Session, a: &args::MoveTask, actor: &Actor) -> Result<Value, ToolError> {
    let id = task_id(&a.id)?;
    if a.note.is_none() && a.under.is_none() {
        return Err(invalid("give `note` or `under`"));
    }
    find_task(&note_set(s), &id)?;
    let target = target(
        s,
        a.note.as_deref(),
        a.heading.as_deref(),
        None,
        a.under.as_deref(),
    )?;
    VaultService::run_op(s, actor, None, &|set, g| {
        let r = set
            .find_task(&id)
            .ok_or_else(|| OpError::NoTaskWithId(id.to_string()))?;
        ops::move_task(set, &r, &target, g)
    })
}

fn search(s: &Session, a: &args::Search) -> Result<Value, ToolError> {
    let kind = match a.kind.as_deref().unwrap_or("all") {
        "notes" => SearchScope::Notes,
        "tasks" => SearchScope::Tasks,
        "all" => SearchScope::All,
        other => {
            return Err(invalid(format!(
                "kind must be notes, tasks or all, not `{other}`"
            )));
        }
    };
    // R-3.3.76: ranked hits, best first, with snippets.
    let result = s.search(&SearchRequest {
        text: a.query.clone(),
        kind,
        limit: a.limit,
        ..SearchRequest::default()
    })?;
    Ok(json!(result))
}

fn note_path(s: &Session, a: &args::NoteRef) -> Result<VaultPath, ToolError> {
    match (&a.path, &a.id) {
        (Some(p), _) => vault_path(p),
        (None, Some(id)) => {
            let id = NoteId::parse(id).map_err(|e| invalid(e.to_string()))?;
            s.notes()
                .find(|n| n.frontmatter.as_ref().and_then(Frontmatter::id).as_ref() == Some(&id))
                .map(|n| n.path.clone())
                .ok_or_else(|| not_found(format!("no note has the id `{id}`")))
        }
        (None, None) => Err(invalid("give `path` or `id`")),
    }
}

fn read_note(s: &Session, a: &args::NoteRef) -> Result<Value, ToolError> {
    let path = note_path(s, a)?;
    let note = s
        .note(&path)
        .ok_or_else(|| not_found(format!("no note at `{path}`")))?;
    Ok(
        json!({ "path": path, "rev": ContentHash::of(note.source().as_bytes()).to_hex(), "content": note.source() }),
    )
}

fn write_note(s: &mut Session, a: &args::WriteNote, actor: &Actor) -> Result<Value, ToolError> {
    let path = vault_path(&a.path)?;
    let expected = a.expected_rev.as_deref().map(rev).transpose()?;
    Ok(write_json(&s.write_note(
        &path,
        expected.as_ref(),
        &a.content,
        actor,
        WriteMode::Strict,
    )?))
}

fn edit_note(s: &mut Session, a: &args::EditNote, actor: &Actor) -> Result<Value, ToolError> {
    let path = vault_path(&a.path)?;
    if a.edits.is_empty() {
        return Err(invalid("give at least one edit"));
    }
    let edits_for = |text: &str| -> Result<Vec<Edit>, ToolError> {
        find_replace_edits(
            text,
            a.edits
                .iter()
                .map(|e| (e.find.as_str(), e.replace.as_str())),
        )
        .map_err(|e| match e {
            // R-3.3.43: `not_found` if absent, `invalid_input` otherwise.
            FindReplaceError::Missing(_) => not_found(e.to_string()),
            _ => invalid(e.to_string()),
        })
    };
    let expected = a.expected_rev.as_deref().map(rev).transpose()?;
    Ok(write_json(&s.edit_note(
        &path,
        expected.as_ref(),
        actor,
        &edits_for,
    )?))
}

fn append_to_note(
    s: &mut Session,
    a: &args::AppendToNote,
    actor: &Actor,
) -> Result<Value, ToolError> {
    let path = vault_path(&a.path)?;
    VaultService::run_op(s, actor, None, &|set, _| {
        ops::append_to_note(set, &path, &a.content, a.heading.as_deref())
    })
}

/// The most `add_attachment` takes, decoded (R-3.3.49): 5 MiB, below the app's 32 MiB, since
/// the bytes travel inside a JSON message.
pub const MCP_ATTACHMENT_BYTES: usize = 5 * 1024 * 1024;

/// Whether base64 text `encoded_len` characters long may decode to at most
/// [`MCP_ATTACHMENT_BYTES`] (R-3.3.49): every 4 characters are 3 bytes, less up to 2 of padding.
/// Text that may fit is decoded and its length checked; longer text is refused undecoded.
fn may_fit(encoded_len: usize) -> bool {
    encoded_len / 4 * 3 <= MCP_ATTACHMENT_BYTES + 2
}

fn add_attachment(
    s: &mut Session,
    a: &args::AddAttachment,
    actor: &Actor,
) -> Result<Value, ToolError> {
    use base64::Engine as _;
    let note = vault_path(&a.note)?;
    let too_large = || {
        invalid(format!(
            "the file is larger than 5 MiB ({MCP_ATTACHMENT_BYTES} bytes), the most add_attachment takes; put it into the attachments folder directly"
        ))
    };
    let encoded = a.content_base64.trim();
    // Checked before decoding, so an oversized argument is never decoded.
    if !may_fit(encoded.len()) {
        return Err(too_large());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| invalid(format!("content_base64 is not base64: {e}")))?;
    if bytes.len() > MCP_ATTACHMENT_BYTES {
        return Err(too_large());
    }
    let (added, applied) =
        s.attach_to_note(&note, &a.file_name, &bytes, a.heading.as_deref(), actor)?;
    let mut v = outcome_json(&applied);
    v["path"] = json!(added.path);
    v["link"] = json!(added.link);
    Ok(v)
}

fn list_attachments(s: &Session, a: &args::ListAttachments) -> Result<Value, ToolError> {
    let note = a.note.as_deref().map(vault_path).transpose()?;
    let list = s.list_attachments(note.as_ref())?;
    let attachments: Vec<Value> = list
        .iter()
        .map(|f| json!({ "path": f.path, "size": f.size, "linked_from": f.linked_from }))
        .collect();
    Ok(json!({ "attachments": attachments }))
}

fn get_backlinks(s: &Session, a: &args::NoteRef) -> Result<Value, ToolError> {
    let target = match (&a.path, &a.id) {
        (None, Some(id)) if id.trim_start_matches('@').starts_with("t-") => {
            BacklinkTarget::Task(task_id(id)?)
        }
        _ => BacklinkTarget::Note(note_path(s, a)?),
    };
    Ok(json!({ "backlinks": s.index().backlinks(&target) }))
}

fn agenda(s: &Session, a: &args::Agenda, actor: &Actor) -> Result<Value, ToolError> {
    let from = a
        .from
        .as_deref()
        .map(date)
        .transpose()?
        .unwrap_or_else(|| s.today());
    let to = match a.to.as_deref() {
        Some(t) => date(t)?,
        None => from.checked_add(jiff::Span::new().days(7)).unwrap_or(from),
    };
    if to < from {
        return Err(invalid("`to` is before `from`"));
    }
    let mut days: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for hit in s.index().agenda(from, to, &me(actor), &s.zone()) {
        // Every agenda hit is due in the range (build-assumptions: by due date only).
        if let Some(day) = hit.due {
            days.entry(day.to_string()).or_default().push(to_json(&hit));
        }
    }
    Ok(json!({ "from": from.to_string(), "to": to.to_string(), "days": days }))
}

fn recent_changes(s: &Session, a: &args::RecentChanges) -> Result<Value, ToolError> {
    let since = a
        .since
        .as_deref()
        .map(|t| {
            t.parse::<Timestamp>()
                .map_err(|_| invalid(format!("`{t}` is not an RFC 3339 time")))
        })
        .transpose()?;
    let actor = a
        .actor
        .as_deref()
        .map(|t| t.parse::<Actor>().map_err(|e| invalid(e.to_string())))
        .transpose()?;
    let path = a.path.as_deref().map(vault_path).transpose()?;
    let records = s.changes(&ChangeFilter { since, actor, path })?;
    let limit = a.limit.unwrap_or(50);
    let skip = records.len().saturating_sub(limit);
    Ok(json!({ "total": records.len(), "changes": records[skip..] }))
}

/// The handle `assign:me` means for this caller: the agent's or user's name.
fn me(actor: &Actor) -> String {
    match actor {
        Actor::Agent(n) | Actor::User(n) | Actor::Device(n) => n.clone(),
        _ => String::new(),
    }
}

fn change_json(r: &ChangeRecord) -> Value {
    json!({ "path": r.path, "change": r.id.to_string(), "rev": r.after.as_ref().map(ContentHash::to_hex) })
}

fn outcome_json(a: &Applied) -> Value {
    json!({
        "task_id": a.outcome.task_id,
        "created_id": a.outcome.created_id,
        "changes": a.written.iter().map(change_json).collect::<Vec<_>>(),
        "warnings": a.outcome.warnings,
    })
}

/// The result of a note write: the change (none if the content was already that) and the rev.
fn write_json(w: &NoteWrite) -> Value {
    json!({ "changes": w.change.iter().map(change_json).collect::<Vec<_>>(), "rev": w.rev.as_ref().map(ContentHash::to_hex) })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    proptest::proptest! {
        /// R-3.3.49: the check before decoding never refuses base64 of a file within the
        /// limit, and refuses every text whose decoded bytes must be over it.
        #[test]
        fn r_3_3_49_the_size_check_before_decoding(n in (MCP_ATTACHMENT_BYTES - 64)..(MCP_ATTACHMENT_BYTES + 64), extra in 0usize..16) {
            let encoded = n.div_ceil(3) * 4;
            proptest::prop_assert_eq!(may_fit(encoded), n <= MCP_ATTACHMENT_BYTES + 1, "{} bytes", n);
            if n <= MCP_ATTACHMENT_BYTES {
                proptest::prop_assert!(may_fit(encoded));
            }
            // At least this many bytes: refused unless it may still be within the limit.
            let longer = encoded + 4 * extra;
            if longer / 4 * 3 > MCP_ATTACHMENT_BYTES + 2 {
                proptest::prop_assert!(!may_fit(longer));
            }
        }
    }

    #[test]
    fn r_3_3_49_the_size_check_before_decoding_at_its_edges() {
        // The longest base64 of a file within the limit passes; 4 characters more can't fit.
        let max = MCP_ATTACHMENT_BYTES.div_ceil(3) * 4;
        assert!(may_fit(max));
        assert!(!may_fit(max + 4));
        assert!(may_fit(0));
    }

    #[test]
    fn r_3_3_40_conflict_and_partial_write_have_their_codes() {
        let e = ToolError::from(SessionError::Conflict);
        assert_eq!(e.code, "conflict");
        let written = vec![VaultPath::new("a.md").unwrap()];
        let e = ToolError::from(SessionError::PartialWrite { written });
        assert_eq!(e.code, "partial_write");
        assert_eq!(
            serde_json::to_value(&e).unwrap()["data"]["written"],
            json!(["a.md"])
        );
        let e = ToolError::from(SessionError::Op(OpError::NoTaskWithId("t-1".into())));
        assert_eq!(e.code, "not_found");
    }
}
