// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vaults on sync servers in the desktop shell (R-3.4.34, R-3.4.35; docs/proposals/app-sync.md
//! §3.2, §3.2a, §3.3, §3.8, §3.9, §3.12).
//!
//! - **Connecting:** Upload makes a new server vault from an open one; Open from server downloads a
//!   server vault into an empty folder the user picked and opens it; Link joins an open vault to a
//!   server vault that has files when no file differs, and refuses with the files that do;
//!   Disconnect removes the remote and the sync state and keeps every file. Each first sync is
//!   `vault_core`'s [`SyncClient::link`], so all three follow §3.2a row 7.
//! - **The loop:** every open vault with a remote has one [`SyncRunner`] on a thread of its own
//!   ([`Link`]), started when the vault opens and when its server signs in, stopped when it closes
//!   or its server signs out; the watcher's changes, the window's focus and a wake of the
//!   computer reach it. Its state goes to the UI as the `syncStatus` core event of that vault.
//! - **Observability:** each round is one trace on the server (`traceparent`, R-3.4.28), whose id
//!   the shell logs with a failed round; internal errors the UI reports go to the server of the
//!   first open vault on a server where this computer is signed in ([`report_client_error`]).
//!
//! All server traffic runs here, through the certificate rules of R-3.4.33 ([`tls`]).

pub mod status;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use vault_core::session::ApiError;
use vault_core::sync::account::{
    self, AccountApi, AccountStore, ClientErrorReport, Credentials, ServerVault,
};
use vault_core::sync::wire::{DeviceId, VaultId, VaultPath as WirePath};
use vault_core::sync::{
    EVENT_SILENCE, HttpTransport, LinkError, Remote, RunnerOptions, SyncClient, SyncError,
    SyncOptions, SyncRunner, SyncTransport, TransportError,
};
use vault_core::vault::{CONFIG_PATH, Fs, Vault, VaultConfig};

use crate::accounts::{Accounts, AccountsError, Connection, tls};
use crate::core::{CORE_EVENT, CoreEvent, OpenVault, Vaults};
pub use status::{Pause, State as SyncState, SyncSummary, SyncView, VaultSync};

/// How long one request of a round may wait for its answer, and then for each read of its body
/// (the CLI's, `vault_core::sync::HttpTransport::new`).
const ROUND_TIMEOUT: Duration = Duration::from_secs(60);

/// How often a vault's sync thread looks at its runner, its signals and its stop flag.
const POLL: Duration = Duration::from_millis(100);

/// How often the wake watch ticks.
pub const WAKE_TICK: Duration = Duration::from_secs(15);

/// What a vault's sync thread is asked from outside.
#[derive(Debug, Clone, Copy)]
enum Signal {
    /// A file changed: push after the debounce.
    Local,
    /// A round now: the window got the focus, or the computer woke (R-3.4.26).
    Now,
}

/// Tells the UI of a vault's sync.
type Publish = Arc<dyn Fn(&str, &SyncView) + Send + Sync>;

/// Asks for every open vault of a server to be connected again (its sign-in went).
type Reconnect = Arc<dyn Fn(String) + Send + Sync>;

/// One open vault's sync: its last state, and the thread running its runner while it has one.
pub struct Link {
    view: Arc<Mutex<SyncView>>,
    signals: Option<Sender<Signal>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("view", &self.view())
            .finish_non_exhaustive()
    }
}

impl Link {
    /// A link with no thread, in `view`.
    fn idle(view: SyncView) -> Self {
        Self {
            view: Arc::new(Mutex::new(view)),
            signals: None,
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        }
    }

