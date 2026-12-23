// SPDX-License-Identifier: AGPL-3.0-or-later
//! What each command does (R-3.3.53 to R-3.3.60).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use vault_core::history::Actor;
use vault_core::lint::{self, Severity};
use vault_core::model::KnownKey;
use vault_core::ops::OpError;
use vault_core::ops::{ClaimRefusal, NoteSet};
use vault_core::paths::VaultPath;
use vault_core::project::ProjectStatus;
use vault_core::session::api::{ApplyResult, Op};
use vault_core::session::{ApiError, MAX_ATTACHMENT_BYTES, Session};
use vault_core::vault::{NativeFs, UndoOutcome, Vault, VaultConfig, VaultEnv, VaultError};
use vault_mcp::{McpServer, ToolError, VaultService};

use crate::cli::{
    Args, AsArgs, Command, EditArgs, FolderCommand, HistoryCommand, ProjectCommand,
    TemplatesCommand,
};
use crate::output;
use crate::remote;

/// A command that did not succeed: the message for stderr and the exit code.
#[derive(Debug)]
pub struct Failure {
    /// What went wrong.
    pub message: String,
    /// The exit code (R-3.3.53).
    pub exit: u8,
}

pub(crate) fn fail(exit: u8, message: impl Into<String>) -> Failure {
    Failure {
        message: message.into(),
        exit,
    }
}

impl From<ToolError> for Failure {
    fn from(e: ToolError) -> Self {
        let exit = match e.code {
            "conflict" | "partial_write" => 4,
            // R-3.3.53, R-3.3.79: a refused claim, and a server that cannot confirm one.
            "claim_refused" => 7,
            "offline" | "sync_error" => crate::remote::EXIT_SERVER,
            "vault_error" => 3,
            // `agent_sign_in` among them: the agent's own sign-in needs renewing, 1 as `allmend
            // sync` exits for it (R-3.4.36).
            _ => 1,
        };
        fail(exit, e.message)
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        fail(1, e.to_string())
    }
}

/// A session error as the exit codes of R-3.3.53: a conflict that kept conflicting is 4, not
/// found or invalid 1, and only a vault that cannot be read 3.
pub(crate) fn api_failure(e: ApiError) -> Failure {
    ToolError::from(e).into()
}

fn vault_failure(e: &VaultError) -> Failure {
    fail(3, e.to_string())
}

/// The vault folder (R-3.3.54): `--vault`, else the nearest folder at or above the current one
/// with a `.allmend/` folder.
pub(crate) fn find_root(given: Option<&Path>) -> Result<PathBuf, Failure> {
    if let Some(p) = given {
        return Ok(p.to_path_buf());
    }
    let cwd = std::env::current_dir()?;
    cwd.ancestors()
        .find(|d| d.join(vault_core::vault::VAULT_DIR).is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            fail(
                3,
                "no vault here or in any folder above; pass --vault <path> or run `allmend init`",
            )
        })
}

fn env() -> Result<VaultEnv, Failure> {
    VaultEnv::system().map_err(|e| vault_failure(&e))
}

/// The environment variable that states the model when `--model` doesn't (R-3.3.113).
pub(crate) const MODEL_VAR: &str = "ALLMEND_MODEL";

thread_local! {
    /// The model this run states ([`stated_model`]), recorded on its agent writes.
    static MODEL: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The model a run states (R-3.3.113): `--model`, else `ALLMEND_MODEL` (an empty variable is
/// unset), trimmed as history records it.
///
/// # Errors
/// Exit code 2: `--model` is empty.
pub(crate) fn stated_model(
    flag: Option<&str>,
    var: Option<&str>,
) -> Result<Option<String>, Failure> {
    match flag {
        Some(m) => vault_core::history::AgentDetails::model_text(m)
            .map(Some)
            .map_err(|e| fail(2, format!("--model: {e}"))),
        None => Ok(var.and_then(vault_core::history::AgentDetails::part)),
    }
}

/// The model this run states.
fn run_model() -> Option<String> {
    MODEL.with(|m| m.borrow().clone())
}

/// The vault in the folder `root` as this computer's user account writes it: with the device
/// the desktop app made for the account, if it has (R-3.3.115), on this computer (R-3.3.116,
/// R-3.1.86). The CLI never makes a device, so a CLI in a sandbox without the account's data
/// folder judges no other device.
pub(crate) fn native_fs(root: impl Into<std::path::PathBuf>) -> NativeFs {
    use vault_core::vault::device;
    NativeFs::new(root)
        .with_device(device::user_device().as_ref())
        .with_computer(Some(device::this_computer()))
}

fn open_vault(given: Option<&Path>) -> Result<Vault, Failure> {
    let root = find_root(given)?;
    let vault = Vault::open(Arc::new(native_fs(root)), env()?).map_err(|e| vault_failure(&e))?;
    warn_compaction(&vault);
    // Recorded on the writes the run makes as an agent (R-3.3.113).
    vault.set_agent_details(run_model().map(|model| vault_core::history::AgentDetails {
        model: Some(model),
        ..vault_core::history::AgentDetails::default()
    }));
    Ok(vault)
}

/// The vault for a command: its times read and given in the system's zone (R-3.1.62).
pub(crate) fn open(given: Option<&Path>) -> Result<VaultService, Failure> {
    Ok(VaultService::from_session(
        session(given)?.with_zone(jiff::tz::TimeZone::system()),
    ))
}

/// The vault for a command whose "today" is the vault's, not the system's: its clock read in the
/// vault's `timezone` (UTC if unknown), as the daily note and a template's `{{date}}` take it
/// through the CLI (R-3.3.98, notes-round §3).
pub(crate) fn open_in_vault_zone(given: Option<&Path>) -> Result<VaultService, Failure> {
    Ok(VaultService::from_session(session(given)?))
}

/// The vault's session with what every command shares: the search index stems in the
/// system's language (R-3.2.29).
pub(crate) fn session(given: Option<&Path>) -> Result<Session, Failure> {
    let vault = open_vault(given)?;
    let name = vault.config().name.clone();
    Ok(Session::from_vault(&name, vault).with_search_locale(&system_locale()))
}

/// The system's language for the search index's stemmer (R-3.2.29): `LC_ALL`, `LC_MESSAGES`
/// or `LANG` (`de_CH.UTF-8`), the first set and not `C` or `POSIX`; else the core's default.
pub(crate) fn system_locale() -> String {
    locale_from(|k| std::env::var(k).ok())
}

fn locale_from(var: impl Fn(&str) -> Option<String>) -> String {
    first_locale_var(var, |v| v != "C" && v != "POSIX" && !v.starts_with("C."))
        .unwrap_or_else(|| vault_core::session::SEARCH_DEFAULT_LOCALE.to_owned())
}

/// The first of `LC_ALL`, `LC_MESSAGES` and `LANG` (in that order) that `var` gives, is not
/// empty (or only blanks) and passes `keep`: the one walk of the system's locale variables
/// (R-3.2.29, R-3.3.3).
fn first_locale_var(
    var: impl Fn(&str) -> Option<String>,
    keep: impl Fn(&str) -> bool,
) -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(var)
        .find(|v| !v.trim().is_empty() && keep(v))
}

/// `allmend index status|rebuild|update` (R-3.3.76, R-3.2.48).
fn index(
    given: Option<&Path>,
    command: &crate::cli::IndexCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let session = session(given)?;
    let status = match command {
        crate::cli::IndexCommand::Status => {
            // A one-shot command: the PDFs written too recently for a settled stamp are hashed
            // here, so the counts are exact (the app's polled status never reads a file).
            session.pdf_hash_unknown().map_err(|e| fail(1, e.message))?;
            session.search_index_status(None)
        }
        crate::cli::IndexCommand::Rebuild { pdfs } => {
            if *pdfs {
                session.read_pdfs_again().map_err(|e| fail(1, e.message))?;
            }
            session.rebuild_search_index(None)
        }
        crate::cli::IndexCommand::Update { retry } => {
            return index_update(&session, *retry, json, out);
        }
    }
    .map_err(|e| fail(1, e.message))?;
    let value = serde_json::to_value(&status).unwrap_or_default();
    print(out, json, &value, output::index_status)?;
    Ok(0)
}

/// `allmend index update [--retry]` (R-3.2.48): passes over the vault's PDFs in the foreground
/// until nothing is left to read, the progress on standard error; then the status. Exit code 1
/// when the helper (this binary) can't be started.
fn index_update(
    session: &Session,
    retry: bool,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let helper = vault_core::pdf::runner::Helper::allmend(std::env::current_exe()?);
    update_with(session, &helper, retry, json, out)
}

/// [`index_update`] with `helper` as the PDF helper.
fn update_with(
    session: &Session,
    helper: &vault_core::pdf::runner::Helper,
    retry: bool,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    use std::sync::atomic::AtomicBool;
    use vault_core::pdf::Limits;
    use vault_core::session::{PassEnd, Reported, run_pdf_pass};

    let with = |f: &mut dyn FnMut(&Session)| f(session);
    let stop = AtomicBool::new(false);
    let mut reported = Reported::default();
    let mut retry = retry;
    let progress = |s: &Session| {
        if let Ok(st) = s.search_index_status(None) {
            let _ = writeln!(
                std::io::stderr(),
                "Reading PDFs: {} of {}",
                st.pdfs.read,
                st.pdfs.total
            );
        }
    };
    // At most as many passes as it takes; a file that keeps running out of time resumes each
    // pass until read, so the loop ends.
    loop {
        let end = run_pdf_pass(
            &with,
            helper,
            &Limits::default(),
            &stop,
            retry,
            &mut reported,
        )
        .map_err(|e| fail(1, e.message))?;
        retry = false;
        progress(session);
        match end {
            PassEnd::Worked => {}
            PassEnd::Idle | PassEnd::Stopped => break,
            PassEnd::NoHelper(e) => {
                return Err(fail(1, format!("the PDF helper could not be started: {e}")));
            }
        }
    }
    let status = session
        .search_index_status(None)
        .map_err(|e| fail(1, e.message))?;
    let value = serde_json::to_value(&status).unwrap_or_default();
    print(out, json, &value, output::index_status)?;
    Ok(0)
}

/// `allmend __extract-pdf` (R-3.2.48): the helper. Reads the PDF from standard input and writes
/// its pages from `start` to standard output, one JSON line each; ends itself over `memory`
/// bytes (during a page by its watchdog, after a page with that page skipped for `memory`). It
/// needs no vault, writes no file and opens no connection.
fn extract_pdf(start: u32, memory: Option<u64>, out: &mut dyn Write) -> Result<u8, Failure> {
    use vault_core::pdf::helper::{Served, over_memory, serve, watch_memory};
    use vault_core::pdf::protocol::EXIT_MEMORY;
    if let Some(limit) = memory {
        watch_memory(limit);
    }
    let mut input = Vec::new();
    std::io::Read::read_to_end(&mut std::io::stdin(), &mut input)?;
    let over = || memory.is_some_and(over_memory);
    Ok(match serve(&input, start, out, &over)? {
        Served::Ended => 0,
        Served::OverMemory => u8::try_from(EXIT_MEMORY).unwrap_or(u8::MAX),
    })
}

/// Reports a history compaction or a case-rename recovery that failed while the vault opened,
/// which never stops the command (R-3.3.12, R-3.3.5, E9).
pub(crate) fn warn_compaction(vault: &Vault) {
    for warning in vault.open_warnings() {
        tracing::warn!("{warning}");
    }
}

pub(crate) fn print(
    out: &mut dyn Write,
    json: bool,
    value: &Value,
    text: impl FnOnce(&Value) -> String,
) -> Result<(), Failure> {
    if json {
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(value).unwrap_or_default()
        )?;
    } else {
        write!(out, "{}", text(value))?;
    }
    Ok(())
}

