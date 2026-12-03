// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's versions and bulk undo from the command line (R-3.3.101, R-3.10.41, R-3.10.42;
//! docs/proposals/version-history.md step 3): `allmend note history`, `note show --at`, `note
//! restore`, `note deleted` and `allmend undo --since`. Each runs the MCP tool an agent calls
//! (`note_history`, `read_version`, `restore_version`, `deleted_notes`, `undo`), as `cli` or the
//! agent `--as` names, so an agent undoes and restores only its own changes here too.

use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::paths::VaultPath;
use vault_core::session::Session;
use vault_core::vault::ContentHash;
use vault_mcp::VaultService;

use crate::cli::{AsArgs, NoteCommand};
use crate::commands::{Failure, fail, open, print};
use crate::notes::{acting, find_note};

/// The kinds `--actor` takes besides an actor (R-3.10.7's filters).
const KINDS: [&str; 4] = ["people", "agents", "devices", "apps"];

/// The note a history command names: a deleted note's vault path (`.md` optional) when no live
/// note has that path, as `note deleted` prints it; else one `note` names (path, file name or
/// title); else that vault path, for history to look up.
fn history_note(s: &Session, note: &str) -> Result<VaultPath, Failure> {
    let live = find_note(s, note);
    if let Some(p) = live.as_ref().filter(|p| note_names_path(note, p)) {
        return Ok(p.clone());
    }
    if let Some(gone) = deleted_at(s, note) {
        return Ok(gone);
    }
    if let Some(p) = live {
        return Ok(p);
    }
    VaultPath::new(note.trim()).map_err(|_| {
        fail(
            1,
            format!("no note is called `{note}`; give a deleted note's path"),
        )
    })
}

/// Whether `note` is the path of `live` (letter case and `.md` aside).
fn note_names_path(note: &str, live: &VaultPath) -> bool {
    path_forms(note).any(|p| p.case_key() == live.case_key())
}

/// The vault paths `note` may spell: itself, and with `.md` added.
fn path_forms(note: &str) -> impl Iterator<Item = VaultPath> {
    let text = note.trim();
    [text.to_owned(), format!("{text}.md")]
        .into_iter()
        .filter_map(|t| VaultPath::new(&t).ok())
}

/// The path `note` spells when the newest change history has there deleted the note.
fn deleted_at(s: &Session, note: &str) -> Option<VaultPath> {
    path_forms(note).find(|p| {
        s.note_versions(p, Some(1)).is_ok_and(|v| {
            v.groups
                .first()
                .and_then(|g| g.versions.first())
                .is_some_and(|v| v.op == vault_core::history::ChangeOp::Delete)
        })
    })
}

/// The actor and the note of a history command, from one open session.
fn actor_and_note(
    service: &VaultService,
    who: &AsArgs,
    note: &str,
) -> Result<(Actor, VaultPath), Failure> {
    let s = service.session();
    Ok((acting(&s, who)?, history_note(&s, note)?))
}

/// Runs the read tool `name` on the note `note` names, with `args` and its `path`.
fn note_tool(
    given: Option<&Path>,
    who: &AsArgs,
    note: &str,
    name: &str,
    mut args: Value,
) -> Result<Value, Failure> {
    let service = open(given)?;
    let (actor, path) = actor_and_note(&service, who, note)?;
    args["path"] = json!(path);
    Ok(service.call(name, args, &actor, false)?)
}

/// `allmend note history|restore|deleted` and `note show --at` (R-3.3.101).
///
/// # Errors
/// As R-3.3.53 says: 1 not found, invalid, refused or a stale rev; 3 no vault.
pub(crate) fn note(
    given: Option<&Path>,
    command: NoteCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    match command {
        NoteCommand::Show {
            note,
            at: Some(change),
            who,
        } => show_at(given, &note, &change, &who, json, out),
        NoteCommand::History { note, limit, who } => history(given, &note, limit, &who, json, out),
        NoteCommand::Restore {
            note,
            to,
            if_rev,
            who,
        } => restore(given, &note, &to, if_rev, &who, json, out),
        NoteCommand::Deleted { since, who } => deleted(given, since.as_deref(), &who, json, out),
        _ => unreachable!("only the version commands are passed here"),
    }
}

