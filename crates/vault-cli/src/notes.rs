// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend note show|write|append|edit|rename|move|delete`, `allmend file
//! add|rename|move|delete` and `allmend folder move|delete` (R-3.3.84 to R-3.3.86, R-3.3.126):
//! a CLI-only or sandboxed agent reads and writes
//! notes through the same code as MCP's `read_note`, `write_note`, `append_to_note` and
//! `edit_note`, and renames, moves and deletes them and other files through the session's ops
//! the app uses, attributed to `--as agent:<name>`.

use std::io::{Read as _, Write};
use std::path::Path;

use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::ops::NoteSet;
use vault_core::paths::VaultPath;
use vault_core::session::api::{ApplyResult, Op};
use vault_core::session::{ApiError, DeleteItem, ItemKind, Refusal, Session};
use vault_core::vault::presence;
use vault_mcp::{ToolError, VaultService};

use crate::cli::{AsArgs, FileCommand, NoteCommand, PeopleCommand, ProcedureCommand, RunArgs};
use crate::commands::{
    Failure, create_on, fail, mcp_actor, open, open_in_vault_zone, print, read_upload,
};

/// Who a note or file command (R-3.3.84), or `add`, `done` or `edit` (R-3.3.92), writes as:
/// `--as agent:<name>`, else the CLI's own actor `cli`. An agent's use is noted as its presence on this device (R-3.3.83), with
/// `--instance`.
pub(crate) fn acting(s: &Session, who: &AsArgs) -> Result<Actor, Failure> {
    // `--instance` without `--as` is refused by clap (`AsArgs`), before the vault is opened.
    let Some(text) = who.as_.as_deref() else {
        return Ok(Actor::Cli);
    };
    let actor = mcp_actor(text.trim())?;
    if let Actor::Agent(name) = &actor {
        note_presence(s, name, who.instance.as_deref());
    }
    Ok(actor)
}

/// Notes the agent `name`'s use of the CLI as its presence on this device (R-3.3.83, R-3.3.84,
/// R-3.3.87), with `client` null, `read_only` false and `instance` from `--instance`.
/// Presence is only "last used" on this device: a folder that can't be written costs a warning
/// and nothing else, as for `allmend mcp`.
pub(crate) fn note_presence(s: &Session, name: &str, instance: Option<&str>) {
    let record = presence::Presence {
        name: name.to_owned(),
        last_seen: s.vault().clock().now(),
        client: None,
        read_only: false,
        instance: instance.map(str::to_owned),
        mount: presence::mount_of_vault(s.vault().fs().as_ref()),
    };
    if let Err(error) = presence::record(s.vault().fs().as_ref(), &record) {
        tracing::warn!("could not note the agent's presence: {error}");
    }
}

/// The note `note` names (R-3.3.84): by path, then file name, then title, ignoring letter case,
/// as a `[[link]]` resolves (R-3.1.49).
pub(crate) fn find_note(s: &Session, note: &str) -> Option<VaultPath> {
    let set = NoteSet::from_refs(s.notes(), s.config().inbox.clone());
    set.resolve_wiki(note).map(|n| n.path.clone())
}

/// The template `name` names (R-3.10.39): a template whose path, file name (with or without
/// `.md`) or title is `name`, ignoring letter case; else any note `name` names, as a `[[link]]`
/// does; exit 1 when none does.
fn find_template(s: &Session, name: &str) -> Result<VaultPath, Failure> {
    let templates = s.templates().into_iter().map(|t| (t.path, t.title));
    find_named(s, templates, name, "template")
}

