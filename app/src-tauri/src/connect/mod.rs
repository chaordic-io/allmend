// SPDX-License-Identifier: AGPL-3.0-or-later
//! Connect an agent (docs/proposals/agents-in-the-app.md §3.2, step 2; SPEC R-3.6.75 to
//! R-3.6.81): the targets table as data ([`targets`]), the minimal edits of other apps' config
//! files ([`format`]), plans, connecting, Undo, Disconnect and the record of what Connect changed
//! ([`engine`]), the sandbox setup, and "Use `allmend` in my terminal" ([`terminal`]). These
//! are the shell's commands for them; the UI is `app/src/shell/views/` (Settings → Agents).

pub mod engine;
pub mod format;
pub mod json_edit;
pub mod targets;
pub mod terminal;
pub mod yaml_edit;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};
use vault_core::session::ApiError;
use vault_core::vault::{presence, probe};

use crate::cli_copy;
use crate::core::Vaults;
use engine::{Context, Disconnected, Env, Outcome, Record, Records, Request, Undone, VaultRef};

/// The record's file in the app's config folder (R-3.6.77).
pub const CONNECTIONS_FILE: &str = "connections.json";

/// Connect's state: one operation at a time on `connections.json`.
#[derive(Debug, Default)]
pub struct Connect {
    lock: Mutex<()>,
    /// A damaged `connections.json` moved aside and not yet told (R-3.6.77): Settings → Agents
    /// says so once ([`agents_records`]).
    moved_aside: Mutex<Option<MovedAside>>,
    /// Tests of the shell's commands: where they work instead of the user's home and config.
    isolated: Mutex<Option<Isolated>>,
}

/// A home, a records file and a CLI of a test's own (see [`Connect::isolate`]).
#[derive(Debug, Clone)]
struct Isolated {
    env: Env,
    records: PathBuf,
    cli: Option<PathBuf>,
}

impl Connect {
    /// Makes the commands work in `env`'s home, with `records` as `connections.json` and `cli` as
    /// the CLI, never the user's own: for tests that run them through the bridge.
    pub fn isolate(&self, env: Env, records: PathBuf, cli: Option<PathBuf>) {
        *self.isolated.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Isolated { env, records, cli });
    }

    fn isolated(&self) -> Option<Isolated> {
        self.isolated
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn env(&self) -> Result<Env, ApiError> {
        match self.isolated() {
            Some(i) => Ok(i.env),
            None => {
                Env::current().ok_or_else(|| ApiError::unavailable("the home folder is unknown"))
            }
        }
    }

    /// The `allmend` the app runs for agents and as git's merge driver (R-3.6.143): the test's
    /// own when isolated, else [`cli`].
    pub(crate) fn cli<R: Runtime>(&self, app: &AppHandle<R>) -> Option<PathBuf> {
        match self.isolated() {
            Some(i) => i.cli,
            None => cli(app),
        }
    }

    /// The `allmend` git runs as its merge driver (R-3.6.143): the test's own when isolated, else
    /// only the per-user copy the app installs (R-3.6.74). Never the one beside the app's
    /// program: the path stays in the repository's config, and under `AppImage` or a mounted
    /// disk image that one is gone once the app quits.
    pub(crate) fn git_cli<R: Runtime>(&self, app: &AppHandle<R>) -> Option<PathBuf> {
        match self.isolated() {
            Some(i) => i.cli,
            None => lasting_cli(stable_cli(app)),
        }
    }

    fn records_file<R: Runtime>(&self, app: &AppHandle<R>) -> Result<PathBuf, ApiError> {
        match self.isolated() {
            Some(i) => Ok(i.records),
            None => records_file(app),
        }
    }
}

/// The `allmend` the setups run (R-3.6.75): the per-user copy (R-3.6.74), else the one beside
/// the app's program; `None` when neither exists.
fn cli<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| cli_copy::bundled(&e));
    first_cli(stable_cli(app), beside)
}

/// Where the per-user copy of the CLI is (R-3.6.74), whether or not it is there.
fn stable_cli<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path()
        .local_data_dir()
        .ok()
        .map(|d| cli_copy::stable_dir(std::env::consts::OS, &d).join(cli_copy::CLI_NAME))
}