/// `allmend help [topic…]`: the full guide for `agents` (R-3.3.73), else the help of the
/// command named (all commands when none is). Needs no vault.
fn help(topic: &[String], out: &mut dyn Write) -> Result<u8, Failure> {
    if topic == ["agents"] {
        write!(out, "{}", vault_mcp::full_guide())?;
        return Ok(0);
    }
    let mut cmd = <Args as clap::CommandFactory>::command();
    // Built first, so each subcommand carries its full name (`allmend project new`) and the
    // global options, as `<command> --help` shows them.
    cmd.build();
    for word in topic {
        cmd = cmd.find_subcommand(word).cloned().ok_or_else(|| {
            fail(
                2,
                format!(
                    "no help for `{}`; try `allmend help agents` or `allmend --help`",
                    topic.join(" ")
                ),
            )
        })?;
    }
    write!(out, "{}", cmd.render_long_help())?;
    Ok(0)
}

/// Runs a command and returns its exit code.
///
/// # Errors
/// A [`Failure`] with its message and exit code.
#[allow(clippy::too_many_lines)] // one arm per command, each a call: split, the map is harder to read
pub fn run(args: Args, out: &mut dyn Write) -> Result<u8, Failure> {
    let model = stated_model(
        args.model.as_deref(),
        std::env::var(MODEL_VAR).ok().as_deref(),
    )?;
    MODEL.with(|m| m.borrow_mut().clone_from(&model));
    let json = args.json;
    let given = args.vault.as_deref();
    let mut tool = |name: &str, a: Value, text: fn(&Value) -> String| -> Result<u8, Failure> {
        let v = open(given)?.call(name, a, &Actor::Cli, false)?;
        print(out, json, &v, text)?;
        Ok(0)
    };
    match args.command {
        Command::Init {
            path,
            name,
            timezone,
            git,
            dry_run,
            locale,
            no_templates,
        } => init(
            given,
            path,
            name,
            &timezone,
            (git, dry_run),
            (!no_templates)
                .then(|| starter_locale(locale.as_deref()))
                .as_deref(),
            json,
            out,
        ),
        Command::MergeDriver {
            base,
            ours,
            theirs,
            path,
        } => Ok(crate::git::merge_driver(&base, &ours, &theirs, &path)),
        Command::Add { gui: true, .. } => crate::gui::open_capture(),
        Command::Add {
            text, locale, who, ..
        } => call_as(
            given,
            &who,
            "capture",
            json!({ "text": text.join(" "), "locale": locale }),
            json,
            out,
            output::added,
        ),
        Command::Ls { query, sort, limit } => tool(
            "query_tasks",
            json!({ "query": query.join(" "), "sort": sort, "limit": limit }),
            output::tasks,
        ),
        Command::Show { id } => tool("get_task", json!({ "id": id }), output::task),
        Command::Done {
            id,
            date,
            outcome,
            option,
            force,
            who,
        } => done(
            given,
            &who,
            json!({ "id": id, "date": date, "outcome": outcome, "option": option, "force": force }),
            json,
            out,
        ),
        Command::Comment {
            id,
            text,
            edit,
            delete,
            expected,
            who,
        } => {
            // `show` numbers comments from 1; the tools take their index from 0 (R-3.3.123).
            let index = |n: usize| {
                n.checked_sub(1)
                    .ok_or_else(|| fail(1, "comments are numbered from 1, as `show` lists them"))
            };
            let (name, a) = match (edit, delete) {
                (_, Some(n)) => (
                    "delete_comment",
                    json!({ "id": id, "index": index(n)?, "expected": expected }),
                ),
                (Some(n), None) => (
                    "edit_comment",
                    json!({ "id": id, "index": index(n)?, "text": text.join(" "), "expected": expected }),
                ),
                (None, None) if expected.is_some() => {
                    return Err(fail(1, "--expected goes with --edit or --delete"));
                }
                (None, None) => ("add_comment", json!({ "id": id, "text": text.join(" ") })),
            };
            call_as(given, &who, name, a, json, out, output::commented)
        }
        Command::Edit(edit) => edit_task(given, *edit, json, out),
        Command::Context(c) => tool(
            "get_task_context",
            json!({
                "id": c.id,
                "exclude": c.exclude,
                "include": (!c.include.is_empty()).then_some(c.include),
            }),
            output::context,
        ),
        Command::Claim(a) => crate::claims::claim(given, &a, json, out),
        Command::Release(a) => crate::claims::release(given, &a, json, out),
        Command::Next {
            for_,
            claim,
            instance,
        } => crate::claims::next(given, &for_, claim, instance.as_deref(), json, out),
        Command::Search { text, kind, limit } => tool(
            "search",
            json!({ "query": text.join(" "), "kind": kind, "limit": limit }),
            output::hits,
        ),
        Command::Index { command } => index(given, &command, json, out),
        Command::ExtractPdf { start, memory } => extract_pdf(start, memory, out),
        Command::Daily { date } => daily(given, date.as_deref(), json, out),
        Command::Templates { command: None } => crate::notes::templates(given, json, out),
        Command::Templates {
            command: Some(TemplatesCommand::AddStarter { locale }),
        } => crate::notes::add_starter(given, locale.as_deref(), json, out),
        Command::Stats {
            kind,
            days,
            project,
            actor,
            tag,
            all_work,
            by,
            limit,
            cursor,
            months,
        } => {
            let args = json!({
                "kind": kind, "days": days, "project": project, "actor": actor,
                "tag": tag, "same_work": !all_work, "by": by,
                "limit": limit, "cursor": cursor, "months": months,
            });
            match kind {
                Some(_) => tool("vault_stats", args, crate::insights::stats_text),
                None => crate::insights::summary(given, &args, json, out),
            }
        }
        Command::Graph {
            centre,
            depth,
            max_nodes,
            tasks,
            folder,
            tag,
        } => tool(
            "get_graph",
            json!({
                "centre": centre, "depth": depth, "max_nodes": max_nodes,
                "tasks": tasks, "folder": folder, "tag": tag,
            }),
            crate::insights::graph_text,
        ),

        Command::Procedures { project } => tool(
            "list_procedures",
            json!({ "project": project }),
            output::procedures,
        ),
        Command::People { command } => crate::notes::people(given, command, json, out),
        Command::Run { run, who } => crate::notes::run(given, &run, &who, json, out),
        Command::Procedure { command } => crate::notes::procedure(given, &command, json, out),
        Command::Lint { fix } => lint_cmd(given, fix, json, out),
        Command::Attach {
            file,
            note,
            task,
            heading,
        } => match (note, task) {
            (_, Some(task)) => attach_to_task(given, &file, &task, json, out),
            (Some(note), None) => attach(given, &file, &note, heading.as_deref(), json, out),
            // clap requires one of them.
            (None, None) => Err(fail(2, "give --note or --task")),
        },
        // The MCP tool's output, so `--json` is `attachments` as R-3.3.49 has it (R-3.3.68).
        Command::Attachments { note } => tool(
            "list_attachments",
            json!({ "note": note }),
            output::attachments,
        ),
        Command::Mcp {
            read_only,
            instance,
            actor,
        } => mcp(given, read_only, instance, actor.as_deref()),
        Command::Help { topic } => help(&topic, out),
        Command::Check { code } => crate::check::check(given, &code, json, out),
        Command::Project { command } => project(given, command, json, out),
        Command::Note { command } => crate::notes::note(given, command, json, out),
        Command::File { command } => crate::notes::file(given, command, json, out),
        Command::Folder {
            command: FolderCommand::New { path },
        } => create(given, &Op::CreateFolder { path }, json, out),
        Command::Folder {
            command: FolderCommand::Move { folder, path, who },
        } => crate::notes::folder_move(given, &folder, &path, &who, json, out),
        Command::Folder {
            command:
                FolderCommand::Delete {
                    folder,
                    recursive,
                    who,
                },
        } => crate::notes::folder_delete(given, &folder, recursive, &who, json, out),
        command @ Command::History { .. } => history(command, given, json, out),
        Command::Undo {
            change: Some(change),
            who,
            ..
        } => undo(given, &change, &who, json, out),
        Command::Undo {
            change: None,
            actor,
            since,
            until,
            dry_run,
            who,
        } => {
            // clap asks for `--since` without a change id.
            let since = since.ok_or_else(|| fail(2, "give a change id or --since <time>"))?;
            let a = crate::versions::UndoSinceArgs {
                actor,
                since,
                until,
                dry_run,
            };
            crate::versions::undo_since(given, &a, &who, json, out)
        }
        command @ (Command::Login { .. }
        | Command::Clone { .. }
        | Command::Remote { .. }
        | Command::Sync
        | Command::Watch { .. }
        | Command::Token { .. }) => remote::run(command, given, json, out),
    }
}