/// The first of `items` (path and title) whose path, file name (with or without `.md`) or title
/// is `name`, ignoring letter case; else any note `name` names, as a `[[link]]` does; exit 1,
/// naming the `kind` looked for, when none does. One rule for templates (R-3.10.39) and
/// procedures (R-3.3.102).
fn find_named(
    s: &Session,
    items: impl IntoIterator<Item = (VaultPath, String)>,
    name: &str,
    kind: &str,
) -> Result<VaultPath, Failure> {
    let wanted = name.trim().to_lowercase();
    let found = items.into_iter().find(|(path, title)| {
        let full = path.as_str().to_lowercase();
        let file = path.file_name().to_lowercase();
        [
            full.as_str(),
            full.trim_end_matches(".md"),
            file.as_str(),
            file.trim_end_matches(".md"),
            &title.to_lowercase(),
        ]
        .contains(&wanted.as_str())
    });
    match found {
        Some((path, _)) => Ok(path),
        None => find_note(s, name)
            .ok_or_else(|| fail(1, format!("no {kind} or note is called `{name}`"))),
    }
}

/// `allmend templates` (R-3.10.39): the template notes by title, one `path  title` line each;
/// `--json` gives `[{path, title}]`.
///
/// # Errors
/// As opening the vault.
pub fn templates(given: Option<&Path>, json: bool, out: &mut dyn Write) -> Result<u8, Failure> {
    let service = open(given)?;
    let list: Vec<Value> = service
        .session()
        .templates()
        .into_iter()
        .map(|t| json!({ "path": t.path, "title": t.title }))
        .collect();
    let v = Value::Array(list);
    print(out, json, &v, |v| {
        let mut text = String::new();
        for t in v.as_array().into_iter().flatten() {
            text.push_str(t["path"].as_str().unwrap_or(""));
            text.push_str("  ");
            text.push_str(t["title"].as_str().unwrap_or(""));
            text.push('\n');
        }
        text
    })?;
    Ok(0)
}

/// `allmend templates add-starter [--locale]` (R-3.3.121): `add_starter_templates` as the actor
/// `cli`, in `--locale`'s language, else the system's; prints each note written, or that none was
/// missing; `--json` gives `{written, changes}`.
///
/// # Errors
/// As opening the vault and the op.
pub fn add_starter(
    given: Option<&Path>,
    locale: Option<&str>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let mut session = service.session();
    let op = Op::AddStarterTemplates {
        locale: crate::commands::starter_locale(locale),
    };
    let (result, _) = crate::commands::apply_as_cli(&mut session, &op)?;
    let written: Vec<&str> = result.files.iter().map(|f| f.path.as_str()).collect();
    let changes: Vec<String> = result.changes.iter().map(ToString::to_string).collect();
    let v = json!({ "written": written, "changes": changes });
    print(out, json, &v, |v| {
        let written = v["written"].as_array().map_or(&[][..], Vec::as_slice);
        if written.is_empty() {
            return "All starter templates are there already\n".to_owned();
        }
        written.iter().fold(String::new(), |mut text, p| {
            text.push_str("Added ");
            text.push_str(p.as_str().unwrap_or(""));
            text.push('\n');
            text
        })
    })?;
    Ok(0)
}

/// The procedure `name` names (R-3.3.102): a procedure whose path, file name (with or without
/// `.md`) or title is `name`, ignoring letter case; else any note `name` names, as a `[[link]]`
/// does (the start then says it is no procedure); exit 1 when none does.
fn find_procedure(s: &Session, name: &str) -> Result<VaultPath, Failure> {
    let procedures = s.procedures().into_iter().map(|p| (p.path, p.title));
    find_named(s, procedures, name, "procedure")
}

/// `allmend run <procedure> [--set name=value]…` (R-3.3.102): MCP's `start_procedure` as the
/// actor `--as` names, in the vault's zone (the run's dates are the vault's days); a `--set`
/// without `=` exits 2.
///
/// # Errors
/// As opening the vault and the tool.
pub fn run(
    given: Option<&Path>,
    a: &RunArgs,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let mut inputs = serde_json::Map::new();
    for pair in &a.set {
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| fail(2, format!("`--set {pair}`: give `name=value`")))?;
        inputs.insert(name.trim().to_owned(), Value::String(value.to_owned()));
    }
    let service = open_in_vault_zone(given)?;
    let session = service.session();
    let procedure = find_procedure(&session, &a.procedure)?;
    let actor = acting(&session, who)?;
    drop(session);
    let v = service.call(
        "start_procedure",
        json!({
            "procedure": procedure,
            "inputs": inputs,
            "note": a.note,
            "heading": a.heading,
            "project": a.project,
            "title": a.title,
        }),
        &actor,
        false,
    )?;
    print(out, json, &v, crate::output::started)?;
    Ok(0)
}