    /// The vault's sync as last seen.
    #[must_use]
    pub fn view(&self) -> SyncView {
        self.view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn signal(&self, signal: Signal) {
        if let Some(tx) = &self.signals {
            // A thread that ended (signed out, no remote) has nothing to do with it.
            let _ = tx.send(signal);
        }
    }

    /// A file of the vault changed (the watcher; the app's own writes are among them).
    pub fn local_changed(&self) {
        self.signal(Signal::Local);
    }

    /// A round now.
    pub fn sync_now(&self) {
        self.signal(Signal::Now);
    }

    /// Stops the thread, after the round in progress.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.signals = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join(); // a panicked thread has nothing left to stop
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop();
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn error(code: &'static str, message: impl Into<String>) -> AccountsError {
    AccountsError::new(code, message)
}

fn io_error(e: &dyn std::fmt::Display) -> AccountsError {
    error("io", e.to_string())
}

fn core_error(e: &ApiError) -> AccountsError {
    let code = match e.code {
        "notFound" => "notFound",
        "invalid" => "invalid",
        _ => "io",
    };
    error(code, e.message.clone())
}

/// A server vault's sync API as this computer reaches it: the transport, the sign-in it uses and
/// what the certificate check found.
struct Opened {
    server: String,
    credentials: Credentials,
    transport: Arc<HttpTransport>,
    seen: tls::Seen,
}

impl Opened {
    /// The sync API of `remote`'s vault with the sign-in this computer holds for its server.
    fn new(store: &AccountStore, remote: &Remote) -> Result<Self, AccountsError> {
        let server =
            tls::server_address(&remote.server).map_err(|p| crate::accounts::address_error(&p))?;
        let credentials = store.load(&server).map(|(c, _)| c).ok_or_else(|| {
            error("notSignedIn", format!("not signed in to {server}")).on("server")
        })?;
        let pinned = store.server(&server).map_err(|e| io_error(&e))?.certificate;
        let (client, seen) = tls::client(&server, pinned.clone(), ROUND_TIMEOUT)
            .map_err(|e| error("internal", e))?;
        let (stream, _) =
            tls::client(&server, pinned, EVENT_SILENCE).map_err(|e| error("internal", e))?;
        let id: VaultId = remote
            .vault_id
            .parse()
            .map_err(|_| error("invalid", "not a vault id").on("vaultId"))?;
        let transport = Arc::new(HttpTransport::with_clients(
            &server,
            &id,
            &credentials.token,
            client,
            stream,
        ));
        Ok(Self {
            server,
            credentials,
            transport,
            seen,
        })
    }

    /// A client of `vault` over this API, as the device this sign-in is.
    fn client(&self, vault: Vault) -> Result<SyncClient, AccountsError> {
        let device: DeviceId = self.credentials.device_id.parse().map_err(|_| {
            error(
                "notSignedIn",
                "the stored device id is not valid; sign in again",
            )
            .on("server")
        })?;
        Ok(SyncClient::new(
            vault,
            Arc::clone(&self.transport) as Arc<dyn SyncTransport>,
            SyncOptions::new(device, self.credentials.device_name.clone()),
        ))
    }

    /// What the certificate check refused, if it did.
    fn certificate(&self) -> Option<tls::CertificateProblem> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Forgets this sign-in when the server no longer takes it (401), unless another sign-in has
    /// replaced it since (R-3.4.32).
    fn forget_if_refused(&self, store: &AccountStore, e: &SyncError) {
        if !matches!(e, SyncError::Transport(TransportError::Unauthorized)) {
            return;
        }
        let same = store
            .load(&self.server)
            .is_some_and(|(c, _)| c.token == self.credentials.token);
        if same && let Err(error) = store.forget_sign_in(&self.server) {
            tracing::warn!("forgetting the refused sign-in failed: {error}");
        }
    }

    /// A failed request or round as the UI words it.
    fn failure(&self, store: &AccountStore, e: &SyncError) -> AccountsError {
        self.forget_if_refused(store, e);
        if let Some(problem) = self.certificate() {
            return AccountsError {
                certificate: Some(Box::new(problem.clone())),
                ..error("certificate", problem.describe())
            }
            .on("server");
        }
        let message = e.to_string();
        match e {
            SyncError::Transport(TransportError::Unauthorized) => {
                error("signedOut", "Signed out on the server. Sign in again")
            }
            SyncError::Transport(TransportError::Forbidden) => error("accessLost", message),
            SyncError::Transport(t) if t.is_transient() => error("unavailable", message),
            SyncError::Vault(_) | SyncError::State(_) => error("io", message),
            _ => error("internal", message),
        }
    }
}

/// Logs a round that failed, with its trace id (docs/proposals/app-sync.md §3.12): what the
/// server, the network or the account answered is expected and logged at info; anything else at
/// warn, as the status shows it (E9).
fn log_round(vault: &str, trace: &str, e: &SyncError) {
    let expected = e.is_retried()
        || matches!(
            e,
            SyncError::Transport(TransportError::Unauthorized | TransportError::Forbidden)
                | SyncError::ReadOnly
        );
    if expected {
        tracing::info!(vault, trace_id = trace, "sync round failed: {e}");
    } else {
        tracing::warn!(vault, trace_id = trace, "sync round failed: {e}");
    }
}

/// The view of a client after a first sync.
fn first_view(
    client: &SyncClient,
    server: &str,
    report: Option<&vault_core::sync::SyncReport>,
) -> SyncView {
    SyncView::from_client(
        &client.status(),
        server,
        report,
        report.map(|_| now_ms()),
        || client.waiting().unwrap_or(0),
    )
}

/// Links `vault` to `remote`'s server vault (R-3.4.34): the first sync, then the remote is
/// written, so the vault syncs from then on. Nothing is written when the link is refused or the
/// check fails; a first round that fails after the link is finished by the runner.
fn first_sync(
    store: &AccountStore,
    vault: &Vault,
    remote: &Remote,
) -> Result<SyncView, AccountsError> {
    let opened = Opened::new(store, remote)?;
    let client = opened.client(vault.clone())?;
    let report = match client.link() {
        Ok(report) => Some(report),
        Err(LinkError::Round(e)) => {
            log_round(&remote.vault_id, &opened.transport.trace_id(), &e);
            opened.forget_if_refused(store, &e);
            None
        }
        Err(LinkError::Differ(paths)) => {
            let mut refused = error(
                "filesDiffer",
                format!(
                    "{} file(s) differ between this vault and the server vault",
                    paths.len()
                ),
            );
            refused.paths = Some(paths);
            return Err(refused);
        }
        Err(LinkError::Unchecked(e)) => return Err(opened.failure(store, &e)),
    };
    let remote = Remote {
        server: opened.server.clone(),
        vault_id: remote.vault_id.clone(),
    };
    remote.save(vault.fs().as_ref()).map_err(|e| io_error(&e))?;
    Ok(first_view(&client, &opened.server, report.as_ref()))
}

/// Everything a vault's sync thread needs.
struct Driver {
    vault_id: String,
    vault: Vault,
    remote: Remote,
    store: AccountStore,
    view: Arc<Mutex<SyncView>>,
    publish: Publish,
    reconnect: Reconnect,
    stop: Arc<AtomicBool>,
}

impl Driver {
    /// Sets and tells the vault's state, unless it is the one shown or the link was stopped.
    fn show(&self, view: SyncView) {
        if self.stop.load(Ordering::SeqCst) {
            return;
        }
        let mut shown = self.view.lock().unwrap_or_else(PoisonError::into_inner);
        if *shown == view {
            return;
        }
        *shown = view;
        let told = shown.clone();
        drop(shown);
        (self.publish)(&self.vault_id, &told);
    }

    /// Not signed in to the vault's server (any more): the edits wait for the next sign-in, which
    /// connects the vault again (§Q6). Until then the waiting count follows each change.
    fn signed_out(&self, signals: &mpsc::Receiver<Signal>, server: &str) {
        let show = || {
            let pending = vault_core::sync::waiting_changes(&self.vault).unwrap_or(0);
            let state = SyncState::Offline {
                pending,
                reason: Some(Pause::SignedOut),
            };
            self.show(SyncView::of(state, Some(server.to_owned())));
        };
        show();
        while !self.stop.load(Ordering::SeqCst) {
            match signals.recv_timeout(POLL) {
                Ok(Signal::Local) => show(),
                Ok(Signal::Now) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// The vault's sync, until stopped or signed out.
    fn run(&self, signals: &mpsc::Receiver<Signal>) {
        let server = self.remote.server.clone();
        let opened = match Opened::new(&self.store, &self.remote) {
            Ok(opened) => opened,
            Err(e) if e.code == "notSignedIn" => {
                self.signed_out(signals, &server);
                return;
            }
            Err(e) => {
                let state = SyncState::Error {
                    message: e.message,
                    code: None,
                };
                self.show(SyncView::of(state, Some(server)));
                return;
            }
        };
        let client = match opened.client(self.vault.clone()) {
            Ok(client) => Arc::new(client),
            Err(e) => {
                let state = SyncState::Error {
                    message: e.message,
                    code: None,
                };
                self.show(SyncView::of(state, Some(server)));
                return;
            }
        };
        let runner = SyncRunner::start(Arc::clone(&client), RunnerOptions::default());
        let mut report = None;
        let mut at = None;
        let mut seen: Option<(vault_core::sync::SyncStatus, Option<i64>)> = None;
        loop {
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            for signal in signals.try_iter() {
                match signal {
                    Signal::Local => runner.local_changed(),
                    Signal::Now => runner.sync_now(),
                }
            }
            match runner.rounds().recv_timeout(POLL) {
                Ok(Ok(done)) => {
                    report = Some(done);
                    at = Some(now_ms());
                }
                Ok(Err(e)) => {
                    log_round(&self.vault_id, &opened.transport.trace_id(), &e);
                    if matches!(e, SyncError::Transport(TransportError::Unauthorized)) {
                        // The server no longer takes the sign-in: it is forgotten here, and every
                        // vault of the server shows signed out (R-3.4.32).
                        opened.forget_if_refused(&self.store, &e);
                        (self.reconnect)(opened.server.clone());
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let status = client.status();
            if seen.as_ref() == Some(&(status.clone(), at)) {
                continue;
            }
            seen = Some((status.clone(), at));
            let mut view =
                SyncView::from_client(&status, &opened.server, report.as_ref(), at, || {
                    client.waiting().unwrap_or(0)
                });
            if matches!(view.state, SyncState::Offline { reason: None, .. })
                && let Some(problem) = opened.certificate()
            {
                view.state = SyncState::Error {
                    message: problem.describe(),
                    code: Some("certificate"),
                };
            }
            self.show(view);
        }
    }
}

/// The link of `vault` (open as `vault_id`): idle on this device only, else a thread running its
/// runner.
fn start(
    vault_id: &str,
    vault: Vault,
    store: AccountStore,
    publish: Publish,
    reconnect: Reconnect,
) -> Link {
    let remote = match Remote::load(vault.fs().as_ref()) {
        Ok(Some(remote)) => remote,
        Ok(None) => return Link::idle(SyncView::local()),
        Err(e) => {
            let view = SyncView::of(
                SyncState::Error {
                    message: e.to_string(),
                    code: Some("remote"),
                },
                None,
            );
            publish(vault_id, &view);
            return Link::idle(view);
        }
    };
    let mut link = Link::idle(SyncView::of(
        SyncState::Syncing,
        Some(remote.server.clone()),
    ));
    let (tx, rx) = mpsc::channel();
    let driver = Driver {
        vault_id: vault_id.to_owned(),
        vault,
        remote,
        store,
        view: Arc::clone(&link.view),
        publish,
        reconnect,
        stop: Arc::clone(&link.stop),
    };
    let thread = std::thread::Builder::new()
        .name("vault-sync-link".into())
        .spawn(move || driver.run(&rx))
        .ok();
    link.signals = Some(tx);
    link.thread = thread;
    link
}

/// Tells the UI of `app` a vault's sync.
fn publisher<R: Runtime>(app: &AppHandle<R>) -> Publish {
    let app = app.clone();
    Arc::new(move |vault: &str, view: &SyncView| {
        // Emitting fails only while the app shuts down.
        let _ = app.emit(
            CORE_EVENT,
            CoreEvent::SyncStatus {
                vault: vault.to_owned(),
                status: view.clone(),
            },
        );
    })
}

/// Connects every open vault of `server` again, on a thread of its own (a vault's sync thread
/// asks for it, and must not wait for itself).
fn reconnector<R: Runtime>(app: &AppHandle<R>) -> Reconnect {
    let app = app.clone();
    Arc::new(move |server: String| {
        let app = app.clone();
        std::thread::spawn(move || reconnect_server(&app, &server));
    })
}

/// (Re)starts the sync of the open vault `open`: stops its link, and starts it again from its
/// remote and this computer's sign-in.
pub fn connect<R: Runtime>(app: &AppHandle<R>, open: &OpenVault) {
    let vault = open.session().vault().clone();
    let store = app.state::<Accounts>().store();
    let mut slot = open.sync_slot();
    if let Some(mut old) = slot.take() {
        old.stop();
    }
    *slot = Some(start(
        &open.id,
        vault,
        store,
        publisher(app),
        reconnector(app),
    ));
}

/// The server of `open`'s remote, canonical, if it has one.
fn server_of(open: &OpenVault) -> Option<String> {
    let remote = Remote::load(open.session().vault().fs().as_ref()).ok()??;
    account::server_url(&remote.server).ok()
}

/// Connects every open vault on `server` again: after a sign-in, a sign-out, a sign-in the
/// server refused, or a certificate accepted or forgotten (R-3.4.35).
pub fn reconnect_server<R: Runtime>(app: &AppHandle<R>, server: &str) {
    let Ok(server) = account::server_url(server) else {
        return;
    };
    for open in app.state::<Vaults>().listed() {
        if server_of(&open).as_deref() == Some(server.as_str()) {
            connect(app, &open);
        }
    }
}

/// A round now in every open vault on a server: the window got the focus, or the computer woke
/// (R-3.4.26).
pub fn sync_all_now<R: Runtime>(app: &AppHandle<R>) {
    for open in app.state::<Vaults>().listed() {
        if let Some(link) = open.sync_slot().as_ref() {
            link.sync_now();
        }
    }
}

/// Watches for the computer waking from sleep and asks every vault for a round then (R-3.4.26):
/// a tick of [`WAKE_TICK`] that took far longer ([`status::woke`]). Runs until the app ends.
pub fn watch_wakes<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            let (mono, wall) = (Instant::now(), SystemTime::now());
            std::thread::sleep(WAKE_TICK);
            if status::woke(WAKE_TICK, mono.elapsed(), wall.elapsed().ok()) {
                sync_all_now(&app);
            }
        }
    });
}

/// The sync of every open vault, and the most urgent of them (R-3.4.35): `core_sync_status`.
#[must_use]
pub fn summary(vaults: &Vaults) -> SyncSummary {
    status::summary(
        vaults
            .listed()
            .iter()
            .map(|open| VaultSync {
                vault: open.id.clone(),
                view: open
                    .sync_slot()
                    .as_ref()
                    .map_or_else(SyncView::local, Link::view),
            })
            .collect(),
    )
}

/// The vaults of the account on `server` (R-2.1), for Open from server and Link.
///
/// # Errors
/// As `accounts_devices`: `notSignedIn`, `signedOut`, `certificate`, `unavailable`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_server_vaults(
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Vec<ServerVault>, AccountsError> {
    let store = accounts.store();
    crate::accounts::blocking(move || Connection::open(store, &server)?.signed(AccountApi::vaults))
}

/// The open vault `vault` with no remote yet.
fn unconnected(vaults: &Vaults, vault: &str) -> Result<Arc<OpenVault>, AccountsError> {
    let open = vaults.get(vault).map_err(|e| core_error(&e))?;
    let remote = Remote::load(open.session().vault().fs().as_ref());
    match remote {
        Ok(None) => Ok(open),
        Ok(Some(remote)) => Err(error(
            "connected",
            format!("this vault already syncs with {}", remote.server),
        )),
        Err(e) => Err(io_error(&e)),
    }
}

/// Uploads the open vault `vault` to `server` as a new server vault named `name` (its own name
/// by default): §3.2 entry 1, §3.2a row 1. The server's id goes to `remote.json`; the vault keeps
/// its own. Then it syncs like every connected vault.
///
/// # Errors
/// `notFound` for a vault that is not open; `connected` for one with a remote; as
/// [`sync_server_vaults`] for the server; `unavailable`, `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_upload<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
    server: String,
    name: Option<String>,
) -> Result<VaultSync, AccountsError> {
    let open = unconnected(&vaults, &vault)?;
    let store = accounts.store();
    let name = name
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| open.summary().name);
    let local = open.session().vault().clone();
    let view = crate::accounts::blocking(move || {
        let connection = Connection::open(store.clone(), &server)?;
        let created = connection.signed(|api, token| api.create_vault(token, &name))?;
        let remote = Remote {
            server: connection.server().to_owned(),
            vault_id: created.id,
        };
        first_sync(&store, &local, &remote)
    })?;
    connect(&app, &open);
    Ok(VaultSync { vault, view })
}

/// Links the open vault `vault` to the server vault `vault_id` on `server` (§3.2 entry 3,
/// §3.2a row 7, R-3.4.34): when no file differs. Refused otherwise with the files that differ,
/// nothing written.
///
/// # Errors
/// `filesDiffer` with `paths`; `notFound`, `connected`; `accessLost` for a server vault the
/// account cannot reach; as [`sync_server_vaults`] for the server; `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_link<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
    server: String,
    vault_id: String,
) -> Result<VaultSync, AccountsError> {
    let open = unconnected(&vaults, &vault)?;
    let store = accounts.store();
    let local = open.session().vault().clone();
    let remote = Remote { server, vault_id };
    let view = crate::accounts::blocking(move || first_sync(&store, &local, &remote))?;
    connect(&app, &open);
    Ok(VaultSync { vault, view })
}

/// Whether the folder at `root` holds nothing.
fn is_empty(root: &Path) -> bool {
    std::fs::read_dir(root).is_ok_and(|mut d| d.next().is_none())
}

/// The config an opened server vault starts with: the server's own, else a new one named as the
/// server vault (as `allmend clone` does, R-3.3.63, with the name the server lists).
fn server_config(
    opened: &Opened,
    store: &AccountStore,
    name: &str,
) -> Result<Vec<u8>, AccountsError> {
    let failed = |e: TransportError| opened.failure(store, &SyncError::Transport(e));
    let (_, files) = opened.transport.manifest(None).map_err(failed)?;
    let config = vault_core::paths::VaultPath::new(CONFIG_PATH)
        .map_err(|e| error("internal", e.to_string()))?;
    match files.get(&WirePath::from_portable(&config)) {
        Some(hash) => opened.transport.get_blob(&hash).map_err(failed),
        None => Ok(VaultConfig::new(name, "UTC").to_toml().into_bytes()),
    }
}

/// Downloads the server vault `vault_id` on `server` into the empty folder `folder` the user
/// picked, and opens it (§3.2 entry 2, §3.2a rows 2 and 6): the server's config first, then the
/// first sync, as `allmend clone` does without copying any sign-in into the vault. A failure
/// before the first sync leaves the folder as empty as it was.
///
/// # Errors
/// `invalid` for a folder the user did not pick; `notEmpty` (field `folder`); `accessLost` for a
/// server vault the account cannot reach; as [`sync_server_vaults`] for the server; `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_open<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    server: String,
    vault_id: String,
    folder: String,
) -> Result<VaultSync, AccountsError> {
    let root = vaults
        .granted_folder(Path::new(&folder))
        .map_err(|e| core_error(&e).on("folder"))?;
    if !is_empty(&root) {
        return Err(error("notEmpty", format!("{} is not empty", root.display())).on("folder"));
    }
    let store = accounts.store();
    let device = vaults.device();
    let target = root.clone();
    let view = crate::accounts::blocking(move || {
        let connection = Connection::open(store.clone(), &server)?;
        let listed = connection.signed(AccountApi::vaults)?;
        let Some(server_vault) = listed.into_iter().find(|v| v.id == vault_id) else {
            return Err(error(
                "accessLost",
                "the account has no such vault on the server",
            ));
        };
        let remote = Remote {
            server: connection.server().to_owned(),
            vault_id,
        };
        let opened = Opened::new(&store, &remote)?;
        let config = server_config(&opened, &store, &server_vault.name)?;
        let fs = Arc::new(crate::core::native_fs_for(&target, device.as_ref()));
        let set_up = || -> Result<SyncView, AccountsError> {
            let path = vault_core::paths::VaultPath::new(CONFIG_PATH)
                .map_err(|e| error("internal", e.to_string()))?;
            fs.write_atomic(&path, &config).map_err(|e| io_error(&e))?;
            let env = crate::core::vault_env().map_err(|e| core_error(&e))?;
            let vault = Vault::open(fs.clone(), env).map_err(|e| io_error(&e))?;
            first_sync(&store, &vault, &remote)
        };
        set_up().inspect_err(|_| undo_open(&target))
    })?;
    let open = vaults
        .open_granted(&root, Some(app.clone()), None)
        .map_err(|e| core_error(&e))?;
    crate::menu::refresh(&app);
    Ok(VaultSync {
        vault: open.id.clone(),
        view,
    })
}