/// The first of the per-user `copy` and the CLI `beside` the app that exists.
fn first_cli(copy: Option<PathBuf>, beside: Option<PathBuf>) -> Option<PathBuf> {
    copy.into_iter().chain(beside).find(|p| p.is_file())
}

/// The per-user `copy` when it exists: a path that lasts beyond this run of the app.
fn lasting_cli(copy: Option<PathBuf>) -> Option<PathBuf> {
    first_cli(copy, None)
}

fn records_file<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, ApiError> {
    app.path()
        .app_config_dir()
        .map(|d| d.join(CONNECTIONS_FILE))
        .map_err(|e| ApiError::unavailable(e.to_string()))
}

fn vault_ref(vaults: &Vaults, id: &str) -> Result<VaultRef, ApiError> {
    let open = vaults.get(id)?;
    let name = open.session().config().name.clone();
    Ok(VaultRef {
        id: id.to_owned(),
        root: open.root().to_path_buf(),
        name,
    })
}

/// When the agent `agent` was last seen in the open vault at `root` (R-3.3.83).
fn last_seen(vaults: &Vaults, root: &Path, agent: &str) -> Option<String> {
    let open = vaults.listed().into_iter().find(|v| v.root() == root)?;
    let session = open.session();
    presence::read(session.vault().fs().as_ref(), agent)
        .ok()
        .flatten()
        .map(|p| p.last_seen.to_string())
}

/// What Settings → Agents shows first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// The CLI the setups run.
    pub cli: Option<String>,
    /// The rows, detected first.
    pub targets: Vec<engine::TargetInfo>,
}

/// A connection as the UI lists it (R-3.6.78).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    id: String,
    target: String,
    target_name: String,
    vault: String,
    vault_name: String,
    agent: String,
    read_only: bool,
    server_name: String,
    /// `file` or `command`: a record read from `connections.json` may say anything (written by
    /// hand, or by a newer version), and only these two are part of the contract.
    how: &'static str,
    path: Option<String>,
    connected_at: String,
    state: engine::State,
    can_undo: bool,
    last_seen: Option<String>,
}

fn connection(vaults: &Vaults, r: &Record) -> Connection {
    let (state, can_undo) = engine::state(r);
    Connection {
        id: r.id.clone(),
        target: r.target.clone(),
        target_name: targets::target(&r.target)
            .map_or_else(|| r.target.clone(), |t| t.name.to_owned()),
        vault: r.vault.clone(),
        vault_name: r.vault_name.clone(),
        agent: r.agent.clone(),
        read_only: r.read_only,
        server_name: r.server.clone(),
        how: if r.how == "file" { "file" } else { "command" },
        path: r.file.clone(),
        connected_at: r.connected_at.to_string(),
        state,
        can_undo,
        last_seen: last_seen(vaults, Path::new(&r.vault), &r.agent),
    }
}

/// A connect request: the plan's request and its token.
#[derive(Debug, Clone, Deserialize)]
pub struct ConnectRequest {
    #[serde(flatten)]
    request: Request,
    token: String,
}

/// How a connect ended, as the UI takes it.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectReply {
    /// Connected.
    Connected {
        /// The new connection.
        connection: Box<Connection>,
    },
    /// Review again.
    ChangedSincePlan,
    /// The command failed.
    Failed {
        /// Its output.
        output: String,
    },
}

/// When an agent was last seen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    last_seen: Option<String>,
}

/// A damaged `connections.json`, and where it was kept (R-3.6.77).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedAside {
    /// `connections.json`.
    path: String,
    /// Where it is now.
    kept: String,
}

/// How a command uses the records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    /// Reads them (the list, a plan): fine while they are locked.
    Read,
    /// Changes them, and another app's setup with them: refused while they are locked, before
    /// anything is written.
    Change,
}