/// `allmend edit` (R-3.3.57, R-3.3.90), as the actor `--as` names (R-3.3.92).
fn edit_task(
    given: Option<&Path>,
    mut edit: EditArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let who = std::mem::take(&mut edit.who);
    // The arguments are checked before the vault is opened: a usage error is exit 2
    // anywhere, inside a vault or not.
    let (a, list) = edit_args(edit)?;
    let service = open(given)?;
    let actor = crate::notes::acting(&service.session(), &who)?;
    let a = match list {
        Some(list) => with_list(&service, a, &list)?,
        None => a,
    };
    let v = service.call("update_task", a, &actor, false)?;
    print(out, json, &v, output::updated)?;
    Ok(0)
}

/// `name` called with `a` as the actor `who` names (`add`, `done`; R-3.3.92), printed with
/// `text`: `--as agent:<name>` is that agent, noted as its presence on this device; none, `cli`.
fn call_as(
    given: Option<&Path>,
    who: &AsArgs,
    name: &str,
    a: Value,
    json: bool,
    out: &mut dyn Write,
    text: fn(&Value) -> String,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let actor = crate::notes::acting(&service.session(), who)?;
    let v = service.call(name, a, &actor, false)?;
    print(out, json, &v, text)?;
    Ok(0)
}

/// `allmend done` (R-3.3.79): `complete_task` as the actor `who` names. An agent's completion
/// of a task it has not claimed is refused (exit 7) with the command that claims it.
fn done(
    given: Option<&Path>,
    who: &AsArgs,
    a: Value,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let actor = crate::notes::acting(&service.session(), who)?;
    let id = a["id"].as_str().unwrap_or("<id>").to_owned();
    let v = service
        .call("complete_task", a, &actor, false)
        .map_err(|e| claim_first(e, &id, &actor))?;
    print(out, json, &v, output::done)?;
    Ok(0)
}