/// Empties the folder an Open from server set up and could not finish: only its `.allmend/`,
/// and only when that is all the folder holds, so nothing else is ever removed.
fn undo_open(root: &Path) {
    let dot = root.join(vault_core::paths::VAULT_DIR);
    let only_ours = std::fs::read_dir(root)
        .is_ok_and(|entries| entries.filter_map(Result::ok).all(|e| e.path() == dot));
    if only_ours && let Err(e) = std::fs::remove_dir_all(&dot) {
        tracing::warn!("could not remove the unfinished vault's `.allmend`: {e}");
    }
}

/// Disconnects the open vault `vault` from its server (§3.2): its sync stops, `remote.json` and
/// the sync state go, every file stays and the server vault is untouched. It is then on this
/// device only.
///
/// # Errors
/// `notFound` for a vault that is not open; `notConnected` for one with no remote; `io`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_disconnect<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<(), AccountsError> {
    let open = vaults.get(&vault).map_err(|e| core_error(&e))?;
    let local = open.session().vault().clone();
    if Remote::load(local.fs().as_ref())
        .map_err(|e| io_error(&e))?
        .is_none()
    {
        return Err(error("notConnected", "this vault is on this device only"));
    }
    crate::accounts::blocking(|| {
        let mut slot = open.sync_slot();
        if let Some(mut link) = slot.take() {
            link.stop();
        }
        let done = vault_core::sync::disconnect(local.fs().as_ref()).map_err(|e| io_error(&e));
        *slot = Some(Link::idle(SyncView::local()));
        done
    })?;
    publisher(&app)(&vault, &SyncView::local());
    Ok(())
}

