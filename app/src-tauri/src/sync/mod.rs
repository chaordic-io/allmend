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

pub mod claims;
pub mod people;
pub mod status;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use vault_core::session::ApiError;
use vault_core::sync::account::{
    self, AccountApi, AccountStore, AgentTokens, ClientErrorReport, ConnectAgent, Credentials,
    ServerVault,
};
use vault_core::sync::wire::{DeviceId, VaultId, VaultPath as WirePath};
use vault_core::sync::{
    EVENT_SILENCE, HttpTransport, LinkError, Remote, RoundFailure, RunnerOptions, SyncClient,
    SyncError, SyncOptions, SyncRunner, SyncTransport, TransportError,
};
use vault_core::vault::{CONFIG_PATH, Fs, Vault, VaultConfig};

use crate::accounts::{self, Accounts, AccountsError, Connection, tls};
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
    /// The client of the vault's runner while it runs: claims go through it (R-3.4.30).
    client: Arc<Mutex<Option<Arc<SyncClient>>>>,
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
            client: Arc::new(Mutex::new(None)),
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

    /// The client of the vault's runner, while it runs: none on this device only, signed out,
    /// or before the vault's sync started.
    #[must_use]
    pub fn client(&self) -> Option<Arc<SyncClient>> {
        self.client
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

/// The vault's own files couldn't be read or written on this computer: `vaultIo`, not the
/// accounts' `io`, which is about the sign-in kept in the keychain (R-3.6.10).
fn io_error(e: &dyn std::fmt::Display) -> AccountsError {
    error("vaultIo", e.to_string())
}

fn core_error(e: &ApiError) -> AccountsError {
    let message = e.message.clone();
    match e.code {
        "notFound" => error("notFound", message),
        "invalid" => error("invalid", message),
        _ => error("vaultIo", message),
    }
}

/// A server vault's sync API as this computer reaches it: the transport, the sign-in it uses and
/// what the certificate check found.
struct Opened {
    server: String,
    credentials: Credentials,
    transport: Arc<HttpTransport>,
    /// The transport rounds and claims go through: `transport`, with each local agent's own
    /// token for that agent's pushes where one is kept (R-3.4.36).
    agents: Arc<dyn SyncTransport>,
    seen: tls::Seen,
}

impl Opened {
    /// The sync API of `remote`'s vault with the sign-in this computer holds for its server.
    fn new(store: &AccountStore, remote: &Remote) -> Result<Self, AccountsError> {
        let (server, pinned) = accounts::address(store, &remote.server)?;
        let credentials = accounts::credentials(store, &server)?;
        let (client, seen) = tls::client(&server, pinned.clone(), ROUND_TIMEOUT)
            .map_err(|e| error("internal", e))?;
        let (stream, _) = tls::client(&server, pinned.clone(), EVENT_SILENCE)
            .map_err(|e| error("internal", e))?;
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
        let agents = Arc::new(AgentTokens::new(
            Arc::clone(&transport) as Arc<dyn SyncTransport>,
            store.clone(),
            &server,
            &remote.vault_id,
            agent_connect(&transport),
        ));
        Ok(Self {
            server,
            credentials,
            transport,
            agents,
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
            Arc::clone(&self.agents),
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

    /// `view` with a certificate the app does not trust as its error, where it shows the server
    /// out of reach (R-3.4.33, R-3.4.35).
    fn with_certificate(&self, mut view: SyncView) -> SyncView {
        if matches!(view.state, SyncState::Offline { reason: None, .. })
            && let Some(problem) = self.certificate()
        {
            view.state = SyncState::Error {
                message: problem.describe(),
                code: Some("certificate"),
            };
        }
        view
    }

    /// Forgets this sign-in when the server no longer takes it (401), unless another sign-in has
    /// replaced it since (R-3.4.32).
    fn forget_if_refused(&self, store: &AccountStore, e: &SyncError) {
        if !matches!(e, SyncError::Transport(TransportError::Unauthorized)) {
            return;
        }
        if let Err(error) = accounts::forget_refused(store, &self.server, &self.credentials.token) {
            tracing::warn!("forgetting the refused sign-in failed: {error}");
        }
    }

    /// A failed request or round as the UI words it.
    fn failure(&self, store: &AccountStore, e: &SyncError) -> AccountsError {
        self.forget_if_refused(store, e);
        match self.certificate() {
            Some(problem) => accounts::certificate_error(&problem),
            None => sync_error(e),
        }
    }
}

/// How the app reaches `device`'s server vault with a local agent's own token (R-3.4.36): the
/// device's clients, so over the app's TLS with the certificate accepted for the server
/// (R-3.4.33), and in the device's round trace (R-3.4.28).
fn agent_connect(device: &Arc<HttpTransport>) -> ConnectAgent {
    let device = Arc::clone(device);
    Arc::new(move |token: &str| Ok(Arc::new(device.with_token(token)) as Arc<dyn SyncTransport>))
}

/// The files that differ between a vault and the server vault it was to be linked to
/// (R-3.4.34).
fn files_differ(paths: &[String]) -> AccountsError {
    let mut refused = error(
        "filesDiffer",
        format!(
            "{} file(s) differ between this vault and the server vault",
            paths.len()
        ),
    );
    refused.paths = Some(paths.to_vec());
    refused
}

/// A failed request or round as the UI words it (R-3.6.35): what the server, the network or the
/// files answered is an expected outcome with a code of its own; `internal`, which the UI reports
/// as a bug, only for an answer the app cannot understand (E9).
fn sync_error(e: &SyncError) -> AccountsError {
    let message = e.to_string();
    match e {
        SyncError::Transport(t) => match t {
            TransportError::Unauthorized => accounts::signed_out_error(),
            TransportError::Forbidden => error("accessLost", message),
            TransportError::Offline(_) => error("unavailable", message),
            // A local agent's own token was refused (R-3.4.36): its sign-in needs renewing.
            TransportError::Server { .. } if account::is_agent_token_refused(t) => {
                error("agentSignIn", message)
            }
            TransportError::Server { .. } if t.is_quota_exceeded() => quota_error(message),
            TransportError::Server { .. } if t.is_transient() => error("unavailable", message),
            TransportError::Server { .. } => error("refused", message),
            TransportError::Protocol(_) => error("internal", message),
        },
        SyncError::ReadOnly => error("accessLost", message),
        SyncError::Quota => quota_error(message),
        SyncError::Busy(_) | SyncError::Locked | SyncError::Unconfirmed(_) => {
            error("unavailable", message)
        }
        SyncError::Differ(paths) => files_differ(paths),
        SyncError::Vault(_) | SyncError::State(_) => error("vaultIo", message),
    }
}

/// A refusal past a quota of the account (403 `quota_exceeded`, R-3.8.21), as every other quota
/// refusal is worded: that limit of the account, never access lost (R-3.6.169).
fn quota_error(message: String) -> AccountsError {
    let mut refused = error("refused", message).on("quota");
    refused.server_code = Some(vault_core::sync::QUOTA_EXCEEDED.to_owned());
    refused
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
                | SyncError::Quota
        )
        // A local agent's own token refused (R-3.4.36): revoked or read-only, as the user chose.
        || matches!(e, SyncError::Transport(t) if account::is_agent_token_refused(t));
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
/// check fails, nor when the first round did not reach the server (that failure is returned); a
/// first round that failed after reaching it is finished by the runner.
fn first_sync(
    store: &AccountStore,
    vault: &Vault,
    remote: &Remote,
) -> Result<SyncView, AccountsError> {
    let opened = Opened::new(store, remote)?;
    let client = opened.client(vault.clone())?;
    let report = match client.link() {
        Ok(report) => Some(report),
        Err(LinkError::Round { error, reached }) => {
            log_round(&remote.vault_id, &opened.transport.trace_id(), &error);
            if !reached {
                return Err(opened.failure(store, &error));
            }
            opened.forget_if_refused(store, &error);
            None
        }
        Err(LinkError::Differ(paths)) => return Err(files_differ(&paths)),
        Err(LinkError::Unchecked(e)) => return Err(opened.failure(store, &e)),
    };
    let remote = Remote {
        server: opened.server.clone(),
        vault_id: remote.vault_id.clone(),
    };
    remote.save(vault.fs().as_ref()).map_err(|e| io_error(&e))?;
    Ok(first_view(&client, &opened.server, report.as_ref()))
}

/// Links `vault` to the new, empty server vault of `remote` that Upload made: the remote is
/// written first, then the first round runs. A round that fails, even before it reached the
/// server, leaves the vault linked, and its runner finishes the upload; the server vault never
/// stays behind unlinked, nor does a retry make another (assumed 2026-12-22, not confirmed;
/// review question app-shell#12). The first round tells `progress` how far its push has got
/// (files pushed, files to push; R-3.4.34). With `name` (an Upload under a name typed), the
/// vault is named so once the link is written: a rename that fails only leaves the vault under
/// its old name here, and never the server vault unlinked (review app-shell#1).
fn first_upload(
    store: &AccountStore,
    vault: &Vault,
    remote: &Remote,
    name: Option<&str>,
    progress: impl Fn(usize, usize) + Send + Sync + 'static,
) -> Result<SyncView, AccountsError> {
    let opened = Opened::new(store, remote)?;
    let client = opened.client(vault.clone())?.with_push_progress(progress);
    let remote = Remote {
        server: opened.server.clone(),
        vault_id: remote.vault_id.clone(),
    };
    // Any sync state the folder still holds (another server's, left by a disconnect that failed
    // part way) goes before the remote is written: the link drops it too, but only once its
    // first request got through, and the runner must never round the new server vault with
    // another's bases (R-3.4.34).
    vault_core::sync::disconnect(vault.fs().as_ref()).map_err(|e| io_error(&e))?;
    remote.save(vault.fs().as_ref()).map_err(|e| io_error(&e))?;
    if let Some(name) = name
        && let Err(e) = vault_core::sync::name_vault(vault, name)
    {
        // Expected on a full or read-only disk; the server vault has the name already.
        tracing::warn!("the uploaded vault keeps its old name here: {e}");
    }
    let report = match client.link() {
        Ok(report) => Some(report),
        Err(e) => {
            let error = match e {
                LinkError::Round { error, .. } | LinkError::Unchecked(error) => error,
                LinkError::Differ(paths) => SyncError::Differ(paths),
            };
            log_round(&remote.vault_id, &opened.transport.trace_id(), &error);
            opened.forget_if_refused(store, &error);
            None
        }
    };
    Ok(opened.with_certificate(first_view(&client, &opened.server, report.as_ref())))
}

/// Everything a vault's sync thread needs.
struct Driver {
    vault_id: String,
    vault: Vault,
    remote: Remote,
    store: AccountStore,
    view: Arc<Mutex<SyncView>>,
    client: Arc<Mutex<Option<Arc<SyncClient>>>>,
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
        // Kept across the changes, so each count reads only the files that changed.
        let count = vault_core::sync::WaitingCount::new(self.vault.clone());
        let show = || {
            let pending = count.count().unwrap_or(0);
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
        *self.client.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&client));
        let runner = SyncRunner::start(Arc::clone(&client), RunnerOptions::default());
        let mut report = None;
        let mut at = None;
        let mut seen: Option<(vault_core::sync::SyncStatus, Option<i64>)> = None;
        let mut refused = false;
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
                Ok(Err(RoundFailure { error: e, held })) => {
                    log_round(&self.vault_id, &opened.transport.trace_id(), &e);
                    // Only local agents wait (R-3.4.36): the round's files left out, handed over
                    // with its error, are shown all the same (R-3.4.22), and the view is drawn
                    // again for them.
                    if let Some(held) = held.map(|held| *held)
                        && report.as_ref() != Some(&held)
                    {
                        report = Some(held);
                        seen = None;
                    }
                    if matches!(e, SyncError::Transport(TransportError::Unauthorized)) {
                        // The server no longer takes the sign-in: it is forgotten here, and every
                        // vault of the server shows signed out (R-3.4.32).
                        opened.forget_if_refused(&self.store, &e);
                        (self.reconnect)(opened.server.clone());
                        refused = true;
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
            let view = SyncView::from_client(&status, &opened.server, report.as_ref(), at, || {
                client.waiting().unwrap_or(0)
            });
            self.show(opened.with_certificate(view));
        }
        // Claims no longer go through it (R-3.4.30): stopped or signed out.
        *self.client.lock().unwrap_or_else(PoisonError::into_inner) = None;
        // Signed out, this vault shows it itself rather than wait to be connected again: the
        // vault may not be listed yet, and then nothing would (R-3.4.35). A sign-in that replaced
        // the refused one meanwhile connects the vault again instead.
        if refused && self.store.load(&opened.server).is_none() {
            drop(runner);
            self.signed_out(signals, &server);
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
        client: Arc::clone(&link.client),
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
    let store = app.state::<Accounts>().store();
    connect_with(open, store, publisher(app), reconnector(app));
}

/// [`connect`] with the sign-ins of `store`, telling its state to `publish`. It waits for a
/// connect, disconnect or close in progress on the vault, and links nothing once the vault was
/// closed: a connect can never run beside a disconnect, nor link a closed vault.
fn connect_with(open: &OpenVault, store: AccountStore, publish: Publish, reconnect: Reconnect) {
    let vault = open.session().vault().clone();
    let _serial = open.relinking();
    if open.closed() {
        return;
    }
    relink(
        || open.sync_slot(),
        || start(&open.id, vault, store, publish, reconnect),
    );
}

/// Disconnects `open` ([`sync_disconnect`]): its link stops, then the remote and the sync state
/// go, and the link is idle on this device only, with no connect or close in between.
fn disconnect_open(open: &OpenVault) -> Result<(), AccountsError> {
    let local = open.session().vault().clone();
    let remove = || vault_core::sync::disconnect(local.fs().as_ref()).map_err(|e| io_error(&e));
    let _serial = open.relinking();
    if open.closed() {
        // Closed meanwhile: nothing syncs it any more, and nothing is linked again.
        return remove();
    }
    let mut done = Ok(());
    relink(
        || open.sync_slot(),
        || {
            done = remove();
            Link::idle(SyncView::local())
        },
    );
    done
}

/// Replaces the link in `slot` with the one `next` makes once the old one stopped. Each link is
/// stopped outside the lock: stopping waits for the round in progress, which may take minutes,
/// and the window's focus (on the main thread), the watcher and the status read take the same
/// lock (as [`OpenVault`]'s own stop does). The callers hold [`OpenVault::relinking`] across it,
/// so replacements never interleave.
fn relink<'a>(
    slot: impl Fn() -> std::sync::MutexGuard<'a, Option<Link>>,
    next: impl FnOnce() -> Link,
) {
    let old = slot().take();
    drop(old);
    let link = next();
    // A link another connect installed meanwhile is stopped outside the lock too.
    let replaced = slot().replace(link);
    drop(replaced);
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

/// A server vault as Open from server and Link list it: with the open vault on this computer
/// that syncs with it, if one does (R-3.6.170; the product owner, 2026-12-26).
#[derive(Debug, Clone, serde::Serialize)]
pub struct ListedServerVault {
    /// The server vault, as the server lists it.
    #[serde(flatten)]
    pub vault: ServerVault,
    /// The id of the open vault here that syncs with it, if one does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

/// The vaults of the account on `server` (R-2.1), for Open from server and Link, each with the
/// open vault here whose `remote.json` names it on that server: Open from server shows it open
/// and goes to it instead of downloading it again (R-3.6.170).
///
/// # Errors
/// As `accounts_devices`: `notSignedIn`, `signedOut`, `certificate`, `unavailable`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_server_vaults(
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Vec<ListedServerVault>, AccountsError> {
    let store = accounts.store();
    let open = vaults.listed();
    let canonical = account::server_url(&server).ok();
    let listed = crate::accounts::blocking(move || {
        Connection::open(store, &server)?.signed(AccountApi::vaults)
    })?;
    Ok(listed
        .into_iter()
        .map(|vault| {
            let here = open.iter().find(|o| {
                Remote::load(o.session().vault().fs().as_ref())
                    .ok()
                    .flatten()
                    .is_some_and(|remote| {
                        remote.vault_id == vault.id
                            && account::server_url(&remote.server).ok() == canonical
                    })
            });
            ListedServerVault {
                open: here.map(|o| o.id.clone()),
                vault,
            }
        })
        .collect())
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
/// by default): §3.2 entry 1, §3.2a row 1. The server's id goes to `remote.json` ([`first_upload`]);
/// the vault keeps its own. While the first round pushes, the vault's `syncStatus` events say
/// how many of its files are on the server ("Uploading N of M files", R-3.4.34, R-3.6.170). Then
/// it syncs like every connected vault.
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
    let publish = publisher(&app);
    let id = vault.clone();
    let view = crate::accounts::blocking(move || {
        let connection = Connection::open(store.clone(), &server)?;
        let created = connection.signed(|api, token| api.create_vault(token, &name))?;
        let remote = Remote {
            server: connection.server().to_owned(),
            vault_id: created.id,
        };
        let server = remote.server.clone();
        let progress = move |done, total| {
            publish(&id, &SyncView::uploading(&server, done, total));
        };
        // A name typed names the vault too, once it is linked, and its first round takes it
        // to the server.
        first_upload(&store, &local, &remote, Some(&name), progress)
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

/// The empty folder `folder` the user picked, for a vault that comes from a server: Open from
/// server, and New vault (docs/proposals/open-vaults-and-unknown-projects.md §3).
fn empty_new_folder(vaults: &Vaults, folder: &str) -> Result<PathBuf, AccountsError> {
    let root = vaults
        .new_vault_folder(Path::new(folder))
        .map_err(|e| core_error(&e).on("folder"))?;
    if !is_empty(&root) {
        return Err(error("notEmpty", format!("{} is not empty", root.display())).on("folder"));
    }
    Ok(root)
}

/// Whether a New vault (docs/proposals/open-vaults-and-unknown-projects.md §3) can be made in
/// `folder`: the page then opens it there, made as every new vault is, and uploads it. Nothing
/// is written.
///
/// # Errors
/// As [`sync_open`] refuses its folder: `invalid` for a folder the user did not pick, or one
/// inside a vault or holding one (R-3.6.28); `notEmpty` (field `folder`).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn sync_check_new_folder(
    vaults: State<'_, Vaults>,
    folder: String,
) -> Result<(), AccountsError> {
    empty_new_folder(&vaults, &folder).map(|_| ())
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
/// `invalid` for a folder the user did not pick, or one inside a vault or holding one (R-3.6.28);
/// `notEmpty` (field `folder`); `accessLost` for a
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
    let root = empty_new_folder(&vaults, &folder)?;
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
            let view = first_sync(&store, &vault, &remote)?;
            name_opened(&vault, &server_vault.name);
            Ok(view)
        };
        set_up_or_undo(&target, set_up)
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

/// Names a vault opened from the server as the server lists it, at best: the files are in and
/// linked by then, so a rename that cannot be written leaves it under its config's name rather
/// than failing an Open that worked (review app-shell#2).
fn name_opened(vault: &Vault, listed: &str) {
    if let Err(e) = vault_core::sync::name_as_listed(vault, listed) {
        // Expected on a full or read-only disk; nothing is lost.
        tracing::warn!("the opened vault keeps its config's name: {e}");
    }
}

/// `set_up` of a vault in the empty folder `root`; when it fails, the folder is left as it was
/// ([`undo_open`], R-3.4.34).
fn set_up_or_undo<T>(
    root: &Path,
    set_up: impl FnOnce() -> Result<T, AccountsError>,
) -> Result<T, AccountsError> {
    set_up().inspect_err(|_| undo_open(root))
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
    crate::accounts::blocking(|| disconnect_open(&open))?;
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
/// fails, into the shell's log. Only `internal` errors are reported; finding the server and
/// sending run on a thread of its own, so the UI never waits for them.
pub fn report_client_error<R: Runtime>(
    app: &AppHandle<R>,
    code: &str,
    operation: &str,
    detail: &str,
) {
    if code != "internal" {
        return;
    }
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
    let app = app.clone();
    // The target is found on this thread too: it reads every vault's `remote.json`, the keychain
    // and the credentials file under its lock, which the CLI may hold, and the command runs on
    // the main thread.
    std::thread::spawn(move || {
        let Some((server, credentials)) = report_target(&app) else {
            crate::commands::log_client_error("internal", &operation, &detail);
            return;
        };
        let store = app.state::<Accounts>().store();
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

    /// R-3.6.35, E9: expected sync outcomes get codes of their own; `internal`, which the UI
    /// reports as a bug, only for an answer the app cannot understand.
    #[test]
    fn r_3_6_35_sync_failures_get_the_codes_the_ui_words() {
        let code = |e: SyncError| sync_error(&e).code;
        let server = |status: u16| {
            SyncError::Transport(TransportError::Server {
                status,
                code: "x".to_owned(),
            })
        };
        assert_eq!(code(TransportError::Unauthorized.into()), "signedOut");
        assert_eq!(code(TransportError::Forbidden.into()), "accessLost");
        assert_eq!(code(SyncError::ReadOnly), "accessLost");
        // R-3.6.169 (regression, task app-sync/42): a round past the storage quota is the quota.
        for quota in [
            SyncError::Quota,
            SyncError::Transport(TransportError::Server {
                status: 403,
                code: "quota_exceeded".to_owned(),
            }),
        ] {
            let e = sync_error(&quota);
            assert_eq!(
                (e.code, e.field.as_deref(), e.server_code.as_deref()),
                ("refused", Some("quota"), Some("quota_exceeded"))
            );
        }
        assert_eq!(
            code(TransportError::Offline("down".to_owned()).into()),
            "unavailable"
        );
        assert_eq!(code(server(503)), "unavailable");
        assert_eq!(code(server(429)), "unavailable");
        assert_eq!(code(server(413)), "refused");
        assert_eq!(code(server(422)), "refused");
        assert_eq!(code(SyncError::Busy("a.md".to_owned())), "unavailable");
        assert_eq!(code(SyncError::Locked), "unavailable");
        assert_eq!(
            code(SyncError::Unconfirmed("a.md".to_owned())),
            "unavailable"
        );
        assert_eq!(
            code(TransportError::Protocol("garbled".to_owned()).into()),
            "internal"
        );
        let differ = sync_error(&SyncError::Differ(vec![
            "a.md".to_owned(),
            "b.md".to_owned(),
        ]));
        assert_eq!(differ.code, "filesDiffer");
        assert_eq!(
            differ.paths,
            Some(vec!["a.md".to_owned(), "b.md".to_owned()])
        );
    }

    /// Regression (review app-shell#2), E9: a round refused for a local agent's own token (a
    /// token the user revoked, R-3.4.36) is an expected outcome, logged at info with its trace,
    /// never as a warning; an unexpected failure still warns.
    #[test]
    fn r_3_4_36_a_refused_agent_token_is_no_warning() {
        // What `log_round` logs for a round that failed with `e`, at info and above.
        let logged = |trace: &str, e: SyncError| {
            let logs = test_support::LogBuffer::default();
            let writer = logs.clone();
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::INFO)
                .with_writer(move || writer.clone())
                .finish();
            tracing::subscriber::with_default(subscriber, || log_round("v1", trace, &e));
            logs.text()
        };
        let server = |status: u16, code: &str| {
            SyncError::Transport(TransportError::Server {
                status,
                code: code.to_owned(),
            })
        };
        let text = logged("trace-1", server(401, account::AGENT_TOKEN_REFUSED));
        assert_eq!(
            test_support::warn_log_lines(&text),
            Vec::<&str>::new(),
            "{text}"
        );
        assert!(text.contains("trace-1"), "{text}");
        test_support::assert_one_warning(
            &logged("trace-2", server(422, "invalid_path")),
            "trace-2",
        );
    }

    /// Regression (review app-ui-core#1): the vault's own files failing is `vaultIo`, which the
    /// UI words as the vault's files; never `io`, which it words as the sign-in in the keychain.
    #[test]
    fn r_3_6_10_the_vaults_files_failing_is_not_the_sign_in_failing() {
        let state = vault_core::sync::StateError::Corrupt("garbled".to_owned());
        assert_eq!(sync_error(&SyncError::State(state)).code, "vaultIo");
        assert_eq!(io_error(&"disk full").code, "vaultIo");
        assert_eq!(core_error(&ApiError::not_found("gone")).code, "notFound");
        assert_eq!(core_error(&ApiError::invalid("bad")).code, "invalid");
        assert_eq!(core_error(&ApiError::io("disk full")).code, "vaultIo");
    }

    /// Regression (review app-shell#2): replacing a vault's link stops the old one outside the
    /// lock, so the window's focus, the watcher and the status read never wait for its round.
    #[test]
    fn r_3_4_35_a_link_is_stopped_outside_its_lock() {
        let slot: Mutex<Option<Link>> = Mutex::new(None);
        let release = Arc::new(AtomicBool::new(false));
        let mut old = Link::idle(SyncView::local());
        let stopping = Arc::clone(&old.stop);
        let wait = Arc::clone(&release);
        old.thread = Some(std::thread::spawn(move || {
            while !wait.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        *slot.lock().unwrap() = Some(old);
        std::thread::scope(|scope| {
            let relinking = scope.spawn(|| {
                relink(
                    || slot.lock().unwrap(),
                    || Link::idle(SyncView::of(SyncState::Syncing, None)),
                );
            });
            while !stopping.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let free = (0..100).any(|_| {
                let free = slot.try_lock().is_ok();
                if !free {
                    std::thread::sleep(Duration::from_millis(10));
                }
                free
            });
            release.store(true, Ordering::SeqCst);
            relinking.join().unwrap();
            assert!(free, "the slot stayed locked while the old link stopped");
        });
        let state = slot.lock().unwrap().as_ref().map(|l| l.view().state);
        assert_eq!(state, Some(SyncState::Syncing));
    }

    /// A link in a slot whose stop waits until `release` is set, and the flag that tells it is
    /// being stopped.
    fn stalled_link(release: &Arc<AtomicBool>) -> (Link, Arc<AtomicBool>) {
        let mut link = Link::idle(SyncView::local());
        let stopping = Arc::clone(&link.stop);
        let wait = Arc::clone(release);
        link.thread = Some(std::thread::spawn(move || {
            while !wait.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        (link, stopping)
    }

    /// Waits until `flag` is set.
    fn until(flag: &AtomicBool) {
        while !flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// An open vault with a remote and the sync state of its earlier rounds, and a store with no
    /// sign-in, whose folders live as long as the returned guards.
    fn connected_vault() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        OpenVault,
        AccountStore,
    ) {
        let folder = tempfile::tempdir().unwrap();
        let open = OpenVault::for_tests(folder.path());
        let fs = crate::core::native_fs_for(folder.path(), None);
        Remote {
            server: "https://sync.example.org".to_owned(),
            vault_id: "v1".to_owned(),
        }
        .save(&fs)
        .unwrap();
        stale_state(&fs);
        let config = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(config.path().to_path_buf()));
        (folder, config, open, store)
    }

    /// Sync state from earlier rounds.
    fn stale_state(fs: &dyn Fs) {
        vault_core::sync::SyncState {
            format: 1,
            rev: vault_core::sync::wire::Rev::new(7).unwrap(),
            ..vault_core::sync::SyncState::default()
        }
        .save(fs)
        .unwrap();
    }

    /// Whether `folder` holds sync state.
    fn has_state(folder: &Path) -> bool {
        folder.join(vault_core::sync::STATE_PATH).exists()
    }

    /// A publisher that keeps what it is told.
    fn heard() -> (Publish, Arc<Mutex<Vec<SyncView>>>) {
        let shown: Arc<Mutex<Vec<SyncView>>> = Arc::default();
        let heard = Arc::clone(&shown);
        let publish: Publish =
            Arc::new(move |_, view: &SyncView| heard.lock().unwrap().push(view.clone()));
        (publish, shown)
    }

    /// Regression (review delta1#1): a connect that comes while a disconnect stops the vault's
    /// link waits for the disconnect, then finds no remote and links nothing: no runner on the
    /// disconnected vault, no sync state left behind.
    #[test]
    fn r_3_4_35_a_connect_waits_for_a_disconnect_in_progress() {
        let (folder, _config, open, store) = connected_vault();
        let release = Arc::new(AtomicBool::new(false));
        let (old, stopping) = stalled_link(&release);
        *open.sync_slot() = Some(old);
        let (publish, shown) = heard();
        std::thread::scope(|scope| {
            let disconnecting = scope.spawn(|| disconnect_open(&open));
            until(&stopping);
            let connecting =
                scope.spawn(|| connect_with(&open, store.clone(), publish, Arc::new(|_| {})));
            std::thread::sleep(Duration::from_millis(300));
            let waited = !connecting.is_finished();
            release.store(true, Ordering::SeqCst);
            disconnecting.join().unwrap().unwrap();
            connecting.join().unwrap();
            assert!(waited, "the connect ran beside the disconnect");
        });
        assert_eq!(
            open.sync_slot().as_ref().map(Link::view),
            Some(SyncView::local())
        );
        assert!(open.sync_slot().as_ref().unwrap().thread.is_none());
        assert!(
            shown.lock().unwrap().is_empty(),
            "{:?}",
            shown.lock().unwrap()
        );
        let fs = crate::core::native_fs_for(folder.path(), None);
        assert_eq!(Remote::load(&fs).unwrap(), None);
        assert!(!has_state(folder.path()));
    }

    /// Regression (review delta1#1): a close waits for a connect in progress and then stops what
    /// it linked; a connect after the close links nothing.
    #[test]
    fn r_3_4_35_a_closed_vault_is_never_linked_again() {
        let (_folder, _config, open, store) = connected_vault();
        let release = Arc::new(AtomicBool::new(false));
        let (old, stopping) = stalled_link(&release);
        *open.sync_slot() = Some(old);
        let (publish, _) = heard();
        std::thread::scope(|scope| {
            let connecting = scope.spawn(|| {
                connect_with(&open, store.clone(), Arc::clone(&publish), Arc::new(|_| {}));
            });
            until(&stopping);
            let closing = scope.spawn(|| open.stop());
            std::thread::sleep(Duration::from_millis(300));
            let waited = !closing.is_finished();
            release.store(true, Ordering::SeqCst);
            connecting.join().unwrap();
            closing.join().unwrap();
            assert!(waited, "the close ran beside the connect");
        });
        assert!(open.sync_slot().is_none(), "a closed vault stays linked");

        let (later, shown) = heard();
        connect_with(&open, store, later, Arc::new(|_| {}));
        assert!(
            open.sync_slot().is_none(),
            "a closed vault was linked again"
        );
        assert!(shown.lock().unwrap().is_empty());
    }

    /// Regression (review delta1#2): an Upload whose first request fails, in a folder that still
    /// holds another server's sync state, leaves none of it behind: the runner rounds the new
    /// server vault from scratch (R-3.4.34).
    #[test]
    fn r_3_4_34_an_upload_that_fails_at_once_drops_stale_sync_state() {
        // A local server that is not there: the first request fails.
        let (_config, store, url) = unreachable_server();
        let folder = tempfile::tempdir().unwrap();
        let open = OpenVault::for_tests(folder.path());
        let vault = open.session().vault().clone();
        stale_state(vault.fs().as_ref());
        let remote = Remote {
            server: url,
            vault_id: "new-vault".to_owned(),
        };
        // The vault stays linked, for its runner to finish the upload.
        first_upload(&store, &vault, &remote, None, |_, _| {}).unwrap();
        assert_eq!(Remote::load(vault.fs().as_ref()).unwrap(), Some(remote));
        assert!(
            !has_state(folder.path()),
            "the earlier server's state stayed"
        );
    }

    /// A device signed in to a local server that is not there, so the first request fails.
    fn unreachable_server() -> (tempfile::TempDir, AccountStore, String) {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let url = format!("http://127.0.0.1:{port}");
        let config = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(config.path().to_path_buf()));
        let credentials = Credentials {
            token: "t".to_owned(),
            device_id: "d1".to_owned(),
            device_name: "desk".to_owned(),
        };
        store.store(&url, &credentials).unwrap();
        (config, store, url)
    }

    /// Regression (review app-shell#1; R-3.4.34): an Upload under a name typed renamed the
    /// vault before its link was written, so a rename that failed left the new server vault
    /// unlinked. The link is written first; the name follows it, and a rename that cannot be
    /// written leaves the vault linked under its old name.
    #[cfg(unix)]
    #[test]
    fn r_3_4_34_an_upload_whose_rename_fails_still_links_the_server_vault() {
        use std::os::unix::fs::PermissionsExt;
        let (_config, store, url) = unreachable_server();
        let remote = Remote {
            server: url,
            vault_id: "new-vault".to_owned(),
        };
        // A disk that takes the rename: the vault is named as typed.
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        first_upload(&store, &vault, &remote, Some("Notes"), |_, _| {}).unwrap();
        assert_eq!(vault.config().name, "Notes");
        assert_eq!(
            Remote::load(vault.fs().as_ref()).unwrap(),
            Some(remote.clone())
        );
        // `config.toml` cannot be written (its folder read-only): still linked.
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        let dot = folder.path().join(vault_core::paths::VAULT_DIR);
        std::fs::create_dir_all(dot.join("local")).unwrap();
        std::fs::set_permissions(&dot, std::fs::Permissions::from_mode(0o555)).unwrap();
        let linked = first_upload(&store, &vault, &remote, Some("Notes"), |_, _| {});
        std::fs::set_permissions(&dot, std::fs::Permissions::from_mode(0o755)).unwrap();
        linked.unwrap();
        assert_eq!(Remote::load(vault.fs().as_ref()).unwrap(), Some(remote));
        assert_eq!(vault.config().name, "V");
    }

    /// Regression (review app-shell#2): a rename to the server's name that failed after the
    /// download failed the whole Open, leaving a linked folder a retry refused. It is a display
    /// fix only: the vault keeps its config's name, and the Open goes on.
    #[cfg(unix)]
    #[test]
    fn r_3_4_34_an_opened_vault_whose_rename_fails_still_opens() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        name_opened(&vault, "Shared");
        assert_eq!(vault.config().name, "Shared");
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        let dot = folder.path().join(vault_core::paths::VAULT_DIR);
        std::fs::set_permissions(&dot, std::fs::Permissions::from_mode(0o555)).unwrap();
        let opened = set_up_or_undo(folder.path(), || -> Result<(), AccountsError> {
            name_opened(&vault, "Elsewhere");
            Ok(())
        });
        std::fs::set_permissions(&dot, std::fs::Permissions::from_mode(0o755)).unwrap();
        opened.unwrap();
        assert_eq!(vault.config().name, "V");
        assert!(dot.join("config.toml").is_file(), "nothing undone");
    }

    /// R-3.4.34: an Open from server that fails leaves the folder as it was: the `.allmend` it
    /// made goes, and only when the folder holds nothing else.
    #[test]
    fn r_3_4_34_a_failed_open_from_server_leaves_the_folder_as_it_was() {
        let failed = |root: &Path| {
            set_up_or_undo(root, || -> Result<(), AccountsError> {
                std::fs::create_dir_all(root.join(".allmend/local")).unwrap();
                std::fs::write(root.join(".allmend/config.toml"), "name = \"x\"\n").unwrap();
                Err(error("unavailable", "the first round failed"))
            })
        };
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(failed(empty.path()).unwrap_err().code, "unavailable");
        assert!(is_empty(empty.path()));

        // A file put there meanwhile is never removed, and nor is the `.allmend` beside it.
        let used = tempfile::tempdir().unwrap();
        std::fs::write(used.path().join("Mine.md"), "mine\n").unwrap();
        failed(used.path()).unwrap_err();
        assert_eq!(
            std::fs::read_to_string(used.path().join("Mine.md")).unwrap(),
            "mine\n"
        );
        assert!(used.path().join(".allmend/config.toml").is_file());

        // A set-up that succeeds keeps what it made.
        let done = tempfile::tempdir().unwrap();
        set_up_or_undo(done.path(), || {
            std::fs::create_dir_all(done.path().join(".allmend")).map_err(|e| io_error(&e))
        })
        .unwrap();
        assert!(done.path().join(".allmend").is_dir());
    }

    /// Regression (review app-shell#3): a round the server refuses with 401 shows the vault
    /// signed out by its own link, also when nothing connects it again (a vault not listed yet),
    /// against a real allmend-server (E5).
    #[test]
    fn r_3_4_35_a_refused_sign_in_shows_signed_out_without_a_reconnect() {
        use test_support::{Method, Seaweed, Server, api};
        let seaweed = Seaweed::start(false);
        let server = Server::start(&seaweed, "sync-401");
        let url = server.url.clone();
        let (_, vault_id) =
            test_support::owner_with_vault(&url, "a@example.org", "correct horse battery", "V");
        let (_config, store, credentials) = signed_in(&url, "a@example.org");
        // The server revokes the token before the vault's first round.
        api(
            Method::POST,
            &format!("{url}/auth/logout"),
            Some(&credentials.token),
            &serde_json::Value::Null,
        );
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        let signed_out = |v: &SyncView| {
            matches!(
                v.state,
                SyncState::Offline {
                    reason: Some(Pause::SignedOut),
                    ..
                }
            )
        };
        drive_until(
            vault,
            &url,
            &vault_id,
            &store,
            "never shown signed out",
            signed_out,
        );
        assert!(
            store.load(&server.url).is_none(),
            "the refused sign-in stays"
        );
    }

    /// R-3.4.36, R-3.4.22 (review vault-core-sync#1): while a local agent's changes wait for its
    /// refused sign-in, the round still shows the files it left out as too large.
    #[test]
    fn r_3_4_36_files_left_out_show_while_an_agent_waits() {
        use test_support::{Seaweed, Server};
        let seaweed = Seaweed::start(false);
        let server = Server::start_with(&|dir: &Path| {
            format!(
                "{}[storage.accounts]\nkind = \"sqlite\"\npath = \"{}\"\n[sync]\nmax_blob_bytes = 512\n",
                seaweed.server_storage("sync-held"),
                dir.join("accounts.db").display()
            )
        });
        let url = server.url.clone();
        let (_, vault_id) =
            test_support::owner_with_vault(&url, "h@example.org", "correct horse battery", "V");
        let (_config, store, _) = signed_in(&url, "h@example.org");
        // claude's own token, refused already: its changes wait without asking the server.
        let claude = account::KeptAgent {
            name: "claude".to_owned(),
            token_id: "tok-claude".to_owned(),
            role: "editor".to_owned(),
            vault_ids: vec![vault_id.clone()],
            refused: true,
            other: std::collections::BTreeMap::new(),
        };
        store.keep_agent(&url, &claude, "vlt_agt_claude").unwrap();
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        let agent: vault_core::history::Actor = "agent:claude".parse().unwrap();
        let path = |p: &str| vault_core::paths::VaultPath::new(p).unwrap();
        let text = |t: &str| vault_core::vault::NewContent::Text(t.into());
        vault
            .write(&path("claude.md"), None, &text("by the agent\n"), &agent)
            .unwrap();
        let person: vault_core::history::Actor = "user:me".parse().unwrap();
        vault
            .write(&path("big.md"), None, &text(&"x".repeat(1000)), &person)
            .unwrap();
        let held = |v: &SyncView| {
            v.too_large == ["big.md"] && matches!(&v.state, SyncState::Error { code: Some(_), .. })
        };
        drive_until(vault, &url, &vault_id, &store, "never shown held", held);
        server.assert_no_error_lines();
    }

    /// R-3.4.34, R-3.6.170: Upload's first round tells how many of the vault's files are on the
    /// server as its push goes, against a real allmend-server (E5), ending with all of them.
    #[test]
    fn r_3_4_34_an_upload_tells_how_many_files_are_up() {
        use test_support::{Seaweed, Server};
        let seaweed = Seaweed::start(false);
        let server = Server::start(&seaweed, "sync-progress");
        let url = server.url.clone();
        let (_, vault_id) =
            test_support::owner_with_vault(&url, "u@example.org", "correct horse battery", "V");
        let (_config, store, _) = signed_in(&url, "u@example.org");
        let folder = tempfile::tempdir().unwrap();
        let vault = vault_in(folder.path());
        for name in ["a.md", "b.md", "c.md"] {
            std::fs::write(folder.path().join(name), format!("{name}\n")).unwrap();
        }
        let told: Arc<Mutex<Vec<(usize, usize)>>> = Arc::default();
        let heard = Arc::clone(&told);
        let remote = Remote {
            server: url.clone(),
            vault_id,
        };
        let view = first_upload(&store, &vault, &remote, None, move |done, total| {
            heard.lock().unwrap().push((done, total));
        })
        .unwrap();
        assert_eq!(view.state, SyncState::Synced);
        assert_eq!(view.progress, None, "the upload is done");
        // The config and the three notes, in one batch.
        assert_eq!(*told.lock().unwrap(), vec![(0, 4), (4, 4)]);
        server.assert_no_error_lines();
    }

    /// A device of `url` signed in as `email` (its owner's password), kept in a store of its own.
    fn signed_in(url: &str, email: &str) -> (tempfile::TempDir, AccountStore, Credentials) {
        use test_support::{Method, api};
        let login = api(
            Method::POST,
            &format!("{url}/auth/login"),
            None,
            &serde_json::json!({"email": email, "password": "correct horse battery",
                "device_name": "desk"}),
        );
        let credentials = Credentials {
            token: login["token"].as_str().unwrap().to_owned(),
            device_id: login["device"]["id"].as_str().unwrap().to_owned(),
            device_name: "desk".to_owned(),
        };
        let config = tempfile::tempdir().unwrap();
        let store = AccountStore::new(None, Some(config.path().to_path_buf()));
        store.store(url, &credentials).unwrap();
        (config, store, credentials)
    }

    /// A new vault in `folder`.
    fn vault_in(folder: &Path) -> Vault {
        let fs = Arc::new(crate::core::native_fs_for(folder, None));
        let config_path = vault_core::paths::VaultPath::new(CONFIG_PATH).unwrap();
        fs.write_atomic(
            &config_path,
            VaultConfig::new("V", "UTC").to_toml().as_bytes(),
        )
        .unwrap();
        Vault::open(fs, crate::core::vault_env().unwrap()).unwrap()
    }

    /// Runs `vault`'s link to `vault_id` on `url` until it shows a view `until` takes, for up to
    /// 60 s (else panics with `never`), then stops it.
    fn drive_until(
        vault: Vault,
        url: &str,
        vault_id: &str,
        store: &AccountStore,
        never: &str,
        until: impl Fn(&SyncView) -> bool,
    ) {
        let shown: Arc<Mutex<Vec<SyncView>>> = Arc::default();
        let heard = Arc::clone(&shown);
        let stop = Arc::new(AtomicBool::new(false));
        let driver = Driver {
            vault_id: "v".to_owned(),
            vault,
            remote: Remote {
                server: url.to_owned(),
                vault_id: vault_id.to_owned(),
            },
            store: store.clone(),
            view: Arc::new(Mutex::new(SyncView::of(
                SyncState::Syncing,
                Some(url.to_owned()),
            ))),
            client: Arc::default(),
            publish: Arc::new(move |_, view: &SyncView| heard.lock().unwrap().push(view.clone())),
            // Nothing connects the vault again.
            reconnect: Arc::new(|_| {}),
            stop: Arc::clone(&stop),
        };
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::spawn(move || driver.run(&rx));
        let deadline = Instant::now() + Duration::from_secs(60);
        while !shown.lock().unwrap().iter().any(&until) {
            assert!(
                Instant::now() < deadline,
                "{never}: {:?}",
                shown.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        stop.store(true, Ordering::SeqCst);
        drop(tx);
        thread.join().unwrap();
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