/// A `not_claimed` refusal with how to claim the task (R-3.3.79): nobody holds it, so claim
/// it first; someone else does, so claim it once they release it. Any other error as it is.
fn claim_first(e: ToolError, id: &str, actor: &Actor) -> Failure {
    let refusal = e
        .data
        .clone()
        .and_then(|d| serde_json::from_value::<ClaimRefusal>(d).ok());
    let Some(refusal @ ClaimRefusal::NotClaimed { .. }) = refusal else {
        return e.into();
    };
    let command = format!("allmend claim {id} --as {actor}");
    let hint = match &refusal {
        ClaimRefusal::NotClaimed { hold: None } => format!("claim it first ({command})"),
        _ => format!("claim it once it is released ({command})"),
    };
    let mut failure = Failure::from(e);
    failure.message = format!("{refusal}; {hint}");
    failure
}

/// `allmend edit` with no change (R-3.3.57).
const NOTHING_TO_EDIT: &str = "nothing to change: give --title, --due, --start, --p, --project, --set, --unset, --blocked-by, --unblock, --context, --uncontext or --context-text";

/// `allmend mcp` (R-3.3.40): the MCP server on stdio.
fn mcp(
    given: Option<&Path>,
    read_only: bool,
    instance: Option<String>,
    actor: Option<&str>,
) -> Result<u8, Failure> {
    let actor = actor.map(mcp_actor).transpose()?;
    // An agent's times are read in the vault's timezone, as on the server (R-3.1.62).
    let session = session(given)?;
    // One instance per run unless named (R-3.3.79); claims confirmed by the vault's sync
    // server when it has one (R-3.4.30).
    let instance =
        instance.unwrap_or_else(|| format!("mcp-{:016x}", session.vault().id_gen().next_u64()));
    let confirm = crate::remote::claim_confirm(&find_root(given)?, session.vault())?;
    let s = VaultService::from_session(session)
        .with_instance(instance)
        .with_confirm(confirm);
    // The vault's PDFs are read in the background while the server runs (R-3.2.48).
    let _scanner = std::env::current_exe().ok().map(|exe| {
        let handle = s.handle();
        let with: std::sync::Arc<vault_core::session::WithSession> =
            std::sync::Arc::new(move |f: &mut dyn FnMut(&Session)| {
                f(&handle
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner));
            });
        vault_core::session::PdfScanner::start(
            with,
            vault_core::pdf::runner::Helper::allmend(exe),
            vault_core::pdf::Limits::default(),
        )
    });
    let runtime = tokio::runtime::Runtime::new()?;
    runtime
        .block_on(vault_mcp::serve_stdio(
            McpServer::stdio(s, read_only, actor).with_model(run_model()),
        ))
        .map_err(|e| fail(1, e.to_string()))?;
    Ok(0)
}

/// `allmend mcp --as`'s actor (R-3.3.82): `agent:<name>` as R-3.3.8 writes it; anything else
/// is refused with exit code 1, since what speaks MCP to the server is an agent.
pub(crate) fn mcp_actor(text: &str) -> Result<Actor, Failure> {
    match text.parse::<Actor>() {
        Ok(actor @ Actor::Agent(_)) => Ok(actor),
        Ok(other) => Err(fail(
            1,
            format!("--as takes an agent, `agent:<name>`, not `{other}`"),
        )),
        Err(e) => Err(fail(1, e.to_string())),
    }
}

/// `update_task`'s arguments for `edit` (R-3.3.57), or exit code 2 when it changes nothing.
fn edit_args(edit: EditArgs) -> Result<(Value, Option<ListChange>), Failure> {
    let EditArgs {
        id,
        title,
        due,
        start,
        p,
        status,
        project,
        set,
        unset,
        blocked_by,
        unblock,
        context,
        uncontext,
        context_text,
        who: _,
    } = edit;
    let named = [
        ("due", due),
        ("start", start),
        ("p", p),
        ("status", status),
        ("project", project),
    ];
    // Blockers change only through `--blocked-by` and `--unblock`, whose ids are checked, never
    // `--set` or `--unset` (R-3.3.78, review question vault-mcp#5; assumed 2026-11-29, not
    // confirmed): exit code 1, as `update_task`'s `invalid_input` is.
    let blocker = KnownKey::BlockedBy.as_str();
    let key = |s: &String| s.split_once('=').map_or(s.as_str(), |(k, _)| k).trim() == blocker;
    if set.iter().chain(&unset).any(key) {
        return Err(fail(
            1,
            format!(
                "`{blocker}` changes only through --blocked-by <id> and --unblock <id>, not --set or --unset"
            ),
        ));
    }
    let fields = fields(named, set, unset);
    if fields.is_empty()
        && title.is_none()
        && blocked_by.is_empty()
        && unblock.is_empty()
        && context.is_empty()
        && uncontext.is_empty()
        && context_text.is_empty()
    {
        return Err(fail(2, NOTHING_TO_EDIT));
    }
    // Blockers by id (R-3.3.78); text bullets as `update_task`'s `context_add_text` writes them
    // (R-3.3.90), appended after the list, so they need no rev.
    let args = json!({
        "id": id,
        "title": title,
        "fields": fields,
        "add_blocked_by": blocked_by,
        "remove_blocked_by": unblock,
        "context_add_text": context_text,
    });
    let list = (!context.is_empty() || !uncontext.is_empty()).then_some(ListChange {
        attach: context,
        detach: uncontext,
    });
    Ok((args, list))
}

/// What `edit --context` and `--uncontext` change in the task's `Context:` list (R-3.3.90).
struct ListChange {
    attach: Vec<String>,
    detach: Vec<String>,
}

/// `args` (an `update_task` call for the task `args["id"]`) with the task's `Context:` list
/// as read, `list`'s links added and taken off (R-3.3.90), written with the rev the task was
/// read at, so a change in between is refused, not overwritten. The bullets are matched as the
/// app's `set_context` matches them, by vault-core's one rule (vault-cli#5): a link by what it
/// resolves to from the task's note, whatever its spelling; a bullet without a link by its exact
/// text. Each `--uncontext` that names no bullet is one warning.
fn with_list(service: &VaultService, mut args: Value, list: &ListChange) -> Result<Value, Failure> {
    let task = service.call("get_task", json!({ "id": args["id"] }), &Actor::Cli, true)?;
    let Some(rev) = task["rev"].as_str() else {
        return Err(fail(1, "the task's note has no rev to write against"));
    };
    let id = args["id"].as_str().unwrap_or_default();
    let change = {
        let session = service.session();
        let set = NoteSet::from_refs(session.notes(), session.config().inbox.clone());
        let (_, at) = find_task_arg(&set, id)?;
        vault_core::ops::context_change(&set, &at, &list.attach, &list.detach)
    };
    for r in &change.unmatched {
        tracing::warn!("--uncontext {r}: the task's Context: list has no such item");
    }
    args["context"] = json!(change.entries);
    args["expected_rev"] = json!(rev);
    Ok(args)
}

/// The `fields` of `update_task` from `edit`'s options (R-3.3.57): named options and
/// `--set key=value` set, `--set key` sets a flag, `--unset key` removes.
fn fields(
    named: [(&str, Option<String>); 5],
    set: Vec<String>,
    unset: Vec<String>,
) -> serde_json::Map<String, Value> {
    let mut fields = serde_json::Map::new();
    for (k, v) in named {
        if let Some(v) = v {
            fields.insert(k.to_owned(), json!(v));
        }
    }
    for s in set {
        match s.split_once('=') {
            Some((k, v)) => fields.insert(k.trim().to_owned(), json!(v)),
            None => fields.insert(s.trim().to_owned(), json!(true)),
        };
    }
    for k in unset {
        fields.insert(k, Value::Null);
    }
    fields
}