/// The records in `file` (R-3.6.77): a damaged file is moved aside first (and noted for
/// Settings → Agents), never overwritten; a locked one comes with why.
fn open_records(
    connect: &Connect,
    file: &Path,
) -> Result<(Records, Option<engine::Locked>), ApiError> {
    match Records::load(file) {
        engine::Loaded::Ready(records) => Ok((records, None)),
        engine::Loaded::Damaged => {
            let kept = engine::move_aside(file, jiff::Timestamp::now())
                .map_err(|e| ApiError::io(e.to_string()))?;
            // An expected outcome (a file edited by hand, a crash mid-write elsewhere): told to
            // the user, not an error.
            tracing::warn!("connections.json was damaged and was moved aside");
            *connect
                .moved_aside
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(MovedAside {
                path: file.display().to_string(),
                kept: kept.display().to_string(),
            });
            Ok((Records::default(), None))
        }
        engine::Loaded::Locked {
            why,
            records,
            message,
        } => {
            tracing::warn!(?why, %message, "connections.json can't be changed now");
            Ok((records, Some(why)))
        }
    }
}

/// The refusal while `file` is locked: nothing is written (R-3.6.77).
fn locked_error(file: &Path, why: engine::Locked) -> ApiError {
    ApiError::unavailable(format!(
        "can't change connections now: {} is {why:?}",
        file.display()
    ))
    .with_refusal(vault_core::session::Refusal::ConnectionsLocked {
        path: file.display().to_string(),
        why,
    })
}

fn with_records<R: Runtime, T>(
    app: &AppHandle<R>,
    connect: &Connect,
    usage: Use,
    f: impl FnOnce(&mut Records) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let _one = connect.lock.lock().unwrap_or_else(PoisonError::into_inner);
    let file = connect.records_file(app)?;
    let (mut records, locked) = open_records(connect, &file)?;
    if let Some(why) = locked
        && usage == Use::Change
    {
        return Err(locked_error(&file, why));
    }
    // Checked before anything changes another app: a Connect the records can't then be saved
    // for would leave a connection with no record to disconnect or undo it by (R-3.6.77).
    if usage == Use::Change
        && !engine::resolve_link(&file).is_ok_and(|resolved| engine::writable(&resolved))
    {
        return Err(ApiError::io(format!("can't save {}", file.display())));
    }
    let before = records.clone();
    let out = f(&mut records)?;
    // A locked file is never saved over, whatever ran.
    if records != before && locked.is_none() {
        records
            .save(&file)
            .map_err(|e| ApiError::io(e.to_string()))?;
    }
    Ok(out)
}

/// What Settings → Agents says about `connections.json` (R-3.6.77).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordsState {
    /// A damaged file moved aside since this was last asked, told once.
    moved_aside: Option<MovedAside>,
    /// The file, while it can't be changed.
    locked_path: Option<String>,
    /// Why it can't be changed: `unreadable` or `newerVersion`.
    locked: Option<engine::Locked>,
}

/// Whether `connections.json` was moved aside, or can't be changed now (R-3.6.77).
///
/// # Errors
/// `unavailable` when the app's config folder is unknown; `io` when a damaged file can't be
/// moved aside.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_records<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
) -> Result<RecordsState, ApiError> {
    let _one = connect.lock.lock().unwrap_or_else(PoisonError::into_inner);
    let file = connect.records_file(&app)?;
    let (_, locked) = open_records(&connect, &file)?;
    let moved_aside = connect
        .moved_aside
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    Ok(RecordsState {
        moved_aside,
        locked_path: locked.map(|_| file.display().to_string()),
        locked,
    })
}

/// The rows and the CLI (R-3.6.75).
///
/// # Errors
/// `unavailable` when the home folder is unknown.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_overview<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
) -> Result<Overview, ApiError> {
    let env = connect.env()?;
    Ok(Overview {
        cli: connect.cli(&app).map(|p| p.display().to_string()),
        targets: engine::overview(&env),
    })
}

/// The plan for a connection (R-3.6.76).
///
/// # Errors
/// As [`engine::plan`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_plan<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    connect: State<'_, Connect>,
    request: Request,
) -> Result<engine::Plan, ApiError> {
    let env = connect.env()?;
    let vault = vault_ref(&vaults, &request.vault)?;
    let cli = connect.cli(&app);
    with_records(&app, &connect, Use::Read, |records| {
        let cx = Context {
            env: &env,
            cli: cli.as_deref(),
            records,
        };
        engine::plan(&cx, &request, &vault)
    })
}