/// `allmend procedure mark|unmark <note>` (R-3.3.102): the session's op as the actor `cli`; a
/// note marked already, or no procedure, writes nothing.
///
/// # Errors
/// Exit 1 for a note no name finds; as the op.
pub fn procedure(
    given: Option<&Path>,
    command: &ProcedureCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let mut session = service.session();
    let (name, marked) = match command {
        ProcedureCommand::Mark { note } => (note, true),
        ProcedureCommand::Unmark { note } => (note, false),
    };
    let note = existing_note(&session, name)?;
    let op = if marked {
        Op::MarkProcedure { note: note.clone() }
    } else {
        Op::UnmarkProcedure { note: note.clone() }
    };
    let (_, change) = crate::commands::apply_as_cli(&mut session, &op)?;
    let v = json!({ "note": note, "procedure": marked, "change": change });
    print(out, json, &v, |v| {
        let note = v["note"].as_str().unwrap_or("");
        if v["procedure"].as_bool() == Some(true) {
            format!("Marked {note} as a procedure\n")
        } else {
            format!("{note} is no longer a procedure\n")
        }
    })?;
    Ok(0)
}

/// [`find_note`], or exit 1 when no note has that name.
fn existing_note(s: &Session, note: &str) -> Result<VaultPath, Failure> {
    find_note(s, note).ok_or_else(|| fail(1, format!("no note is called `{note}`")))
}

/// The note a write goes to: the one `note` names, else a new one at `note` when it is a vault
/// path ending in `.md` (R-3.3.84).
fn note_to_write(s: &Session, note: &str) -> Result<VaultPath, Failure> {
    if let Some(path) = find_note(s, note) {
        return Ok(path);
    }
    let path = VaultPath::new(note.trim())
        .ok()
        .filter(|p| p.as_str().to_ascii_lowercase().ends_with(".md"))
        .ok_or_else(|| {
            fail(
                1,
                format!(
                    "no note is called `{note}`; give a vault path ending in `.md` to create one"
                ),
            )
        })?;
    Ok(path)
}

/// A tool's failure as the CLI says it (R-3.3.53): a rev mismatch names the note's current rev
/// and how to read it again, since the CLI prints no content with an error. Without a rev
/// (`rev_given` false), it is a write to a note that exists.
fn tool_failure(e: ToolError, rev_given: bool) -> Failure {
    if e.code != "rev_mismatch" {
        return e.into();
    }
    let data = e.data.unwrap_or_default();
    let path = data["path"].as_str().unwrap_or("");
    let read_again = format!("`allmend note show {path} --json`");
    let message = match (data["rev"].as_str(), rev_given) {
        (Some(rev), false) => format!(
            "`{path}` exists; to replace its text, pass --if-rev with the rev {read_again} gives (now {rev})"
        ),
        (Some(rev), true) => format!(
            "`{path}` has changed since that rev (now {rev}); read it again with {read_again} and pass its new rev as --if-rev"
        ),
        (None, _) => format!("`{path}` no longer exists; leave out --if-rev to create it"),
    };
    fail(1, message)
}

/// Runs MCP tool `name` with `args` as `actor` on the vault: the very tool an agent calls over
/// MCP (R-3.3.84).
fn tool(service: &VaultService, actor: &Actor, name: &str, args: Value) -> Result<Value, Failure> {
    let rev_given = !args["expected_rev"].is_null();
    service
        .call(name, args, actor, false)
        .map_err(|e| tool_failure(e, rev_given))
}

/// Text from `--file`, or else stdin, as it is: not trimmed, and UTF-8 or refused.
fn text_from(file: Option<&Path>) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    match file {
        Some(f) => {
            bytes = std::fs::read(f)
                .map_err(|e| fail(1, format!("cannot read `{}`: {e}", f.display())))?;
        }
        None => {
            std::io::stdin().read_to_end(&mut bytes)?;
        }
    }
    String::from_utf8(bytes).map_err(|_| fail(1, "the text is not UTF-8"))
}

