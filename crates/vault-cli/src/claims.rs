// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend claim`, `release` and `next` (R-3.3.79): the conditional claim through the same
//! code as MCP's `claim_task` and `release_task`, confirmed by the vault's sync server when it
//! has one (R-3.4.30).

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::ids::TaskId;
use vault_core::ops::{ClaimRefusal, Claimant};
use vault_core::session::{ClaimResult, Session};
use vault_mcp::{Confirm, ToolError, VaultService};

use crate::cli::ClaimArgs;
use crate::commands::{Failure, fail, find_root, open, print};

/// How many tasks `next --claim` tries when others keep taking them first.
const NEXT_ATTEMPTS: usize = 10;

/// The actor and claimant `--as` names: `agent:<name>` is that agent (its mode from the
/// vault's config), any other handle a person; none, a person without a handle (R-3.3.79).
fn who(
    s: &Session,
    as_: Option<&str>,
    instance: Option<&str>,
) -> Result<(Actor, Claimant), Failure> {
    let given = instance;
    let instance = instance.map_or_else(|| new_instance(s), str::to_owned);
    match as_.map(str::trim) {
        Some(h) if h.starts_with("agent:") => {
            let actor: Actor = h
                .parse()
                .map_err(|e: vault_core::history::ActorError| fail(2, e.to_string()))?;
            // An agent's use is its presence on this device, as for the note commands (R-3.3.87).
            if let Actor::Agent(name) = &actor {
                crate::notes::note_presence(s, name, given);
            }
            let claimant = s.claimant(&actor, None, Some(&instance));
            Ok((actor, claimant))
        }
        Some(h) if !h.is_empty() && !h.contains(char::is_whitespace) => {
            Ok((Actor::Cli, s.claimant(&Actor::Cli, Some(h), None)))
        }
        Some(h) => Err(fail(
            2,
            format!("`{h}` is not a handle (agent:<name>, or a person's handle)"),
        )),
        None => Ok((Actor::Cli, s.claimant(&Actor::Cli, None, None))),
    }
}

/// One instance per run (R-3.3.79): `cli-` and 16 random hex digits.
fn new_instance(s: &Session) -> String {
    format!("cli-{:016x}", s.vault().id_gen().next_u64())
}

fn task_id(id: &str) -> Result<TaskId, Failure> {
    TaskId::parse(id.trim().trim_start_matches('@')).map_err(|e| fail(1, e.to_string()))
}

/// The service and, when `confirm`, how its claims are confirmed (else locally: a command
/// that claims nothing needs no server). The vault is opened once, for both.
fn service(given: Option<&Path>, confirm: bool) -> Result<(VaultService, Confirm), Failure> {
    let root = find_root(given)?;
    let service = open(Some(&root))?;
    let confirm = if confirm {
        crate::remote::claim_confirm(&root, service.session().vault())?
    } else {
        Confirm::None
    };
    Ok((service, confirm))
}

fn claimed_text(v: &Value) -> String {
    let id = v["id"].as_str().unwrap_or("");
    let title = v["title"].as_str().unwrap_or("");
    if v["already"].as_bool() == Some(true) {
        format!("Already yours: {id} {title}\n")
    } else {
        format!(
            "Claimed {id} {title} ({}:{})\n",
            v["path"].as_str().unwrap_or(""),
            v["line"]
        )
    }
}

/// What `claim` and `release` do with their task: the session, the task's id, who, as which
/// actor, and how the server confirms it.
type TaskStep<'a> =
    dyn Fn(&mut Session, &TaskId, &Claimant, &Actor, &Confirm) -> Result<Value, ToolError> + 'a;

/// Runs `step` on the vault and task `args` name, as `--as` says.
fn on_task(given: Option<&Path>, args: &ClaimArgs, step: &TaskStep<'_>) -> Result<Value, Failure> {
    let (service, confirm) = service(given, true)?;
    let mut s = service.session();
    let (actor, claimant) = who(&s, args.as_.as_deref(), args.instance.as_deref())?;
    let id = task_id(&args.id)?;
    Ok(step(&mut s, &id, &claimant, &actor, &confirm)?)
}

/// `allmend claim <id>` (R-3.3.79).
///
/// # Errors
/// Exit 7 when refused, 6 when the server cannot confirm it, as R-3.3.53 says.
pub fn claim(
    given: Option<&Path>,
    args: &ClaimArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let v = on_task(given, args, &|s, id, claimant, actor, confirm| {
        let r = vault_mcp::claim(s, id, claimant, args.force, actor, confirm)?;
        vault_mcp::claim_json(s, &r)
    })?;
    print(out, json, &v, claimed_text)?;
    Ok(0)
}