/// The server internal errors the UI reports go to (R-3.8.18): the first open vault's on a server
/// where this computer is signed in, with that sign-in.
fn report_target<R: Runtime>(app: &AppHandle<R>) -> Option<(String, Credentials)> {
    let store = app.state::<Accounts>().store();
    app.state::<Vaults>()
        .listed()
        .iter()
        .filter_map(|open| server_of(open))
        .find_map(|server| store.load(&server).map(|(c, _)| (server, c)))
}

/// A report's `operation` as the server takes it: 1 to 64 of `A-Z a-z 0-9 _ . : -`, anything
/// else `-`.
#[must_use]
pub fn report_operation(operation: &str) -> String {
    let cleaned: String = operation
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_.:-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "unknown".to_owned()
    } else {
        cleaned
    }
}

/// The platform a report names (R-3.8.18).
#[must_use]
pub fn report_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        "ios" => "ios",
        "android" => "android",
        _ => "linux",
    }
}

/// An internal error the UI hit (`PlatformApi.reportError`, R-3.6.35): sent to the server of the
/// first open vault on a server this computer is signed in to (R-3.8.18), else, or when that
/// fails, into the shell's log. Only `internal` errors are reported; the sending runs on a thread
/// of its own, so the UI never waits for it.
pub fn report_client_error<R: Runtime>(
    app: &AppHandle<R>,
    code: &str,
    operation: &str,
    detail: &str,
) {
    if code != "internal" {
        return;
    }
    let Some((server, credentials)) = report_target(app) else {
        crate::commands::log_client_error(code, operation, detail);
        return;
    };
    let store = app.state::<Accounts>().store();
    let report = ClientErrorReport {
        code: code.to_owned(),
        operation: report_operation(operation),
        detail: detail
            .chars()
            .take(crate::commands::CLIENT_ERROR_DETAIL_MAX)
            .collect(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        platform: report_platform().to_owned(),
    };
    let (operation, detail) = (operation.to_owned(), detail.to_owned());
    std::thread::spawn(move || {
        let pinned = store.server(&server).ok().and_then(|e| e.certificate);
        let sent = tls::client(&server, pinned, account::ACCOUNT_TIMEOUT)
            .map_err(|e| e.clone())
            .and_then(|(client, _)| {
                AccountApi::new(&server, client)
                    .report_error(&credentials.token, &report)
                    .map_err(|e| e.to_string())
            });
        if let Err(why) = sent {
            tracing::info!("the server was not told of a client error: {why}");
            crate::commands::log_client_error("internal", &operation, &detail);
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn r_3_8_18_an_operation_is_cleaned_for_the_server() {
        assert_eq!(report_operation("queryTasks"), "queryTasks");
        assert_eq!(report_operation("core.read:note_1-2"), "core.read:note_1-2");
        assert_eq!(report_operation("read note/ä"), "read-note--");
        assert_eq!(report_operation(""), "unknown");
        assert_eq!(report_operation(&"x".repeat(100)).len(), 64);
    }

    #[test]
    fn r_3_8_18_the_platform_is_one_the_server_takes() {
        assert!(["linux", "macos", "windows", "ios", "android"].contains(&report_platform()));
    }

    proptest! {
        #[test]
        fn r_3_8_18_every_operation_is_one_the_server_takes(operation in ".{0,200}") {
            let cleaned = report_operation(&operation);
            prop_assert!((1..=64).contains(&cleaned.len()));
            prop_assert!(cleaned.chars().all(|c| c.is_ascii_alphanumeric() || "_.:-".contains(c)));
        }
    }
}