/// The paths and change ids of an op's result, for `--json` (R-3.3.84).
fn changes(r: &ApplyResult) -> Vec<String> {
    r.changes.iter().map(ToString::to_string).collect()
}

/// The path the last change of `r` wrote: for a rename or move, the note's new path.
fn last_path(s: &Session, r: &ApplyResult) -> Result<Option<VaultPath>, Failure> {
    let Some(id) = &r.change else {
        return Ok(None);
    };
    let record = s
        .vault()
        .history()
        .get(id)
        .map_err(|e| fail(3, e.to_string()))?;
    Ok(record.map(|r| r.path))
}

/// Applies `op` as `actor` (R-3.3.85).
fn apply(s: &mut Session, op: &Op, actor: &Actor) -> Result<ApplyResult, Failure> {
    s.apply_ops(std::slice::from_ref(op), actor)
        .map_err(|e| ToolError::from(e).into())
}

/// The actor `who` names and the note a command acts on: the one `note` names, or with
/// `create`, a new one at that path ([`note_to_write`]).
fn acting_on(
    service: &VaultService,
    who: &AsArgs,
    note: &str,
    create: bool,
) -> Result<(Actor, VaultPath), Failure> {
    let s = service.session();
    let actor = acting(&s, who)?;
    let path = if create {
        note_to_write(&s, note)?
    } else {
        existing_note(&s, note)?
    };
    Ok((actor, path))
}

/// `allmend note …` (R-3.3.69, R-3.3.84, R-3.3.85). Each command has its own arm, so a new
/// one does not compile until it is handled here.
///
/// # Errors
/// As R-3.3.53 says: 1 not found, invalid or a rev mismatch; 4 a taken name or a write that
/// kept conflicting.
#[allow(clippy::too_many_lines)] // one arm per command, each short: split, the map is harder to read
pub fn note(
    given: Option<&Path>,
    command: NoteCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    match command {
        NoteCommand::New {
            title,
            folder,
            template,
        } => {
            // One open for both steps, in the vault's zone: a template's `{{date}}` is the
            // vault's day through the CLI (R-3.1.76, notes-round §3).
            let service = open_in_vault_zone(given)?;
            let template = match template {
                Some(name) => Some(find_template(&service.session(), &name)?),
                None => None,
            };
            let op = Op::CreateNote {
                folder,
                name: title,
                template,
            };
            return create_on(&service, &op, json, out);
        }
        command @ (NoteCommand::Show { at: Some(_), .. }
        | NoteCommand::History { .. }
        | NoteCommand::Restore { .. }
        | NoteCommand::Deleted { .. }) => return crate::versions::note(given, command, json, out),
        NoteCommand::Show {
            note,
            at: None,
            who,
        } => {
            let service = open(given)?;
            let (actor, path) = acting_on(&service, &who, &note, false)?;
            let v = tool(&service, &actor, "read_note", json!({ "path": path }))?;
            print(out, json, &v, |v| {
                v["content"].as_str().unwrap_or("").to_owned()
            })?;
        }
        NoteCommand::Write {
            note,
            file,
            if_rev,
            who,
        } => {
            // The vault first: outside one, say so at once instead of waiting on stdin.
            let service = open(given)?;
            let content = text_from(file.as_deref())?;
            let (actor, path) = acting_on(&service, &who, &note, true)?;
            let args = json!({ "path": path, "content": content, "expected_rev": if_rev });
            let v = tool(&service, &actor, "write_note", args)?;
            written(out, json, &path, v)?;
        }
        NoteCommand::Append {
            note,
            text,
            heading,
            who,
        } => {
            let service = open(given)?;
            let content = match text {
                Some(t) => t,
                None => text_from(None)?,
            };
            let (actor, path) = acting_on(&service, &who, &note, true)?;
            let args = json!({ "path": path, "content": content, "heading": heading });
            let r = tool(&service, &actor, "append_to_note", args)?;
            let rev = r["changes"]
                .as_array()
                .and_then(|c| c.last())
                .map_or(Value::Null, |c| c["rev"].clone());
            written(
                out,
                json,
                &path,
                json!({ "changes": r["changes"], "rev": rev }),
            )?;
        }
        NoteCommand::Edit {
            note,
            replace,
            with,
            if_rev,
            who,
        } => {
            if replace.len() != with.len() {
                return Err(fail(
                    2,
                    "give each --replace <old> its own --with <new>, in the same order",
                ));
            }
            let service = open(given)?;
            let (actor, path) = acting_on(&service, &who, &note, false)?;
            let edits: Vec<Value> = replace
                .iter()
                .zip(&with)
                .map(|(f, r)| json!({ "find": f, "replace": r }))
                .collect();
            let args = json!({ "path": path, "edits": edits, "expected_rev": if_rev });
            let v = tool(&service, &actor, "edit_note", args)?;
            written(out, json, &path, v)?;
        }
        NoteCommand::Rename { note, name, who } => {
            tree_op(given, &note, &who, TreeOp::Rename(name), json, out)?;
        }
        NoteCommand::Move { note, folder, who } => {
            tree_op(given, &note, &who, TreeOp::Move(folder), json, out)?;
        }
        NoteCommand::Delete {
            note,
            redirect,
            who,
        } => {
            tree_op(given, &note, &who, TreeOp::Delete(redirect), json, out)?;
        }
    }
    Ok(0)
}