/// `allmend release <id>` (R-3.3.79).
///
/// # Errors
/// As [`claim`].
pub fn release(
    given: Option<&Path>,
    args: &ClaimArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let v = on_task(given, args, &|s, id, releaser, actor, confirm| {
        vault_mcp::release_json(&vault_mcp::release(s, id, releaser, actor, confirm)?)
    })?;
    let text = |v: &Value| {
        let held: Vec<&str> = v["held_by"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        match (v["released"].as_bool(), held.is_empty()) {
            (Some(true), true) => "Released\n".to_owned(),
            (Some(true), false) => format!("Released (was held by {})\n", held.join(", ")),
            _ => "Nothing to release: nobody holds it\n".to_owned(),
        }
    };
    print(out, json, &v, text)?;
    Ok(0)
}

/// `allmend next --for <assignee> [--claim]` (R-3.3.79): the next task, `null` (and "Nothing
/// to do") when there is none; with `--claim`, claimed, trying the next one when another
/// claimant takes it first.
///
/// # Errors
/// As [`claim`].
pub fn next(
    given: Option<&Path>,
    for_: &str,
    take: bool,
    instance: Option<&str>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let (service, confirm) = service(given, take)?;
    let mut s = service.session();
    let (actor, claimant) = who(&s, Some(for_), instance)?;
    let handle = claimant
        .by
        .clone()
        .ok_or_else(|| fail(2, "--for needs a handle"))?;
    let none = |out: &mut dyn Write| -> Result<u8, Failure> {
        let v = json!({ "task": null, "claimed": false });
        print(out, json, &v, |_| format!("Nothing to do for {handle}\n"))?;
        Ok(0)
    };
    for _ in 0..NEXT_ATTEMPTS {
        s.refresh().map_err(|e| Failure::from(ToolError::from(e)))?;
        let Some(at) = s.next_task(&handle, &claimant) else {
            return none(out);
        };
        let task = &s
            .note(&at.path)
            .ok_or_else(|| fail(1, "the note is gone"))?
            .tasks[at.index];
        let brief = json!({
            "id": task.id(),
            "title": task.title,
            "path": at.path,
            "line": task.location.line,
        });
        if !take {
            let v = json!({ "task": brief, "claimed": false });
            print(out, json, &v, |v| {
                format!(
                    "{} {} ({}:{})\n",
                    v["task"]["id"].as_str().unwrap_or("(no id)"),
                    v["task"]["title"].as_str().unwrap_or(""),
                    v["task"]["path"].as_str().unwrap_or(""),
                    v["task"]["line"]
                )
            })?;
            return Ok(0);
        }
        // A task without an `@id` is claimed where it is: the claim gives it its `@id` in
        // the same compare-and-swap (R-3.3.79), so a refused or unconfirmed claim writes
        // nothing (R-3.4.30).
        // Without an `@id` it is claimed only while its place still has its line once the
        // server's version is pulled; else it was moved or changed: decide again.
        let r = match task.id() {
            Some(id) => vault_mcp::claim(&mut s, &id, &claimant, false, &actor, &confirm)?,
            None => match vault_mcp::claim_at(&mut s, &at, &claimant, false, &actor, &confirm)? {
                Some(r) => r,
                None => continue,
            },
        };
        match r {
            r @ (ClaimResult::Claimed { .. } | ClaimResult::Already { .. }) => {
                let v = vault_mcp::claim_json(&s, &r)?;
                // The task as claimed: its `@id` now, given by the claim when it had none.
                let mut brief = brief;
                brief["id"] = v["id"].clone();
                let v = json!({ "task": brief, "claimed": true, "claim": v });
                print(out, json, &v, |v| claimed_text(&v["claim"]))?;
                return Ok(0);
            }
            // The server can't confirm a claim that changes nothing in the file (R-3.4.30);
            // nobody holds the task, so the next look would offer it again: refused, as
            // `claim` is (exit 7).
            ClaimResult::Refused(r @ ClaimRefusal::Unconfirmable) => {
                return Err(vault_mcp::refused(&r).into());
            }
            // Someone took it first: the next one.
            ClaimResult::Refused(_) => {}
        }
    }
    Err(fail(
        4,
        format!("other claimants kept taking the next tasks first ({NEXT_ATTEMPTS} tries)"),
    ))
}