/// The locale the starter templates are written in (R-3.3.3, R-3.3.121): `--locale`, else the
/// system's (`LC_ALL`, then `LC_MESSAGES`, then `LANG`, the first set and not empty), else none
/// (which gets en-US).
pub(crate) fn starter_locale(given: Option<&str>) -> String {
    starter_locale_from(given, |k| std::env::var(k).ok())
}

/// [`starter_locale`] over the environment `var`. `C` and `POSIX` are kept: the starter set
/// maps them to en-US.
fn starter_locale_from(given: Option<&str>, var: impl Fn(&str) -> Option<String>) -> String {
    given.map_or_else(
        || first_locale_var(var, |_| true).unwrap_or_default(),
        str::to_owned,
    )
}

#[allow(clippy::too_many_arguments)] // the command's own options, passed on as they came
fn init(
    given: Option<&Path>,
    path: Option<PathBuf>,
    name: Option<String>,
    timezone: &str,
    (git, dry_run): (bool, bool),
    starters: Option<&str>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let root = match (path, given) {
        (Some(p), _) => p,
        (None, Some(g)) => g.to_path_buf(),
        (None, None) => std::env::current_dir()?,
    };
    // An unknown zone is refused before anything is written.
    if jiff::tz::TimeZone::get(timezone).is_err() {
        return Err(fail(
            1,
            format!("`{timezone}` is not a known IANA timezone"),
        ));
    }
    // Outside a git repository `--git` fails (R-3.3.120), and a command that fails writes
    // nothing: checked before the folder or the vault is made, against the nearest folder
    // that exists. A vault that exists is checked by `init_git` below.
    let absolute = std::path::absolute(&root)?;
    if git && !absolute.join(vault_core::vault::CONFIG_PATH).exists() {
        let repo = absolute
            .ancestors()
            .find(|a| a.is_dir())
            .and_then(|a| a.canonicalize().ok())
            .and_then(|e| vault_core::sync_tools::git::repository(&e))
            .ok_or_else(|| fail(1, "the vault is in no git repository"))?;
        // R-3.3.120: `--dry-run` on a folder that is no vault yet writes nothing at all, not
        // even the folder: it says the vault `init` would make and what `--git` would add.
        if dry_run {
            return init_dry_run(&absolute, &vault_name(name, &absolute), &repo, json, out);
        }
    }
    std::fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    // R-3.3.120: `--git` on a vault that exists only sets git up.
    if git && root.join(vault_core::vault::CONFIG_PATH).exists() {
        return crate::git::init_git(&root, dry_run, json, out);
    }
    let name = vault_name(name, &root);
    // The CLI has no catalogues: a new vault's statuses are the English defaults (R-3.1.65,
    // assumed 2026-11-28).
    let mut config = VaultConfig::new(name.clone(), timezone);
    config.statuses = Some(vault_core::vault::default_statuses());
    // `--no-templates` (R-3.3.56): no starter templates and no templates folder.
    let set = starters.map(vault_core::vault::starter::starter_set);
    Vault::init_choosing_starters(Arc::new(native_fs(&root)), config, set, &Actor::Cli, env()?)
        .map_err(|e| match e {
            VaultError::AlreadyInitialised => fail(1, e.to_string()),
            e => vault_failure(&e),
        })?;
    let mut v = json!({ "path": root.display().to_string(), "name": name });
    if git {
        v["git"] = crate::git::set_up(&root, dry_run)?;
    }
    print(out, json, &v, |v| {
        let mut text = format!(
            "Initialised vault {} at {}\n",
            v["name"].as_str().unwrap_or(""),
            v["path"].as_str().unwrap_or("")
        );
        if !v["git"].is_null() {
            text.push_str(&crate::git::describe(&v["git"]));
        }
        text
    })?;
    Ok(0)
}

/// A new vault's name (R-3.3.56): the one given, else the folder's.
fn vault_name(name: Option<String>, root: &Path) -> String {
    name.unwrap_or_else(|| {
        root.file_name()
            .map_or_else(|| "Vault".to_owned(), |n| n.to_string_lossy().into_owned())
    })
}

/// `allmend init <new folder> --git --dry-run` (R-3.3.120): the vault it would make and what
/// `--git` would add, with nothing written (the folder neither).
fn init_dry_run(
    root: &Path,
    name: &str,
    repo: &vault_core::sync_tools::git::Repository,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let v = json!({
        "path": root.display().to_string(),
        "name": name,
        "written": false,
        "git": crate::git::plan_new(root, repo)?,
    });
    print(out, json, &v, |v| {
        let mut text = format!(
            "Would initialise vault {} at {}\n",
            v["name"].as_str().unwrap_or(""),
            v["path"].as_str().unwrap_or("")
        );
        text.push_str(&crate::git::describe(&v["git"]));
        text
    })?;
    Ok(0)
}

fn lint_cmd(
    given: Option<&Path>,
    fix: bool,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let service = open(given)?;
    let mut session = service.session();
    let mut fixed = None;
    if fix {
        let now = session.now_zoned();
        let templates = session.config().templates();
        let mut v = VaultService::run_op(&mut session, &Actor::Cli, None, &|set, g| {
            lint::fix(set, Some(&templates), now.date(), now.time_zone(), g)
        })?;
        // R-3.1.56: single-note projects move into their own folders, links rewritten. A
        // conflict that outlasted the retries exits 4, as other writes do (R-3.3.53).
        let moved = session
            .fix_project_notes(&Actor::Cli)
            .map_err(api_failure)?;
        // The old paths of moved files: a file is counted once under its new path.
        let mut moved_from: Vec<String> = Vec::new();
        if let Some(changes) = v["changes"].as_array_mut() {
            // One file can take several changes (its `key:` set, then the move), so each
            // change is listed with its own record's path and rev.
            for id in &moved.changes {
                let record = session
                    .vault()
                    .history()
                    .get(id)
                    .map_err(|e| vault_failure(&e.into()))?
                    .ok_or_else(|| fail(3, format!("change {id} is not in history")))?;
                moved_from.extend(record.from.as_ref().map(|f| f.as_str().to_owned()));
                changes.push(json!({
                    "path": record.path,
                    "change": id.to_string(),
                    "rev": record.after.as_ref().map(vault_core::vault::ContentHash::to_hex),
                }));
            }
        }
        if !json {
            // Files, not changes: a file changed twice is counted once.
            let files: std::collections::BTreeSet<&str> = v["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["path"].as_str())
                .filter(|p| !moved_from.iter().any(|f| f == p))
                .collect();
            writeln!(out, "Fixed {} file(s)", files.len())?;
        }
        fixed = Some(v);
    }
    // The notes', the settings', the collaborators file's and the sync conflicts' (R-3.1.54,
    // R-3.1.74, R-3.1.84, R-3.1.86, R-3.1.87), as MCP's `lint` gives them.
    let diagnostics = session.lint().map_err(api_failure)?;
    let problems = diagnostics
        .iter()
        .filter(|d| d.severity != Severity::Info)
        .count();
    let mut v = json!({ "problems": problems, "diagnostics": diagnostics });
    // R-3.3.59: with --fix, what was rewritten, with the change ids `allmend undo` takes.
    if let Some(fixed) = fixed {
        v["fixed"] = fixed;
    }
    print(out, json, &v, output::diagnostics)?;
    Ok(if problems > 0 { 5 } else { 0 })
}

fn note_arg(note: &str) -> Result<VaultPath, Failure> {
    VaultPath::new(note).map_err(|e| fail(1, format!("`{note}` is not a vault path: {e}")))
}

/// A file to copy into the vault (R-3.3.68, R-3.3.86): its name and bytes, a file over 32 MiB
/// refused (exit code 1) before it is read, so a huge file is never loaded. `what` names it in
/// that refusal (`an attachment`).
pub(crate) fn read_upload(file: &Path, what: &str) -> Result<(String, Vec<u8>), Failure> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| fail(1, format!("`{}` names no file", file.display())))?;
    let unreadable = |e: std::io::Error| fail(1, format!("cannot read `{}`: {e}", file.display()));
    let len = std::fs::metadata(file).map_err(unreadable)?.len();
    if len > MAX_ATTACHMENT_BYTES as u64 {
        return Err(fail(
            1,
            format!(
                "`{}` is {len} bytes; {what} can be at most 32 MiB ({MAX_ATTACHMENT_BYTES} bytes)",
                file.display()
            ),
        ));
    }
    let bytes = std::fs::read(file).map_err(unreadable)?;
    Ok((name, bytes))
}