/// What `allmend note rename|move|delete` does to the note (R-3.3.85).
enum TreeOp {
    /// Rename it in its folder to this name.
    Rename(String),
    /// Move it into this folder.
    Move(String),
    /// Delete it, its links first pointed at the note this names (R-3.3.126).
    Delete(Option<String>),
}

/// `allmend note rename|move|delete` (R-3.3.85): the session's ops the notes tree uses
/// (R-3.10.16, R-3.10.17), so links are rewritten as the app rewrites them.
fn tree_op(
    given: Option<&Path>,
    note: &str,
    who: &AsArgs,
    op: TreeOp,
    json: bool,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let service = open(given)?;
    let (actor, path) = acting_on(&service, who, note, false)?;
    let mut s = service.session();
    match op {
        TreeOp::Rename(name) => {
            let op = Op::RenameNoteAs {
                path: path.clone(),
                name,
            };
            let r = apply(&mut s, &op, &actor)?;
            let to = r.created.clone().unwrap_or_else(|| path.clone());
            moved(out, json, "Renamed", &path, &to, &r)
        }
        TreeOp::Move(folder) => {
            let op = Op::MoveNote {
                path: path.clone(),
                folder,
            };
            let r = apply(&mut s, &op, &actor)?;
            let to = last_path(&s, &r)?.unwrap_or_else(|| path.clone());
            moved(out, json, "Moved", &path, &to, &r)
        }
        TreeOp::Delete(None) => {
            let r = apply(&mut s, &Op::DeleteNote { path: path.clone() }, &actor)?;
            deleted(out, json, &path, &r)
        }
        TreeOp::Delete(Some(kept)) => {
            let kept = existing_note(&s, &kept)?;
            let how = DeleteItem {
                recursive: false,
                redirect_to: Some(kept.as_str()),
            };
            let r = s
                .delete_item(path.as_str(), &how, &actor)
                .map_err(ToolError::from)?;
            deleted(out, json, &path, &r)
        }
    }
}

/// Prints a note write: `--json` gives the tool's result with the note's `path`.
fn written(out: &mut dyn Write, json: bool, path: &VaultPath, mut v: Value) -> Result<(), Failure> {
    v["path"] = json!(path);
    print(out, json, &v, |v| {
        let unchanged = v["changes"].as_array().is_none_or(Vec::is_empty);
        let rev = v["rev"].as_str().unwrap_or("");
        if unchanged {
            format!("Unchanged {path} (rev {rev})\n")
        } else {
            format!("Wrote {path} (rev {rev})\n")
        }
    })
}