/// `allmend note history <note>` (R-3.3.101): one block per entry, newest first.
fn history(
    given: Option<&Path>,
    note: &str,
    limit: usize,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let v = note_tool(given, who, note, "note_history", json!({ "limit": limit }))?;
    print(out, json, &v, history_text)?;
    Ok(0)
}

fn history_text(v: &Value) -> String {
    let mut text = String::new();
    for group in v["groups"].as_array().into_iter().flatten() {
        let versions = group["versions"].as_array().map_or(0, Vec::len);
        let _ = writeln!(
            text,
            "{}  {} ({versions} change{})",
            group["end"].as_str().unwrap_or(""),
            group["actor"].as_str().unwrap_or(""),
            if versions == 1 { "" } else { "s" },
        );
        for version in group["versions"].as_array().into_iter().flatten() {
            let mut marks = Vec::new();
            if version["current"] == true {
                marks.push("current".to_owned());
            }
            if let Some(r) = version["restores"].as_str() {
                marks.push(format!("restores {r}"));
            }
            if let Some(u) = version["undoes"].as_str() {
                marks.push(format!("undoes {u}"));
            }
            if version["available"] == false {
                marks.push("text no longer kept".to_owned());
            }
            let _ = writeln!(
                text,
                "  {}  {}  {} {}{}",
                version["change"].as_str().unwrap_or(""),
                version["at"].as_str().unwrap_or(""),
                version["op"].as_str().unwrap_or(""),
                version["path"].as_str().unwrap_or(""),
                if marks.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", marks.join(", "))
                },
            );
        }
    }
    if v["more"] == true {
        text.push_str("(older versions: raise --limit)\n");
    }
    text
}

/// `allmend note show <note> --at <change>` (R-3.3.101): the version's text as it was;
/// `--json` gives `change`, `path`, `rev`, `text` and `compare`.
fn show_at(
    given: Option<&Path>,
    note: &str,
    change: &str,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let v = note_tool(
        given,
        who,
        note,
        "read_version",
        json!({ "change": change }),
    )?;
    print(out, json, &v, |v| {
        v["text"].as_str().unwrap_or("").to_owned()
    })?;
    Ok(0)
}

/// `allmend note restore <note> --to <change>` (R-3.3.101): against `--if-rev`, else the rev
/// the note has as the command reads it (none for a deleted note).
fn restore(
    given: Option<&Path>,
    note: &str,
    change: &str,
    if_rev: Option<String>,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let (actor, path, rev) = {
        let s = service.session();
        let actor = acting(&s, who)?;
        let path = history_note(&s, note)?;
        let rev = if_rev.or_else(|| {
            s.note(&path)
                .map(|n| ContentHash::of(n.source().as_bytes()).to_hex())
        });
        (actor, path, rev)
    };
    let v = service.call(
        "restore_version",
        json!({ "path": path, "change": change, "expected_rev": rev }),
        &actor,
        false,
    )?;
    print(out, json, &v, |v| match v["change"].as_str() {
        None => format!("{path} already has that version; nothing written\n"),
        Some(id) => format!(
            "Restored {} to {change} as {id}; `allmend undo {id}` takes it back\n",
            v["created"].as_str().unwrap_or(path.as_str())
        ),
    })?;
    Ok(0)
}

/// `allmend note deleted` (R-3.3.101).
fn deleted(
    given: Option<&Path>,
    since: Option<&str>,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let actor = acting(&service.session(), who)?;
    let v = service.call("deleted_notes", json!({ "since": since }), &actor, false)?;
    print(out, json, &v, |v| {
        let mut text = String::new();
        for n in v["notes"].as_array().into_iter().flatten() {
            let _ = writeln!(
                text,
                "{}  {}  {}  deleted by {}  restore: --to {}",
                n["deleted_at"].as_str().unwrap_or(""),
                n["path"].as_str().unwrap_or(""),
                n["title"].as_str().unwrap_or(""),
                n["actor"].as_str().unwrap_or(""),
                n["change"].as_str().unwrap_or(""),
            );
        }
        if text.is_empty() {
            text.push_str("No notes were deleted within the history's retention.\n");
        }
        text
    })?;
    Ok(0)
}