/// The setup for the user's own sandbox (R-3.6.80).
///
/// # Errors
/// As [`engine::sandbox`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_sandbox<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    connect: State<'_, Connect>,
    request: Request,
) -> Result<engine::Sandbox, ApiError> {
    let vault = vault_ref(&vaults, &request.vault)?;
    engine::sandbox(connect.cli(&app).as_deref(), &request, &vault)
}

/// Connects (R-3.6.76) and records it (R-3.6.77).
///
/// # Errors
/// As [`engine::connect`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_connect<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    connect: State<'_, Connect>,
    request: ConnectRequest,
) -> Result<ConnectReply, ApiError> {
    let env = connect.env()?;
    let vault = vault_ref(&vaults, &request.request.vault)?;
    let cli = connect.cli(&app);
    with_records(&app, &connect, Use::Change, |records| {
        let snapshot = records.clone();
        let cx = Context {
            env: &env,
            cli: cli.as_deref(),
            records: &snapshot,
        };
        Ok(
            match engine::connect(
                &cx,
                records,
                &request.request,
                &vault,
                &request.token,
                jiff::Timestamp::now(),
            )? {
                Outcome::Connected { record } => ConnectReply::Connected {
                    connection: Box::new(connection(&vaults, &record)),
                },
                Outcome::ChangedSincePlan => ConnectReply::ChangedSincePlan,
                Outcome::Failed { output } => ConnectReply::Failed { output },
            },
        )
    })
}

/// The connections made on this device (R-3.6.77, R-3.6.78).
///
/// # Errors
/// `unavailable` when the app's config folder is unknown.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_connections<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    connect: State<'_, Connect>,
) -> Result<Vec<Connection>, ApiError> {
    with_records(&app, &connect, Use::Read, |records| {
        Ok(records
            .connections
            .iter()
            .map(|r| connection(&vaults, r))
            .collect())
    })
}

/// Disconnects one (R-3.6.77).
///
/// # Errors
/// As [`engine::disconnect`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_disconnect<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
    id: String,
) -> Result<Disconnected, ApiError> {
    let env = connect.env()?;
    with_records(&app, &connect, Use::Change, |records| {
        engine::disconnect(&env, records, &id)
    })
}

/// Undoes one (R-3.6.77).
///
/// # Errors
/// As [`engine::undo`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_undo<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
    id: String,
) -> Result<Undone, ApiError> {
    with_records(&app, &connect, Use::Change, |records| {
        engine::undo(records, &id)
    })
}

/// Forgets one (R-3.6.77).
///
/// # Errors
/// As [`engine::forget`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_forget<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
    id: String,
) -> Result<(), ApiError> {
    with_records(&app, &connect, Use::Change, |records| {
        engine::forget(records, &id)
    })
}

/// When `agent` was last seen in the vault (R-3.6.79).
///
/// # Errors
/// `notFound` for a vault that isn't open; `invalid` for a bad name.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_presence(
    vaults: State<'_, Vaults>,
    vault: String,
    agent: String,
) -> Result<Seen, ApiError> {
    let agent = engine::check_agent(&agent)?;
    let root = vaults.get(&vault)?.root().to_path_buf();
    Ok(Seen {
        last_seen: last_seen(&vaults, &root, &agent),
    })
}

fn shell(env: &Env) -> Option<String> {
    env.var("SHELL").map(|s| s.to_string_lossy().into_owned())
}

/// "Use `allmend` in my terminal": where it stands (R-3.6.81).
///
/// # Errors
/// `unavailable` when the home folder is unknown.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_terminal<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
) -> Result<terminal::TerminalPath, ApiError> {
    let env = connect.env()?;
    Ok(terminal::state(
        &env,
        connect.cli(&app).as_deref(),
        shell(&env).as_deref(),
    ))
}

/// The function every `PATH` change type has.
type TerminalStep =
    fn(&Env, Option<&Path>, Option<&str>) -> Result<terminal::TerminalPath, ApiError>;