/// Prints a rename or move: `--json` gives `from`, `path` and `changes` (the link rewrites and
/// the move, oldest first; `allmend undo` takes each).
fn moved(
    out: &mut dyn Write,
    json: bool,
    verb: &str,
    from: &VaultPath,
    to: &VaultPath,
    r: &ApplyResult,
) -> Result<(), Failure> {
    let v = json!({ "from": from, "path": to, "changes": changes(r) });
    print(out, json, &v, |_| format!("{verb} {from} to {to}\n"))
}

/// Prints a delete: `--json` gives `path`, `change` (the last change, which `allmend undo`
/// takes) and `changes` (every change made, oldest first: a folder's files, a redirect's link
/// rewrites, R-3.3.126).
fn deleted(
    out: &mut dyn Write,
    json: bool,
    path: &VaultPath,
    r: &ApplyResult,
) -> Result<(), Failure> {
    let change = r.change.as_ref().map(ToString::to_string);
    let v = json!({ "path": path, "change": change, "changes": changes(r) });
    print(out, json, &v, |v| {
        let newest_first: Vec<&str> = v["changes"].as_array().map_or_else(Vec::new, |c| {
            c.iter().rev().filter_map(Value::as_str).collect()
        });
        match newest_first.as_slice() {
            [] => format!("Deleted {path}\n"),
            [one] => format!("Deleted {path}; `allmend undo {one}` brings it back\n"),
            many => format!(
                "Deleted {path}; `allmend undo` with each of these, in this order, brings it back: {}\n",
                many.join(" ")
            ),
        }
    })
}

/// Opens the vault and runs `act` on the folder `folder` as the agent `--as` names
/// (R-3.3.126): 1 when it names nothing, or something that is not a folder.
fn on_folder(
    given: Option<&Path>,
    folder: &str,
    who: &AsArgs,
    act: impl FnOnce(&mut Session, &Actor, &VaultPath) -> Result<(), Failure>,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let mut s = service.session();
    let actor = acting(&s, who)?;
    let (kind, at) = s.item_at(folder).map_err(ToolError::from)?;
    if kind != ItemKind::Folder {
        return Err(fail(1, format!("`{at}` is not a folder")));
    }
    act(&mut s, &actor, &at)?;
    Ok(0)
}

/// `allmend folder move` (R-3.3.126): the session's move of a folder (R-3.3.124) to `path`.
///
/// # Errors
/// As R-3.3.53 says: 1 not found, not a folder, or invalid, 4 a taken path or a write that
/// kept conflicting.
pub fn folder_move(
    given: Option<&Path>,
    folder: &str,
    path: &str,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    on_folder(given, folder, who, |s, actor, at| {
        let r = s
            .move_item(at.as_str(), path, actor)
            .map_err(ToolError::from)?;
        let to = r.created.clone().unwrap_or_else(|| at.clone());
        moved(out, json, "Moved", at, &to, &r)
    })
}

/// `allmend folder delete` (R-3.3.126): the session's delete of a folder (R-3.3.125).
///
/// # Errors
/// As R-3.3.53 says: 1 not found, not a folder, or invalid (a folder that holds anything
/// without `--recursive`), 4 a write that kept conflicting.
pub fn folder_delete(
    given: Option<&Path>,
    folder: &str,
    recursive: bool,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    on_folder(given, folder, who, |s, actor, at| {
        let how = DeleteItem {
            recursive,
            redirect_to: None,
        };
        let r = s
            .delete_item(at.as_str(), &how, actor)
            .map_err(ToolError::from)?;
        deleted(out, json, at, &r)
    })
}

fn file_path(path: &str) -> Result<VaultPath, Failure> {
    VaultPath::new(path.trim()).map_err(|e| fail(1, format!("`{path}` is not a vault path: {e}")))
}