/// What `allmend undo --since` was given.
pub(crate) struct UndoSinceArgs {
    pub actor: Option<String>,
    pub since: String,
    pub until: Option<String>,
    pub dry_run: bool,
}

/// `allmend undo --actor <actor or kind> --since <time>` (R-3.3.101, R-3.10.42): exit 4 when a
/// run left a change it could have undone (moved on, its text gone, a failed write); a dry
/// run exits 0.
pub(crate) fn undo_since(
    given: Option<&Path>,
    a: &UndoSinceArgs,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    // Usage first (exit 2, or 1 for an `--as` that is no agent), before the vault opens.
    let as_agent = who
        .as_
        .as_deref()
        .map(|t| crate::commands::mcp_actor(t.trim()))
        .transpose()?;
    if a.actor.is_none() && as_agent.is_none() {
        return Err(no_actor());
    }
    let service = open(given)?;
    let actor = acting(&service.session(), who)?;
    let (whose, kind) = match a.actor.as_deref().map(str::trim) {
        Some(k) if KINDS.contains(&k) => (None, Some(k.to_owned())),
        Some(t) => (Some(t.to_owned()), None),
        None if matches!(actor, Actor::Agent(_)) => (Some(actor.to_string()), None),
        None => return Err(no_actor()),
    };
    let v = service.call(
        "undo",
        json!({
            "since": &a.since,
            "until": &a.until,
            "actor": whose,
            "actor_kind": kind,
            "dry_run": a.dry_run,
        }),
        &actor,
        false,
    )?;
    print(out, json, &v, undo_text)?;
    let left = v["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|k| k["reason"] != "already_undone");
    Ok(if left && !a.dry_run { 4 } else { 0 })
}

/// `undo --since` without `--actor` and without an agent `--as` (exit 2, R-3.3.101).
fn no_actor() -> Failure {
    fail(
        2,
        "say whose changes to undo: --actor agent:<name> (or another actor, or people, agents, devices, apps)",
    )
}

fn undo_text(v: &Value) -> String {
    let dry = v["dry_run"] == true;
    let undone = v["undone"].as_array().map_or(&[][..], Vec::as_slice);
    let skipped = v["skipped"].as_array().map_or(&[][..], Vec::as_slice);
    let mut text = format!(
        "{} {} change(s), newest first:\n",
        if dry { "Would undo" } else { "Undid" },
        undone.len()
    );
    for u in undone {
        let _ = writeln!(
            text,
            "  {}  {}  {} {}{}{}",
            u["change"].as_str().unwrap_or(""),
            u["actor"].as_str().unwrap_or(""),
            u["op"].as_str().unwrap_or(""),
            u["path"].as_str().unwrap_or(""),
            if u["merged"] == true {
                " (merged onto later edits)"
            } else {
                ""
            },
            u["undo"]
                .as_str()
                .map_or_else(String::new, |id| format!(" as {id}")),
        );
    }
    if !skipped.is_empty() {
        let _ = writeln!(
            text,
            "{} {} change(s) as they are:",
            if dry { "Would leave" } else { "Left" },
            skipped.len()
        );
        for k in skipped {
            let why = match k["reason"].as_str().unwrap_or("") {
                "moved_on" => "changed since in the same place; undo it by hand",
                "already_undone" => "undone already",
                "unavailable" => "history no longer has its text",
                _ => k["message"].as_str().unwrap_or("failed"),
            };
            let _ = writeln!(
                text,
                "  {}  {}  {}: {why}",
                k["change"].as_str().unwrap_or(""),
                k["actor"].as_str().unwrap_or(""),
                k["path"].as_str().unwrap_or(""),
            );
        }
    }
    if dry {
        let _ = writeln!(
            text,
            "Nothing was written. To undo these, add --until {}",
            v["until"].as_str().unwrap_or("")
        );
    }
    text
}