/// Runs a `PATH` change, one at a time.
fn on_terminal<R: Runtime>(
    app: &AppHandle<R>,
    connect: &Connect,
    step: TerminalStep,
) -> Result<terminal::TerminalPath, ApiError> {
    let _one = connect.lock.lock().unwrap_or_else(PoisonError::into_inner);
    let env = connect.env()?;
    step(&env, connect.cli(app).as_deref(), shell(&env).as_deref())
}

/// Adds the CLI's folder to `PATH` (R-3.6.81).
///
/// # Errors
/// As [`terminal::add`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_terminal_add<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
) -> Result<terminal::TerminalPath, ApiError> {
    on_terminal(&app, &connect, terminal::add)
}

/// Removes it again (R-3.6.81).
///
/// # Errors
/// As [`terminal::undo`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_terminal_undo<R: Runtime>(
    app: AppHandle<R>,
    connect: State<'_, Connect>,
) -> Result<terminal::TerminalPath, ApiError> {
    on_terminal(&app, &connect, terminal::undo)
}

/// A sandbox check, as the dialog starts it (R-3.3.93).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckStarted {
    /// The code the person types into `allmend check`.
    pub code: String,
}

/// Starts "Check connection" for a sandbox (R-3.3.93): a new code, and the app's side of the
/// check on a thread of its own until the sandbox answers or the code expires.
///
/// # Errors
/// `notFound` for a vault that isn't open; `io` when the check's file can't be written.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_check_start(
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<CheckStarted, ApiError> {
    let open = vaults.get(&vault)?;
    let fs = open.native_fs();
    let code =
        probe::start(&fs, jiff::Timestamp::now()).map_err(|e| ApiError::io(e.to_string()))?;
    std::thread::spawn({
        let code = code.clone();
        move || {
            let seen = || open.probe_seen(&code);
            if let Err(e) = probe::host(&fs, &code, &seen, probe::Timings::default()) {
                // The vault's folder became unwritable meanwhile: the dialog keeps waiting and
                // says the code expired in the end; nothing the person did wrong.
                tracing::warn!("the sandbox check could not go on: {e}");
            }
        }
    });
    Ok(CheckStarted { code })
}

/// Where the check `code` stands (R-3.3.93).
///
/// # Errors
/// `notFound` for a vault that isn't open.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_check_status(
    vaults: State<'_, Vaults>,
    vault: String,
    code: String,
) -> Result<probe::Status, ApiError> {
    let open = vaults.get(&vault)?;
    let code = probe::normalise(&code).ok_or_else(|| ApiError::invalid("not a check code"))?;
    Ok(probe::status(&open.native_fs(), &code))
}

/// Ends the check `code` (the dialog closed or moved on); its files go.
///
/// # Errors
/// `notFound` for a vault that isn't open.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_check_cancel(
    vaults: State<'_, Vaults>,
    vault: String,
    code: String,
) -> Result<(), ApiError> {
    let open = vaults.get(&vault)?;
    if let Some(code) = probe::normalise(&code) {
        probe::cancel(&open.native_fs(), &code);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod cli_tests {
    use super::{first_cli, lasting_cli};

    #[test]
    fn r_3_6_143_git_never_gets_the_cli_beside_the_app() {
        // The per-user copy is missing (its install failed or has not finished); only the CLI
        // in the app's bundle (an `AppImage` mount) is there.
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("copy").join("allmend");
        let beside = dir.path().join("mount").join("allmend");
        std::fs::create_dir_all(beside.parent().unwrap()).unwrap();
        std::fs::write(&beside, b"cli").unwrap();
        // An agent's setup may run it now; git's config would keep a path that goes away.
        assert_eq!(
            first_cli(Some(copy.clone()), Some(beside.clone())),
            Some(beside.clone())
        );
        assert_eq!(lasting_cli(Some(copy.clone())), None);
        // Once the copy is there, both take it.
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, b"cli").unwrap();
        assert_eq!(lasting_cli(Some(copy.clone())), Some(copy.clone()));
        assert_eq!(first_cli(Some(copy.clone()), Some(beside)), Some(copy));
    }
}