/// `allmend file add|rename|move|delete` (R-3.3.86): the notes tree's file ops (R-3.10.25,
/// R-3.10.26) on files that are not notes.
///
/// # Errors
/// As R-3.3.53 says: 1 not found or invalid (a note, a hidden file), 4 a taken name or a write
/// that kept conflicting.
pub fn file(
    given: Option<&Path>,
    command: FileCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let mut s = service.session();
    match command {
        FileCommand::Add { file, folder, who } => {
            let actor = acting(&s, &who)?;
            add_file(&mut s, &file, &folder, &actor, json, out)?;
        }
        FileCommand::Rename { path, name, who } => {
            let actor = acting(&s, &who)?;
            let path = file_path(&path)?;
            let r = apply(
                &mut s,
                &Op::RenameFile {
                    path: path.clone(),
                    name,
                },
                &actor,
            )?;
            let to = r.created.clone().unwrap_or_else(|| path.clone());
            moved(out, json, "Renamed", &path, &to, &r)?;
        }
        FileCommand::Move { path, folder, who } => {
            let actor = acting(&s, &who)?;
            let path = file_path(&path)?;
            let r = apply(
                &mut s,
                &Op::MoveFile {
                    path: path.clone(),
                    folder,
                },
                &actor,
            )?;
            let to = r.created.clone().unwrap_or_else(|| path.clone());
            moved(out, json, "Moved", &path, &to, &r)?;
        }
        FileCommand::Delete { path, who } => {
            let actor = acting(&s, &who)?;
            let path = file_path(&path)?;
            let r = apply(&mut s, &Op::DeleteFile { path: path.clone() }, &actor)?;
            deleted(out, json, &path, &r)?;
        }
    }
    Ok(0)
}

/// `allmend file add <file> [--folder F]` (R-3.3.86): the session's `add_file` (R-3.10.26), at
/// most 32 MiB, refused before the file is read.
fn add_file(
    s: &mut Session,
    file: &Path,
    folder: &str,
    actor: &Actor,
    json: bool,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let (name, bytes) = read_upload(file, "a file")?;
    let added = s
        .add_file(folder, &name, &bytes, actor)
        .map_err(ToolError::from)?;
    let v = json!({ "path": added.path, "link": added.link });
    print(out, json, &v, |v| {
        format!("Added {}\n", v["path"].as_str().unwrap_or(""))
    })
}

/// A refusal of a collaborators write as R-3.3.105's exit codes: 2 in a vault on a sync server
/// (its people are its members), else as any session error.
fn people_failure(e: ApiError) -> Failure {
    if matches!(e.refusal, Some(Refusal::SyncedVault)) {
        return fail(2, e.message);
    }
    ToolError::from(e).into()
}

/// `allmend people [add|rename|remove]` (R-3.3.105): the list is MCP `list_people`'s; the
/// writes change the local-only vault's `.allmend/members.json` as the CLI or `--as`.
///
/// # Errors
/// 2 in a vault on a sync server; 1 for a handle or name the rules refuse, or one not in the
/// list; 4 for a file that kept changing.
pub fn people(
    given: Option<&Path>,
    command: Option<PeopleCommand>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let Some(command) = command else {
        let v = service.call("list_people", json!({}), &Actor::Cli, false)?;
        print(out, json, &v, crate::output::people)?;
        return Ok(0);
    };
    let mut s = service.session();
    let (v, text) = match command {
        PeopleCommand::Add { name, handle, who } => {
            let actor = acting(&s, &who)?;
            let handle = s
                .add_person(&name, handle.as_deref(), &actor)
                .map_err(people_failure)?;
            let text = format!("Added {name}: assign with @{handle}\n");
            (json!({ "handle": handle, "name": name }), text)
        }
        PeopleCommand::Rename { handle, name, who } => {
            let actor = acting(&s, &who)?;
            s.set_person(&handle, &name, &actor)
                .map_err(people_failure)?;
            let text = format!("Renamed @{handle} to {name}\n");
            (json!({ "handle": handle, "name": name }), text)
        }
        PeopleCommand::Remove { handle, who } => {
            let actor = acting(&s, &who)?;
            s.remove_person(&handle, &actor).map_err(people_failure)?;
            let text = format!("Removed @{handle}; tasks assigned to them keep it\n");
            (json!({ "handle": handle }), text)
        }
    };
    print(out, json, &v, |_| text)?;
    Ok(0)
}