/// A task id as an argument gives it, read as MCP reads one (vault-cli#3): surrounding
/// whitespace and a leading `@` dropped; one that is no id is exit 1 with why.
pub(crate) fn task_id_arg(id: &str) -> Result<vault_core::ids::TaskId, Failure> {
    vault_core::ids::TaskId::parse(id.trim().trim_start_matches('@'))
        .map_err(|e| fail(1, e.to_string()))
}

/// The task an id argument names in `set` ([`task_id_arg`]), with its id; none is exit 1.
fn find_task_arg(
    set: &NoteSet<'_>,
    id: &str,
) -> Result<(vault_core::ids::TaskId, vault_core::ops::TaskRef), Failure> {
    let id = task_id_arg(id)?;
    let at = set
        .find_task(&id)
        .ok_or_else(|| fail(1, format!("no task has the id `{id}`")))?;
    Ok((id, at))
}

/// `allmend attach <file> --task <id>` (R-3.3.68, R-3.6.39): copies the file into the
/// attachments folder (or finds the same bytes there) and attaches it to the task, its link in
/// the task's `Context:` list, as the actor `cli`.
fn attach_to_task(
    given: Option<&Path>,
    file: &Path,
    task: &str,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let (name, bytes) = read_upload(file, "an attachment")?;
    let service = open(given)?;
    let mut session = service.session();
    let (id, at) = {
        let set = NoteSet::from_refs(session.notes(), session.config().inbox.clone());
        find_task_arg(&set, task)?
    };
    let (added, _) = session
        .attach_to_task(&at, &name, &bytes, &Actor::Cli)
        .map_err(ToolError::from)?;
    let v = json!({ "path": added.path, "link": added.link, "task": id.as_str() });
    print(out, json, &v, |v| {
        format!(
            "Attached {} to {}\n",
            v["path"].as_str().unwrap_or(""),
            v["task"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

/// `allmend attach <file> --note <note>` (R-3.3.68): copies the file into the attachments folder
/// (or finds the same bytes there) and appends its link to the note, as the actor `cli`.
fn attach(
    given: Option<&Path>,
    file: &Path,
    note: &str,
    heading: Option<&str>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let note = note_arg(note)?;
    let (name, bytes) = read_upload(file, "an attachment")?;
    let service = open(given)?;
    let mut session = service.session();
    let (added, _) = session
        .attach_to_note(&note, &name, &bytes, heading, &Actor::Cli)
        .map_err(ToolError::from)?;
    let v = json!({ "path": added.path, "link": added.link, "note": note });
    print(out, json, &v, |v| {
        format!(
            "Attached {} to {}\n",
            v["path"].as_str().unwrap_or(""),
            v["note"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

/// `allmend project new|mark|unmark` (R-3.3.58, R-3.10.22).
fn project(
    given: Option<&Path>,
    command: ProjectCommand,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    match command {
        ProjectCommand::New { title, key, folder } => {
            project_new(given, &title, key.as_deref(), &folder, json, out)
        }
        ProjectCommand::Mark { folder } => project_mark(given, folder, true, json, out),
        ProjectCommand::Unmark { folder } => project_mark(given, folder, false, json, out),
        ProjectCommand::Status {
            project,
            status,
            complete_open,
        } => project_status(given, &project, &status, complete_open, json, out),
    }
}

/// `allmend project status <project> <status> [--complete-open]` (R-3.1.67, R-3.3.58): the
/// project by key, folder, title or folder name; the session writes its `status:` as the actor
/// `cli`, completing its open tasks first with `--complete-open`. It asks nothing.
fn project_status(
    given: Option<&Path>,
    project: &str,
    status: &str,
    complete_open: bool,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let value: ProjectStatus = status.parse().map_err(|()| {
        fail(
            1,
            format!("`{status}` is not a project status: use active, paused, done or archived"),
        )
    })?;
    let s = open(given)?;
    let mut session = s.session();
    let found = session
        .find_project(project)
        .ok_or_else(|| fail(1, format!("no project is called `{project}`")))?;
    let op = Op::SetProjectStatus {
        folder: found.folder.clone(),
        status: value,
        complete_open,
    };
    let r = session
        .apply_ops(std::slice::from_ref(&op), &Actor::Cli)
        .map_err(ToolError::from)?;
    let changes: Vec<String> = r.changes.iter().map(ToString::to_string).collect();
    let v = json!({
        "project": found.key,
        "folder": found.folder,
        "status": value.as_str(),
        "changes": changes,
    });
    print(out, json, &v, |v| {
        format!(
            "{} is {}\n",
            v["project"].as_str().unwrap_or(""),
            v["status"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

/// `allmend project new` (R-3.3.58): vault-core plans the project folder in `folder` (`""`:
/// the vault's root) and its `index.md` (path, key, text) and creates it.
fn project_new(
    given: Option<&Path>,
    title: &str,
    key: Option<&str>,
    folder: &str,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let s = open(given)?;
    let mut session = s.session();
    let folder = session
        .project_folder(folder)
        .map_err(|e| fail(1, e.message))?;
    let plan = {
        let set = NoteSet::from_refs(session.notes(), session.config().inbox.clone());
        vault_core::ops::plan_project(&set, title, key, folder.as_ref()).map_err(|e| match e {
            OpError::Exists(path) => fail(1, format!("a project at `{path}` already exists")),
            OpError::InvalidHeading(_) => fail(1, "the title must be one non-empty line"),
            e => fail(1, e.to_string()),
        })?
    };
    let v = VaultService::run_op(&mut session, &Actor::Cli, None, &|set, _| {
        vault_core::ops::create_project(set, &plan)
    })?;
    let rev = v["changes"][0]["rev"].clone();
    let v = json!({ "path": plan.path, "key": plan.key, "rev": rev });
    print(out, json, &v, |v| {
        format!(
            "Created project {} ({})\n",
            v["key"].as_str().unwrap_or(""),
            v["path"].as_str().unwrap_or("")
        )
    })?;
    Ok(0)
}

/// `allmend daily [--date YYYY-MM-DD]` (R-3.3.98): the day's note through `OpenDailyNote`, as the
/// actor `cli`; prints its path, and with `--json` whether it was `created` and the `change`
/// `allmend undo` takes (null when it already existed).
///
/// # Errors
/// Exit 1 for a date that is not `YYYY-MM-DD` or a `daily_note` pattern that names no note.
fn daily(
    given: Option<&Path>,
    date: Option<&str>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let date = date.map(iso_date).transpose()?;
    let r = apply_on(&open_in_vault_zone(given)?, &Op::OpenDailyNote { date })?;
    let change = r.change.as_ref().map(ToString::to_string);
    let v = json!({ "path": r.created, "created": change.is_some(), "change": change });
    print(out, json, &v, |v| {
        format!("{}\n", v["path"].as_str().unwrap_or(""))
    })?;
    Ok(0)
}

/// A date given as exactly `YYYY-MM-DD` (R-3.3.98), read by the core's own date parser: a
/// basic-format date, a time or an offset is not one, so nothing given is dropped silently.
///
/// # Errors
/// Exit 1 for anything else.
fn iso_date(d: &str) -> Result<jiff::civil::Date, Failure> {
    match d.parse::<vault_core::model::DateValue>() {
        Ok(vault_core::model::DateValue::Date(date)) => Ok(date),
        _ => Err(fail(1, format!("`{d}` is not a date (YYYY-MM-DD)"))),
    }
}

/// Applies one op to an open vault as the actor `cli`.
fn apply_on(s: &VaultService, op: &Op) -> Result<ApplyResult, Failure> {
    Ok(apply_as_cli(&mut s.session(), op)?.0)
}

/// Applies `op` as the actor `cli`, with the id of the change it wrote, if any.
pub(crate) fn apply_as_cli(
    session: &mut Session,
    op: &Op,
) -> Result<(ApplyResult, Option<String>), Failure> {
    let r = session
        .apply_ops(std::slice::from_ref(op), &Actor::Cli)
        .map_err(ToolError::from)?;
    let change = r.change.as_ref().map(ToString::to_string);
    Ok((r, change))
}

/// `allmend project mark` and `allmend project unmark` (R-3.10.22): the session marks
/// (`marked`) or unmarks the folder as the actor `cli`, in one change `allmend undo` takes. The
/// output names the folder as the vault path it resolved to (`/Areas/Health/`: `Areas/Health`).
fn project_mark(
    given: Option<&Path>,
    folder: String,
    marked: bool,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let s = open(given)?;
    let mut session = s.session();
    let resolved = session
        .project_folder(&folder)
        .map_err(ToolError::from)?
        .map(|p| p.as_str().to_owned());
    let op = if marked {
        Op::MarkProject { folder }
    } else {
        Op::UnmarkProject { folder }
    };
    let (r, change) = apply_as_cli(&mut session, &op)?;
    let v =
        json!({ "folder": resolved, "project": marked, "created": r.created, "change": change });
    print(out, json, &v, |v| {
        let folder = v["folder"].as_str().unwrap_or("");
        if marked {
            format!("Marked {folder} as a project\n")
        } else {
            format!("{folder} is no longer a project\n")
        }
    })?;
    Ok(0)
}

/// `allmend note new` and `allmend folder new` (R-3.3.69, R-3.3.70): the session creates the note
/// as the actor `cli`.
pub(crate) fn create(
    given: Option<&Path>,
    op: &Op,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    create_on(&open(given)?, op, json, out)
}

/// [`create`] on a vault already open.
pub(crate) fn create_on(
    s: &VaultService,
    op: &Op,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let r = apply_on(s, op)?;
    let change = r.change.as_ref().map(ToString::to_string);
    let v = json!({ "path": r.created, "change": change });
    print(out, json, &v, |v| {
        format!("Created {}\n", v["path"].as_str().unwrap_or(""))
    })?;
    Ok(0)
}

/// `allmend undo <change>` (R-3.3.60), as `cli` or the agent `--as` names, which undoes only
/// its own changes (R-3.10.42).
fn undo(
    given: Option<&Path>,
    change: &str,
    who: &AsArgs,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let s = open(given)?;
    let id = vault_core::history::ChangeId::parse(change).map_err(|e| fail(1, e.to_string()))?;
    let actor = crate::notes::acting(&s.session(), who)?;
    let outcome = s.undo(&id, &actor)?;
    match outcome {
        UndoOutcome::Undone(r) | UndoOutcome::Merged(r) => {
            let v = json!({ "undone": change, "change": r.id.to_string(), "path": r.path });
            print(out, json, &v, |v| {
                format!(
                    "Undid {change} as {} ({})\n",
                    v["change"].as_str().unwrap_or(""),
                    v["path"].as_str().unwrap_or("")
                )
            })?;
            Ok(0)
        }
        UndoOutcome::MovedOn {
            change: c, diff, ..
        } => {
            let v = json!({ "moved_on": true, "path": c.path, "diff": diff });
            print(out, json, &v, |v| {
                format!(
                    "{} has changed since {change}; not undone. The changes since then:\n{}",
                    v["path"].as_str().unwrap_or(""),
                    v["diff"].as_str().unwrap_or("")
                )
            })?;
            Ok(4)
        }
    }
}

/// `allmend history` (R-3.3.60) and its `compact` (R-3.3.12).
fn history(
    command: Command,
    given: Option<&Path>,
    json: bool,
    out: &mut dyn Write,
) -> Result<u8, Failure> {
    let Command::History {
        command,
        actor,
        since,
        path,
        limit,
    } = command
    else {
        unreachable!("only `history` is passed here")
    };
    if let Some(HistoryCommand::Compact) = command {
        return compact_history(given, json, out);
    }
    let v = open(given)?.call(
        "recent_changes",
        json!({ "actor": actor, "since": since, "path": path, "limit": limit }),
        &Actor::Cli,
        false,
    )?;
    print(out, json, &v, output::changes)?;
    Ok(0)
}

/// `allmend history compact` (R-3.3.12, R-3.3.60): applies the retention rules now, whenever
/// they last ran, and prints what they did.
fn compact_history(given: Option<&Path>, json: bool, out: &mut dyn Write) -> Result<u8, Failure> {
    let root = find_root(given)?;
    // Without the daily compaction an open runs, which would leave this one nothing to report.
    let vault = Vault::open_without_compaction(Arc::new(native_fs(root)), env()?)
        .map_err(|e| vault_failure(&e))?;
    let now = vault.clock().now();
    let r = vault
        .history()
        .compact(now, &vault.config().retention())
        .map_err(|e| vault_failure(&e.into()))?;
    let v = json!({
        "records_before": r.records_before,
        "records_after": r.records_after,
        "blobs_removed": r.blobs_removed,
        "unreadable_kept": r.unreadable_kept,
    });
    print(out, json, &v, |v| {
        format!(
            "History compacted: {} change(s) to {}, {} stored version(s) removed, {} unreadable line(s) kept\n",
            v["records_before"], v["records_after"], v["blobs_removed"], v["unreadable_kept"]
        )
    })?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use super::*;

    // R-3.3.76: `allmend index update` exits 1 when the helper can't be started, with the one
    // error the core logs for it (E9; review finding vault-cli#3).
    #[test]
    fn r_3_3_76_index_update_fails_when_the_helper_cannot_be_started() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("v");
        init(
            None,
            Some(root.clone()),
            Some("T".into()),
            "UTC",
            (false, false),
            Some("en-US"),
            false,
            &mut Vec::new(),
        )
        .unwrap();
        std::fs::write(root.join("a.pdf"), test_support::pdf::corpus("simple.pdf")).unwrap();
        let session = session(Some(&root)).unwrap();
        let missing = vault_core::pdf::runner::Helper::allmend("/nonexistent/allmend".into());
        let logs = test_support::LogBuffer::default();
        let writer = logs.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .finish();
        let mut out = Vec::new();
        let result = tracing::subscriber::with_default(subscriber, || {
            update_with(&session, &missing, false, false, &mut out)
        });
        let failure = result.err().unwrap();
        assert_eq!(failure.exit, 1);
        assert!(
            failure
                .message
                .starts_with("the PDF helper could not be started"),
            "{}",
            failure.message
        );
        let logs = logs.text();
        let errors = test_support::error_log_lines(&logs);
        assert_eq!(errors.len(), 1, "{logs}");
        assert!(
            errors[0].contains("the PDF helper could not be started"),
            "{logs}"
        );
    }

    /// `locale_from` over a fixed environment.
    fn locale_in(env: &[(&str, &str)]) -> String {
        locale_from(|k| {
            env.iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn r_3_2_29_the_system_locale_is_the_first_real_one_set() {
        // R-3.2.29: `LC_ALL`, then `LC_MESSAGES`, then `LANG`; empty, `C`, `C.*` and `POSIX`
        // are skipped; nothing set gives the core's default.
        assert_eq!(
            locale_in(&[("LC_ALL", "fr_FR.UTF-8"), ("LANG", "de_DE.UTF-8")]),
            "fr_FR.UTF-8"
        );
        assert_eq!(
            locale_in(&[("LC_MESSAGES", "it_IT.UTF-8"), ("LANG", "de_DE.UTF-8")]),
            "it_IT.UTF-8"
        );
        assert_eq!(
            locale_in(&[
                ("LC_ALL", ""),
                ("LC_MESSAGES", "C.UTF-8"),
                ("LANG", "sv_SE.UTF-8")
            ]),
            "sv_SE.UTF-8"
        );
        assert_eq!(
            locale_in(&[("LC_ALL", "C"), ("LANG", "nb_NO.UTF-8")]),
            "nb_NO.UTF-8"
        );
        assert_eq!(
            locale_in(&[("LANG", "POSIX")]),
            vault_core::session::SEARCH_DEFAULT_LOCALE
        );
        assert_eq!(locale_in(&[]), vault_core::session::SEARCH_DEFAULT_LOCALE);
        assert_eq!(vault_core::session::SEARCH_DEFAULT_LOCALE, "en-US");
    }

    /// `starter_locale_from` with `--locale` `given` over a fixed environment.
    fn starter_in(given: Option<&str>, env: &[(&str, &str)]) -> String {
        starter_locale_from(given, |k| {
            env.iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn r_3_3_3_the_starter_locale_is_the_option_else_the_first_set() {
        // R-3.3.3, R-3.3.121: `--locale`, then `LC_ALL`, then `LC_MESSAGES`, then `LANG`, the
        // first set and not empty; `C` is kept (the starter set gives it en-US).
        let all = [
            ("LC_ALL", "fr_FR.UTF-8"),
            ("LC_MESSAGES", "it_IT.UTF-8"),
            ("LANG", "de_DE.UTF-8"),
        ];
        assert_eq!(starter_in(Some("sv"), &all), "sv");
        assert_eq!(starter_in(None, &all), "fr_FR.UTF-8");
        assert_eq!(starter_in(None, &all[1..]), "it_IT.UTF-8");
        assert_eq!(starter_in(None, &all[2..]), "de_DE.UTF-8");
        assert_eq!(
            starter_in(
                None,
                &[
                    ("LC_ALL", ""),
                    ("LC_MESSAGES", "  "),
                    ("LANG", "nl_NL.UTF-8")
                ]
            ),
            "nl_NL.UTF-8"
        );
        assert_eq!(
            starter_in(None, &[("LC_ALL", "C"), ("LANG", "de_DE.UTF-8")]),
            "C"
        );
        assert_eq!(starter_in(None, &[]), "");
        assert!(std::ptr::eq(
            vault_core::vault::starter::starter_set(&starter_in(None, &[("LANG", "C")])),
            vault_core::vault::starter::starter_set("en-US")
        ));
    }

    /// `edit <id>` with `--context`/`--uncontext` as given, everything else left out.
    fn edit_of(id: &str, context: &[&str], uncontext: &[&str]) -> EditArgs {
        let owned = |l: &[&str]| l.iter().map(|x| (*x).to_owned()).collect();
        EditArgs {
            id: id.to_owned(),
            title: None,
            due: None,
            start: None,
            p: None,
            status: None,
            project: None,
            set: Vec::new(),
            unset: Vec::new(),
            blocked_by: Vec::new(),
            unblock: Vec::new(),
            context: owned(context),
            uncontext: owned(uncontext),
            context_text: Vec::new(),
            who: AsArgs::default(),
        }
    }

    #[test]
    fn r_3_3_90_edit_context_writes_with_the_rev_it_read_so_a_change_between_is_refused() {
        // vault-cli#1, R-3.3.90: the list is written with the rev the task was read at.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        init(
            Some(dir),
            None,
            Some("T".into()),
            "UTC",
            (false, false),
            Some("en-US"),
            false,
            &mut Vec::new(),
        )
        .unwrap();
        let note = dir.join("Plan.md");
        std::fs::write(&note, "- [ ] Plan @id(t-pla1)\n").unwrap();
        std::fs::write(dir.join("Budget.md"), "# Budget\n").unwrap();
        let service = open(Some(dir)).unwrap();
        let (args, list) = edit_args(edit_of("t-pla1", &["Budget"], &[])).unwrap();
        let args = with_list(&service, args, &list.unwrap()).unwrap();
        let read = service
            .call("get_task", json!({ "id": "t-pla1" }), &Actor::Cli, true)
            .unwrap();
        assert!(args["expected_rev"].is_string(), "{args}");
        assert_eq!(args["expected_rev"], read["rev"]);
        // The note changes between the read and the write: refused, nothing overwritten.
        std::fs::write(&note, "- [ ] Plan @id(t-pla1)\n- [ ] Someone else's\n").unwrap();
        let e = service
            .call("update_task", args, &Actor::Cli, false)
            .unwrap_err();
        assert_eq!(e.code, "rev_mismatch");
        assert_eq!(
            std::fs::read_to_string(&note).unwrap(),
            "- [ ] Plan @id(t-pla1)\n- [ ] Someone else's\n"
        );
        // Without --context or --uncontext nothing is read and no rev is sent.
        let (plain, list) = edit_args(EditArgs {
            title: Some("New".into()),
            ..edit_of("t-pla1", &[], &[])
        })
        .unwrap();
        assert!(list.is_none());
        assert!(plain.get("expected_rev").is_none());
    }

    #[test]
    fn r_3_3_53_session_errors_exit_with_their_codes() {
        // R-3.3.53: `lint --fix` moving a project maps its errors as every other write does.
        assert_eq!(api_failure(ApiError::conflict("kept conflicting")).exit, 4);
        assert_eq!(api_failure(ApiError::not_found("gone")).exit, 1);
        assert_eq!(api_failure(ApiError::invalid("bad")).exit, 1);
    }

    #[test]
    fn r_3_3_57_edit_options_become_update_fields() {
        let named = [
            ("due", Some("tomorrow".to_owned())),
            ("p", None),
            ("start", None),
            ("every", None),
            ("status", None),
        ];
        let f = fields(
            named,
            vec![
                " est = 2h".to_owned(),
                "waiting".to_owned(),
                "due=friday".to_owned(),
            ],
            vec!["remind".to_owned()],
        );
        assert_eq!(f["est"], json!(" 2h"));
        assert_eq!(f["waiting"], json!(true));
        // `--set` comes after the named options, so it wins on the same key.
        assert_eq!(f["due"], json!("friday"));
        assert_eq!(f["remind"], Value::Null);
        assert!(!f.contains_key("p"));
    }
}
