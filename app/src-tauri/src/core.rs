// SPDX-License-Identifier: AGPL-3.0-or-later
//! The core commands (`core_*`): the UI's `CoreApi` (`app/src/core/api.ts`) mapped onto one
//! `vault_core::session::Session` per open vault (SPEC 3.10). The shell holds no format logic: it
//! opens folders, keeps the sessions, runs each vault's file watcher, and forwards events.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::changes::{ChangeCheck, Poller};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Runtime, State};
use vault_core::format::ParsedNote;
use vault_core::format::template::Expanded;
use vault_core::history::Actor;
use vault_core::index::{LinkRef, LinkTarget, Subgraph};
use vault_core::model::Span;
use vault_core::paths::{VaultPath, is_attachment};
use vault_core::pdf::Limits;
use vault_core::pdf::runner::Helper;
use vault_core::query::Assignee;
use vault_core::session::api::{
    AgentActivity, AgentReads, AgentSummary, ApplyResult, Backlink, Bookmarks, BulkUndo,
    CapturePreview, CaptureRequest, CaptureResult, ChangeEntry, DeletedNote, Embed, FolderEntry,
    GraphRequest, HealthPage, HealthRequest, HistoryFilter, LinkPreview, LinkQuery, LinkState,
    LinkTo, NoteDocument, NoteSummary, NoteVersions, Op, PeopleFile, Person, ProcedureSummary,
    ProjectSummary, ReadsFilter, SearchHit, SearchIndexStatus, SearchKind, SearchRequest,
    SearchResult, Stats, StatsRequest, StatusChoice, TaskAddress, TaskDetail, TaskQuery,
    TaskQueryResult, UndoSince, VaultLocation, VaultSummary, VersionText,
};
use vault_core::session::api::{DiffLine, GitSetup, ResolveSyncConflict, SyncConflict, SyncNotice};
use vault_core::session::{
    ApiError, ContextOptions, ContextPack, PdfScanner, Session, WithSession, merge,
};
use vault_core::vault::device::{ensure_user_device, user_device_file};
use vault_core::vault::{
    AgentChange, ContentHash, DeviceId, NativeFs, OsIdGen, SystemClock, VAULT_DIR, VaultConfig,
    VaultEnv, WatchEvent, WatchOptions, Watcher,
};

/// The event every `CoreEvent` goes out as (`app/src/core/tauri.ts` `CORE_EVENT`).
pub const CORE_EVENT: &str = "core://event";

/// Every write the app makes is attributed to it (CLAUDE.md "Every write has an actor").
const ACTOR: Actor = Actor::App;

/// Which vaults a read covers (`app/src/core/types.ts` `VaultScope`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    /// Every open vault.
    All,
    /// One vault.
    Vault {
        /// Its id.
        vault: String,
    },
}

/// What the core pushes to the UI (`CoreEvent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CoreEvent {
    /// Files changed outside the app (an agent, another editor).
    VaultChanged {
        /// The vault.
        vault: String,
        /// The files.
        paths: Vec<VaultPath>,
    },
    /// The device's time zone changed while the app runs, so today, overdue and every time
    /// shown are the new zone's (R-3.6.32): the UI loads its lists again.
    TimeZoneChanged,
    /// A vault's sync changed (R-3.4.35).
    SyncStatus {
        /// The vault.
        vault: String,
        /// Its sync.
        status: crate::sync::SyncView,
    },
}

/// The mounted folders remembered on this device (R-3.6.33), in `mounts.json` in the app's
/// config folder, never in a vault.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Mounts {
    /// The vault folders, in the order they were opened.
    folders: Vec<PathBuf>,
}

/// How many closed vaults "Open recent" keeps (R-3.6.149).
pub const RECENT_LIMIT: usize = 10;

/// A vault closed on this device, for "Open recent" (R-3.6.149): its folder, its name when it
/// was closed, and when, in milliseconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentVault {
    /// The vault's folder, as it was open.
    pub path: PathBuf,
    /// Its name when it was closed (its config's `name`).
    pub name: String,
    /// When it was closed.
    pub closed: u64,
}

/// The closed vaults remembered on this device (R-3.6.149), in `recent.json` in the app's config
/// folder beside `mounts.json`, never in a vault; newest first.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Recent {
    vaults: Vec<RecentVault>,
}

/// What a folder the user picked is (R-3.6.149): in a vault already, or a plain folder that
/// opening would make a vault, which the UI asks about first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderKind {
    /// In a vault (or a remembered vault folder that opens only once it can be reached).
    Vault,
    /// A plain folder: opening it makes it a vault.
    New,
}

/// A recent vault as the UI lists it (`app/src/core/types.ts` `RecentVault`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentVaultView {
    /// The folder.
    pub path: String,
    /// Its name when it was closed.
    pub name: String,
    /// When it was closed, in milliseconds since the Unix epoch.
    pub closed: u64,
    /// Whether its `.allmend/` can be seen now; one that can't is shown dimmed, never opened.
    pub reachable: bool,
}

/// One open vault: its folder, its session and its watcher.
pub struct OpenVault {
    /// The vault's id (its folder).
    pub id: String,
    root: PathBuf,
    session: Mutex<Session>,
    stop: Arc<AtomicBool>,
    watcher: Mutex<Option<JoinHandle<()>>>,
    /// The codes of the sandbox checks whose event the watcher saw (R-3.3.93).
    probes: Mutex<HashSet<String>>,
    /// The background reading of the vault's PDFs (R-3.2.48), stopped with the vault.
    pdfs: Mutex<Option<PdfScanner>>,
    /// This computer's device, as the vault was opened with it (R-3.3.115).
    device: Option<DeviceId>,
    /// Its sync with a server, once the app connected it (R-3.4.35); stopped with the vault.
    sync: Mutex<Option<crate::sync::Link>>,
    /// Held across each replacement of the sync link (connect, disconnect) and close's taking it
    /// out, so they run one after another, while `sync` stays free for the focus, the watcher and
    /// the status read.
    relinking: Mutex<()>,
}

impl std::fmt::Debug for OpenVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenVault")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl OpenVault {
    /// The session, also after a panic in another command (the session itself stays valid).
    pub fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The vault's folder, as opened (absolute, links resolved).
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Another view of the vault's folder for the shell's own writes (the sandbox check),
    /// stamped with this computer's device as the session's is (R-3.3.115).
    #[must_use]
    pub fn native_fs(&self) -> NativeFs {
        native_fs_for(&self.root, self.device.as_ref())
    }

    /// The vault in `root`, opened as the app opens one, without a watcher: for tests of what
    /// takes changes in.
    ///
    /// # Panics
    /// When the folder can't be opened.
    #[cfg(test)]
    pub(crate) fn for_tests(root: &Path) -> Self {
        let session = open_session("v", root, None, None).unwrap_or_else(|e| panic!("{e}"));
        Self {
            id: "v".into(),
            root: root.to_path_buf(),
            session: Mutex::new(session),
            stop: Arc::new(AtomicBool::new(false)),
            watcher: Mutex::new(None),
            probes: Mutex::new(HashSet::new()),
            pdfs: Mutex::new(None),
            device: None,
            sync: Mutex::new(None),
            relinking: Mutex::new(()),
        }
    }

    /// Starts reading the vault's PDFs in the background with `helper` (the app's is
    /// [`bundled_pdf_helper`]), unless already started (R-3.2.48). A helper that can't be started
    /// (a missing sidecar) is logged once by the scan when it has a PDF to read.
    pub fn start_pdfs(self: &Arc<Self>, helper: Helper) {
        let mut slot = lock(&self.pdfs);
        if slot.is_some() {
            return;
        }
        let weak = Arc::downgrade(self);
        let with: Arc<WithSession> = Arc::new(move |f: &mut dyn FnMut(&Session)| {
            if let Some(open) = weak.upgrade() {
                f(&open.session());
            }
        });
        *slot = Some(PdfScanner::start(with, helper, Limits::default()));
    }

    /// Asks the PDF scan for a pass soon (files changed, "Read PDFs again").
    pub fn wake_pdfs(&self) {
        if let Some(scanner) = lock(&self.pdfs).as_ref() {
            scanner.wake();
        }
    }

    /// The vault's sync link (R-3.4.35), `None` until the app connected it.
    pub fn sync_slot(&self) -> MutexGuard<'_, Option<crate::sync::Link>> {
        lock(&self.sync)
    }

    /// Serialises the replacements of the sync link with each other and with close: held from
    /// taking the old link out until the new one is in.
    pub fn relinking(&self) -> MutexGuard<'_, ()> {
        lock(&self.relinking)
    }

    /// Whether the vault was closed: nothing links it any more.
    pub fn closed(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Whether the watcher saw the event of the sandbox check `code` (R-3.3.93).
    pub fn probe_seen(&self, code: &str) -> bool {
        lock(&self.probes).contains(code)
    }

    pub(crate) fn summary(&self) -> VaultSummary {
        // One lock for both fields: the session's mutex is not reentrant, so a second
        // `self.session()` while the first guard lives deadlocks.
        let session = self.session();
        let config = session.config();
        VaultSummary {
            id: self.id.clone(),
            name: config.name.clone(),
            location: VaultLocation::Folder {
                path: self.root.display().to_string(),
            },
            week_start: vault_core::vault::weekday_name(config.week_start).to_owned(),
            statuses: config.statuses(),
            history_days: config.history_days(),
            templates: config.templates().to_string(),
        }
    }

    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // Its sync stops after the round in progress; taken out first, so the lock is not held
        // while it ends. A connect or disconnect in progress finishes first; one after this sees
        // the vault closed and links nothing.
        let sync = {
            let _serial = self.relinking();
            lock(&self.sync).take()
        };
        drop(sync);
        // Its helper is killed within a poll; dropped outside the lock.
        let pdfs = lock(&self.pdfs).take();
        drop(pdfs);
        if let Some(thread) = self
            .watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            // The thread notices the flag within one poll; a watcher that failed already ended.
            let _ = thread.join();
        }
    }
}

/// The PDF helper the app runs (R-3.2.48): the `allmend` beside the app's program (the bundle's
/// sidecar, R-3.6.74); the one on the `PATH` only when the program's own path is unknown.
#[must_use]
pub fn bundled_pdf_helper() -> Helper {
    let program = std::env::current_exe()
        .ok()
        .and_then(|e| crate::cli_copy::bundled(&e))
        .unwrap_or_else(|| PathBuf::from(crate::cli_copy::CLI_NAME));
    Helper::allmend(program)
}

/// The open vaults, in the order they were opened (the first is where new things go).
#[derive(Debug, Default)]
pub struct Vaults {
    list: Mutex<Vec<Arc<OpenVault>>>,
    /// The folders the user gave the shell (the folder dialog, the command line, remembered
    /// mounts): the only ones the webview may open (R-3.6.34).
    granted: Mutex<HashSet<PathBuf>>,
    /// Where the mounted folders are remembered (R-3.6.33); `None` remembers nothing.
    mounts_file: Mutex<Option<PathBuf>>,
    /// Remembered folders that couldn't be reached or opened at start: still remembered, not
    /// open, until they open on a retry or the user closes them (R-3.6.33).
    unavailable: Mutex<Vec<PathBuf>>,
    /// Every remembered folder, open or unavailable, in the remembered order: what the mounts
    /// file holds. A folder keeps its place while unavailable and when it opens again; only a
    /// newly opened one is added, at the end (R-3.6.33).
    remembered: Mutex<Vec<PathBuf>>,
    /// Held across a save's snapshot, write and rename, so concurrent opens and closes never
    /// write an older list over a newer one or share the temporary file.
    saving: Mutex<()>,
    /// Whether the startup opens (remembered folders, then the command-line folder) still run;
    /// listing the vaults waits for them ([`Vaults::start_begins`]).
    starting: Mutex<bool>,
    started: std::sync::Condvar,
    /// "Check for changes by other programs" (R-3.6.87): every open vault's interval.
    change_check: Arc<ChangeCheck>,
    /// The PDF helper the vaults opened from now on read with; `None` is the app's own,
    /// [`bundled_pdf_helper`].
    pdf_helper: Mutex<Option<Helper>>,
    /// This computer's device (R-3.3.115), which every vault opened from now on is opened
    /// with; `None` (tests, or an id that could not be made) opens them without one.
    device: Mutex<Option<DeviceId>>,
    /// Where the closed vaults are remembered (R-3.6.149); `None` remembers none on disk.
    recent_file: Mutex<Option<PathBuf>>,
    /// The closed vaults, newest first, at most [`RECENT_LIMIT`]; held while the file is
    /// written, so saves never cross.
    recent: Mutex<Vec<RecentVault>>,
}

/// Marks the startup opens done when dropped, also when they panicked
/// ([`Vaults::start_ends`]).
pub struct Starting<'a>(&'a Vaults);

impl std::fmt::Debug for Starting<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Starting").finish_non_exhaustive()
    }
}

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        *lock(&self.0.starting) = false;
        self.0.started.notify_all();
        // The PDF scans held back while the vaults opened ([`Vaults::register`]) start now.
        let helper = self.0.pdf_helper();
        for open in self.0.all() {
            open.start_pdfs(helper.clone());
        }
    }
}

/// A vault read but not yet open ([`Vaults::prepare`]).
struct Prepared {
    id: String,
    root: PathBuf,
    session: Session,
    watcher: Watcher,
    device: Option<DeviceId>,
}

/// `f` of each of `items`, each on its own thread when there are several, in their order: the
/// vaults' own work at once (startup reads, reads across vaults), each under its own lock. A
/// panic in one is raised again here, as a serial loop would.
pub(crate) fn in_parallel<I: Sync, T: Send>(items: &[I], f: impl Fn(&I) -> T + Sync) -> Vec<T> {
    if items.len() < 2 {
        return items.iter().map(f).collect();
    }
    let f = &f;
    std::thread::scope(|scope| {
        let threads: Vec<_> = items
            .iter()
            .map(|item| scope.spawn(move || f(item)))
            .collect();
        threads
            .into_iter()
            .map(|t| {
                t.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder as the shell knows it: absolute, links resolved, without the Windows verbatim
/// prefix.
fn canonical(folder: &Path) -> Result<PathBuf, ApiError> {
    folder
        .canonicalize()
        .map(simplified)
        .map_err(|e| ApiError::not_found(format!("{}: {e}", folder.display())))
}

/// Writes `value` as JSON to `file` in one step (a temporary file renamed over it), making its
/// folder first: the shell's own files in the config folder (`mounts.json`, `recent.json`).
fn write_json(file: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = file.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&temp, file)
}

/// The nearest folder at or above `folder` that has a `.allmend/` folder, as the CLI finds its
/// vault (R-3.3.54).
fn enclosing_vault(folder: &Path) -> Option<&Path> {
    folder.ancestors().find(|d| d.join(VAULT_DIR).is_dir())
}

/// How many folder levels below a plain folder [`nested_vault`] finds a vault (R-3.6.28):
/// `a/b/c` is three.
pub const NESTED_VAULT_DEPTH: usize = 8;

/// How many entries (files and folders) [`nested_vault`] reads at most (R-3.6.28).
pub const NESTED_VAULT_ENTRIES: usize = 20_000;

/// A folder below `folder` that has a `.allmend/` folder, looked for breadth first, at most
/// `max_depth` folder levels down and `max_entries` entries read (R-3.6.28). Symbolic links are not
/// followed, `.allmend/` folders are not looked into, and a folder that can't be read is passed
/// over. `None` when none was found within the bound.
fn nested_vault(folder: &Path, max_depth: usize, max_entries: usize) -> Option<PathBuf> {
    let mut queue = std::collections::VecDeque::from([(folder.to_path_buf(), 0usize)]);
    let mut read = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            read += 1;
            if read > max_entries {
                return None;
            }
            // `file_type` does not follow a symbolic link: a link to a folder is not a folder here.
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let path = entry.path();
            if entry.file_name() == VAULT_DIR {
                if dir != folder {
                    return Some(dir);
                }
                continue;
            }
            if depth < max_depth {
                queue.push_back((path, depth + 1));
            }
        }
    }
    None
}

impl Vaults {
    /// "Check for changes by other programs" (R-3.6.87), shared by every open vault.
    #[must_use]
    pub fn change_check(&self) -> &ChangeCheck {
        &self.change_check
    }

    /// Reads the PDFs of the vaults opened from now on with `helper` instead of the bundled
    /// sidecar: for a shell whose program has no `allmend` beside it (the tests' binaries).
    pub fn set_pdf_helper(&self, helper: Helper) {
        *lock(&self.pdf_helper) = Some(helper);
    }

    /// Opens the vaults opened from now on with `device` (R-3.3.115).
    pub fn set_device(&self, device: Option<DeviceId>) {
        *lock(&self.device) = device;
    }

    /// Makes (or reads) this user account's device in its local data folder and opens the
    /// vaults from now on with it (R-3.3.115): the app's start, before it opens any vault.
    /// When it can't be made, the vaults open without one, after one warning: never a failed
    /// open.
    pub fn use_user_device(&self) {
        self.use_device_file(user_device_file(|name| std::env::var_os(name)));
    }

    /// [`Vaults::use_user_device`] with the device file at `file` (`None`: no data folder).
    pub fn use_device_file(&self, file: Option<PathBuf>) {
        let made = file
            .ok_or_else(|| std::io::Error::other("the user's data folder is unknown"))
            .and_then(|path| ensure_user_device(&path));
        match made {
            Ok(device) => self.set_device(Some(device)),
            Err(error) => {
                tracing::warn!(
                    "this computer's device id could not be made, vaults open without one: {error}"
                );
                self.set_device(None);
            }
        }
    }

    /// The device the vaults opened now are opened with.
    #[must_use]
    pub fn device(&self) -> Option<DeviceId> {
        lock(&self.device).clone()
    }

    /// The PDF helper a vault opened now reads with.
    #[must_use]
    pub fn pdf_helper(&self) -> Helper {
        lock(&self.pdf_helper)
            .clone()
            .unwrap_or_else(bundled_pdf_helper)
    }

    /// Marks the startup opens begun. They index whole vaults and so run off the main thread,
    /// so the window paints and answers meanwhile; until they end ([`Vaults::start_ends`]),
    /// [`Vaults::listed`] waits, so the UI still gets the vaults only once they are open
    /// (R-3.6.28, R-3.6.33).
    pub fn start_begins(&self) {
        *lock(&self.starting) = true;
    }

    /// A guard that marks the startup opens ended when dropped, also on a panic.
    pub fn start_ends(&self) -> Starting<'_> {
        Starting(self)
    }

    /// The open vaults, once the startup opens are done ([`Vaults::start_begins`]).
    pub fn listed(&self) -> Vec<Arc<OpenVault>> {
        let mut starting = lock(&self.starting);
        while *starting {
            starting = self
                .started
                .wait(starting)
                .unwrap_or_else(PoisonError::into_inner);
        }
        drop(starting);
        self.all()
    }

    /// Stops every open vault (its watcher, PDF reader and lease) and keeps them remembered, so
    /// the next start opens them again: just before the app restarts into an update (R-3.6.168).
    pub fn stop_all(&self) {
        for open in self.all() {
            open.stop();
        }
    }

    fn all(&self) -> Vec<Arc<OpenVault>> {
        self.list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn get(&self, id: &str) -> Result<Arc<OpenVault>, ApiError> {
        self.all()
            .into_iter()
            .find(|v| v.id == id)
            .ok_or_else(|| ApiError::not_found(format!("no open vault {id}")))
    }

    fn scoped(&self, scope: &Scope) -> Result<Vec<Arc<OpenVault>>, ApiError> {
        match scope {
            Scope::All => Ok(self.all()),
            Scope::Vault { vault } => Ok(vec![self.get(vault)?]),
        }
    }

    /// `read` of each vault in the scope, the vaults at once, each under its own lock, the
    /// answers in the scope's order (the owner, 2026-12-09: reads across several large vaults ran
    /// one vault after another). For reads only: a write across vaults keeps their order.
    fn each<T: Send>(
        &self,
        scope: &Scope,
        read: impl Fn(&OpenVault) -> T + Sync,
    ) -> Result<Vec<T>, ApiError> {
        Ok(in_parallel(&self.scoped(scope)?, |v| read(v)))
    }

    /// Lets the webview open `folder` ([`Vaults::open_granted`]): the shell got it from the
    /// user (R-3.6.34). A folder that can't be resolved is not granted; opening it fails anyway.
    pub fn grant(&self, folder: &Path) {
        if let Ok(root) = canonical(folder) {
            lock(&self.granted).insert(root);
        }
    }

    /// [`Vaults::open`] for a folder the webview names: only one the user gave the shell
    /// ([`Vaults::grant`]), so script in the webview can't mount or initialise any other
    /// (R-3.6.34).
    ///
    /// # Errors
    /// `invalid` for a folder the shell didn't get from the user; else as [`Vaults::open`].
    pub fn open_granted<R: Runtime>(
        &self,
        folder: &Path,
        app: Option<AppHandle<R>>,
        created: Option<&NewVault>,
    ) -> Result<Arc<OpenVault>, ApiError> {
        let root = self.granted_folder(folder)?;
        self.open_creating(&root, app, created)
    }

    /// Opens the vault `folder` belongs to, indexes it and starts its watcher; opening an open
    /// vault again returns it. A folder inside a vault (at or below a folder with a `.allmend/`)
    /// opens that vault, as the CLI does (R-3.3.54); a folder in no vault becomes one (its
    /// `.allmend/` is created, R-3.3.3), unless a vault is inside it: an open one, or a `.allmend/`
    /// found by [`nested_vault`] within [`NESTED_VAULT_DEPTH`] and [`NESTED_VAULT_ENTRIES`]
    /// (R-3.6.28).
    ///
    /// A remembered folder that is unavailable opens as [`Vaults::retry`] would: only once its
    /// `.allmend/` can be seen, never initialised (R-3.6.33).
    ///
    /// # Errors
    /// The folder can't be read, or isn't a directory; `invalid` for a folder in no vault that
    /// holds a vault; `notFound` for an unavailable folder whose `.allmend/` still can't be seen.
    pub fn open<R: Runtime>(
        &self,
        folder: &Path,
        app: Option<AppHandle<R>>,
    ) -> Result<Arc<OpenVault>, ApiError> {
        self.open_creating(folder, app, None)
    }

    /// [`Vaults::open`], where a folder in no vault becomes one as `created` says: its config
    /// gets the user's language's default status names from the UI's catalogue (R-3.1.65) and
    /// its starter templates are in the UI's language (R-3.3.3, R-3.1.88); `None` writes the
    /// English ones (en-US).
    ///
    /// # Errors
    /// As [`Vaults::open`]; `invalid` for status names a config could not hold.
    pub fn open_creating<R: Runtime>(
        &self,
        folder: &Path,
        app: Option<AppHandle<R>>,
        created: Option<&NewVault>,
    ) -> Result<Arc<OpenVault>, ApiError> {
        if let Some(entry) = self.unavailable_entry(folder) {
            return self.retry(&entry, app);
        }
        self.open_as(folder, app, None, created)
    }

    /// The remembered unavailable entry `folder` names: the entry itself, or the folder it
    /// resolves to.
    fn unavailable_entry(&self, folder: &Path) -> Option<PathBuf> {
        let unavailable = lock(&self.unavailable).clone();
        if let Some(entry) = unavailable.iter().find(|f| *f == folder) {
            return Some(entry.clone());
        }
        let root = canonical(folder).ok()?;
        unavailable
            .into_iter()
            .find(|f| *f == root || canonical(f).is_ok_and(|c| c == root))
    }

    /// [`Vaults::open`] for a folder remembered as `remembered_as`: the opened vault takes that
    /// entry's place in the remembered order (R-3.6.33).
    fn open_as<R: Runtime>(
        &self,
        folder: &Path,
        app: Option<AppHandle<R>>,
        remembered_as: Option<&Path>,
        created: Option<&NewVault>,
    ) -> Result<Arc<OpenVault>, ApiError> {
        let (root, _) = self.vault_root(folder)?;
        let id = root.display().to_string();
        if let Ok(open) = self.get(&id) {
            if remembered_as.is_some_and(|f| f != open.root) {
                self.remember(&open.root, remembered_as);
                self.save_mounts();
            }
            return Ok(open);
        }
        let prepared = self.prepare(id, root, created)?;
        Ok(self.register(prepared, app, remembered_as))
    }

    /// The slow part of an open, which needs nothing of the other vaults: the vault `root`'s
    /// session (its whole index read) and its watcher.
    fn prepare(
        &self,
        id: String,
        root: PathBuf,
        created: Option<&NewVault>,
    ) -> Result<Prepared, ApiError> {
        let device = self.device();
        let session = open_session(&id, &root, created, device.as_ref())?;
        let watcher = Watcher::start(session.vault().clone(), &root, WatchOptions::default())
            .map_err(|e| ApiError::io(e.to_string()))?;
        Ok(Prepared {
            id,
            root,
            session,
            watcher,
            device,
        })
    }

    /// Makes a prepared vault one of the open ones: its watcher thread runs, it is listed last
    /// and remembered (in the place of `remembered_as`), and its PDFs are read, once the startup
    /// opens are done ([`Vaults::start_ends`]).
    fn register<R: Runtime>(
        &self,
        prepared: Prepared,
        app: Option<AppHandle<R>>,
        remembered_as: Option<&Path>,
    ) -> Arc<OpenVault> {
        let Prepared {
            id,
            root,
            session,
            watcher,
            device,
        } = prepared;
        let stop = Arc::new(AtomicBool::new(false));
        let open = Arc::new(OpenVault {
            id,
            root,
            session: Mutex::new(session),
            stop: Arc::clone(&stop),
            watcher: Mutex::new(None),
            probes: Mutex::new(HashSet::new()),
            pdfs: Mutex::new(None),
            device,
            sync: Mutex::new(None),
            relinking: Mutex::new(()),
        });
        // Its sync with a server, if it has one (R-3.4.35).
        if let Some(app) = &app {
            crate::sync::connect(app, &open);
        }
        let thread = std::thread::spawn({
            let open = Arc::clone(&open);
            let check = Arc::clone(&self.change_check);
            move || watch(&open, Some(&watcher), &check, &stop, app.as_ref())
        });
        *open.watcher.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
        // Remembered before it is listed: a close can't run before this and leave it remembered.
        self.remember(&open.root, remembered_as);
        self.list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(&open));
        // While the app starts, the PDF scans wait: each reads files and takes its vault's lock,
        // which would slow the other vaults' opens (R-3.2.48; the owner, 2026-12-09). Checked
        // only once the vault is listed: either the startup has ended and the scan starts here,
        // or its end ([`Starting`]'s drop) comes later and finds the vault in the list.
        if !*lock(&self.starting) {
            open.start_pdfs(self.pdf_helper());
        }
        lock(&self.unavailable).retain(|f| *f != open.root);
        self.save_mounts();
        // An open vault is not a recent one (R-3.6.149).
        self.change_recent(|recent| recent.retain(|v| v.path != open.root));
        open
    }

    /// The vault folder opening `folder` opens, and its kind: the nearest folder at or above it
    /// with a `.allmend/` ([`FolderKind::Vault`]), else `folder` itself, which opening makes a
    /// vault ([`FolderKind::New`]) unless a vault is inside it (R-3.6.28).
    ///
    /// # Errors
    /// The folder can't be read, or isn't a directory; `invalid` for a folder in no vault that
    /// holds a vault.
    fn vault_root(&self, folder: &Path) -> Result<(PathBuf, FolderKind), ApiError> {
        let folder = canonical(folder)?;
        if !folder.is_dir() {
            return Err(ApiError::invalid(format!(
                "{} is not a folder",
                folder.display()
            )));
        }
        if let Some(root) = enclosing_vault(&folder) {
            return Ok((root.to_path_buf(), FolderKind::Vault));
        }
        if let Some(inner) = self.all().into_iter().find(|v| v.root.starts_with(&folder)) {
            return Err(ApiError::invalid(format!(
                "{} holds the open vault {}",
                folder.display(),
                inner.id
            )));
        }
        if let Some(inner) = nested_vault(&folder, NESTED_VAULT_DEPTH, NESTED_VAULT_ENTRIES) {
            return Err(ApiError::invalid(format!(
                "{} holds the vault {}: open that vault instead",
                folder.display(),
                inner.display()
            )));
        }
        Ok((folder, FolderKind::New))
    }

    /// The folder `folder` resolves to, if the user gave it to the shell (R-3.6.34).
    ///
    /// # Errors
    /// `invalid` for a folder the shell didn't get from the user; as [`Vaults::open`] for one
    /// that can't be resolved.
    pub fn granted_folder(&self, folder: &Path) -> Result<PathBuf, ApiError> {
        let root = canonical(folder)?;
        if lock(&self.granted).contains(&root) {
            Ok(root)
        } else {
            Err(ApiError::invalid(format!(
                "{} was not picked by the user",
                root.display()
            )))
        }
    }

    /// The folder `folder` resolves to, if the user gave it to the shell (R-3.6.34) and opening
    /// it would make it a vault of its own: it is in no vault and holds none (R-3.6.28; decision
    /// 2026-11-27-the-desktop-app-opens-the-enclosing-vault-…). Open from server sets a vault up
    /// there, which must never be one nested in another.
    ///
    /// # Errors
    /// `invalid` for a folder the shell didn't get from the user, one inside a vault or one that
    /// holds a vault; as [`Vaults::open`] for one that can't be resolved.
    pub fn new_vault_folder(&self, folder: &Path) -> Result<PathBuf, ApiError> {
        let picked = self.granted_folder(folder)?;
        match self.vault_root(&picked)? {
            (root, FolderKind::New) if root == picked => Ok(root),
            (root, _) => Err(ApiError::invalid(format!(
                "{} is inside the vault {}",
                picked.display(),
                root.display()
            ))),
        }
    }

    /// What opening `folder` would do (R-3.6.149): open a vault, or make the plain folder one,
    /// which the UI asks about first. Only a folder the user gave the shell (R-3.6.34); nothing
    /// is written. A remembered unavailable folder is a vault: opening it never initialises it
    /// (R-3.6.33).
    ///
    /// # Errors
    /// `invalid` for a folder the shell didn't get from the user, or one opening would refuse;
    /// else as [`Vaults::open`].
    pub fn folder_kind(&self, folder: &Path) -> Result<FolderKind, ApiError> {
        if self.unavailable_entry(folder).is_some() {
            return Ok(FolderKind::Vault);
        }
        let root = self.granted_folder(folder)?;
        self.vault_root(&root).map(|(_, kind)| kind)
    }

    /// Remembers the closed vaults in `file` from now on, and reads the ones it holds
    /// (R-3.6.149). A file that can't be read is taken as empty, after one warning.
    pub fn recent_in(&self, file: PathBuf) {
        let read: Recent = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(file = %file.display(), "recent vaults unreadable, forgotten: {e}");
                Recent::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Recent::default(),
            Err(e) => {
                tracing::warn!(file = %file.display(), "recent vaults unreadable: {e}");
                Recent::default()
            }
        };
        let mut vaults = read.vaults;
        vaults.truncate(RECENT_LIMIT);
        *lock(&self.recent) = vaults;
        *lock(&self.recent_file) = Some(file);
    }

    /// The closed vaults, newest first (R-3.6.149).
    pub fn recent(&self) -> Vec<RecentVault> {
        lock(&self.recent).clone()
    }

    /// The closed vaults as the UI lists them: each with whether it can be reached now.
    pub fn recent_views(&self) -> Vec<RecentVaultView> {
        self.recent()
            .into_iter()
            .map(|v| RecentVaultView {
                reachable: v.path.join(VAULT_DIR).is_dir(),
                path: v.path.display().to_string(),
                name: v.name,
                closed: v.closed,
            })
            .collect()
    }

    /// Changes the closed vaults with `change` and writes them, in one step, when it changed
    /// them.
    fn change_recent(&self, change: impl FnOnce(&mut Vec<RecentVault>)) {
        let mut recent = lock(&self.recent);
        let before = recent.clone();
        change(&mut recent);
        recent.truncate(RECENT_LIMIT);
        if *recent == before {
            return;
        }
        let Some(file) = lock(&self.recent_file).clone() else {
            return;
        };
        let saved = Recent {
            vaults: recent.clone(),
        };
        if let Err(e) = write_json(&file, &saved) {
            tracing::error!(file = %file.display(), "remembering the recent vaults failed: {e}");
        }
    }

    /// Empties "Open recent" (R-3.6.149).
    pub fn clear_recent(&self) {
        self.change_recent(Vec::clear);
    }

    /// Opens a vault from "Open recent" (R-3.6.149): only a folder the list holds, which the
    /// user opened before (R-3.6.34), and only while its `.allmend/` can be seen: it is never
    /// made a vault again.
    ///
    /// # Errors
    /// `invalid` for a folder not in the list; `notFound` while it can't be reached; else as
    /// [`Vaults::open`].
    pub fn open_recent<R: Runtime>(
        &self,
        folder: &Path,
        app: Option<AppHandle<R>>,
    ) -> Result<Arc<OpenVault>, ApiError> {
        if !lock(&self.recent).iter().any(|v| v.path == folder) {
            return Err(ApiError::invalid(format!(
                "{} is not a recent vault",
                folder.display()
            )));
        }
        if !folder.join(VAULT_DIR).is_dir() {
            return Err(ApiError::not_found(format!(
                "{} can't be reached, or is no longer a vault",
                folder.display()
            )));
        }
        let open = self.open_as(folder, app, None, None)?;
        self.grant(&open.root);
        Ok(open)
    }

    /// Puts the open vault `root` in the remembered order: where it already is, else in the
    /// place of `remembered_as` (the entry it was opened from), else at the end. An entry for
    /// `remembered_as` other than `root` goes.
    fn remember(&self, root: &Path, remembered_as: Option<&Path>) {
        let mut remembered = lock(&self.remembered);
        let alias = remembered_as.filter(|f| *f != root);
        if remembered.iter().any(|f| f == root) {
            if let Some(alias) = alias {
                remembered.retain(|f| f != alias);
            }
        } else if let Some(at) = alias.and_then(|a| remembered.iter().position(|f| f == a)) {
            root.clone_into(&mut remembered[at]);
        } else {
            remembered.push(root.to_path_buf());
        }
    }

    /// Remembers the mounted folders in `file` from now on (R-3.6.33).
    pub fn remember_in(&self, file: PathBuf) {
        *lock(&self.mounts_file) = Some(file);
    }

    /// Opens the folders remembered in the mounts file, in their order, and lets the webview
    /// open them again (R-3.6.33, R-3.6.34). A folder whose `.allmend/` can't be seen (a drive
    /// that isn't mounted, a share that isn't connected, a folder deleted or no longer a vault)
    /// is never initialised: it stays remembered as unavailable ([`Vaults::unavailable`]), as
    /// does one that can't be opened, until a retry opens it or the user closes it. Returns the
    /// vaults opened.
    pub fn restore<R: Runtime>(&self, app: Option<&AppHandle<R>>) -> Vec<Arc<OpenVault>> {
        let Some(file) = lock(&self.mounts_file).clone() else {
            return Vec::new();
        };
        let mounts: Mounts = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(file = %file.display(), "remembered folders unreadable, forgotten: {e}");
                Mounts::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Mounts::default(),
            Err(e) => {
                tracing::warn!(file = %file.display(), "remembered folders unreadable: {e}");
                return Vec::new();
            }
        };
        lock(&self.unavailable).clear();
        {
            // The whole remembered order first, so saves during these opens keep every folder
            // in its place, also the ones not tried yet.
            let mut remembered = lock(&self.remembered);
            remembered.clear();
            for folder in &mounts.folders {
                if !remembered.contains(folder) {
                    remembered.push(folder.clone());
                }
            }
        }
        // The vaults are read at once, each on its own thread (the owner, 2026-12-09: five large
        // vaults took five times one's time to open), then made open one by one in the
        // remembered order, so the list and what is remembered are as a serial open leaves them.
        // A vault two remembered folders name is read once; an open one not again.
        let roots: Vec<Option<Result<PathBuf, ApiError>>> = mounts
            .folders
            .iter()
            .map(|folder| {
                folder
                    .join(VAULT_DIR)
                    .is_dir()
                    .then(|| self.vault_root(folder).map(|(root, _)| root))
            })
            .collect();
        let mut to_read: Vec<PathBuf> = Vec::new();
        for root in roots.iter().flatten().flatten() {
            if !to_read.contains(root) && self.get(&root.display().to_string()).is_err() {
                to_read.push(root.clone());
            }
        }
        let read = in_parallel(&to_read, |root| {
            self.prepare(root.display().to_string(), root.clone(), None)
        });
        let mut read: Vec<(PathBuf, Result<Prepared, ApiError>)> =
            to_read.into_iter().zip(read).collect();
        let mut opened = Vec::new();
        for (folder, root) in mounts.folders.into_iter().zip(roots) {
            let Some(root) = root else {
                tracing::info!(folder = %folder.display(), "a remembered folder can't be reached, kept as unavailable");
                self.keep_unavailable(folder);
                continue;
            };
            let prepared = root.as_ref().ok().and_then(|root| {
                let at = read.iter().position(|(r, _)| r == root)?;
                Some(read.swap_remove(at).1)
            });
            // Opened meanwhile (the user picked it while these opens ran): that one is kept, the
            // one read here dropped.
            let prepared = prepared.filter(|p| !matches!(p, Ok(p) if self.get(&p.id).is_ok()));
            let result = match (root, prepared) {
                (Err(e), _) => Err(e),
                (Ok(_), Some(prepared)) => {
                    prepared.map(|p| self.register(p, app.cloned(), Some(&folder)))
                }
                // Open already (another folder named it, or it was open before): as a serial
                // open finds it.
                (Ok(_), None) => self.open_as(&folder, app.cloned(), Some(&folder), None),
            };
            match result {
                Ok(open) => {
                    self.grant(&open.root);
                    opened.push(open);
                }
                Err(e) => {
                    tracing::warn!(folder = %folder.display(), "a remembered folder can't be opened, kept as unavailable: {e}");
                    self.keep_unavailable(folder);
                }
            }
        }
        self.save_mounts();
        opened
    }

    fn keep_unavailable(&self, folder: PathBuf) {
        let open = self.all().iter().any(|v| v.root == folder);
        if open {
            return;
        }
        let mut unavailable = lock(&self.unavailable);
        if !unavailable.contains(&folder) {
            unavailable.push(folder);
        }
    }

    /// The remembered folders that are not open because they couldn't be reached or opened
    /// at start (R-3.6.33), in their order; once the startup opens are done.
    pub fn unavailable(&self) -> Vec<PathBuf> {
        drop(self.listed());
        lock(&self.unavailable).clone()
    }

    /// Opens a remembered folder that was unavailable (R-3.6.33), now that its `.allmend/` can be
    /// seen, and lets the webview open it again; it is never initialised.
    ///
    /// # Errors
    /// `invalid` for a folder that isn't a remembered unavailable one; `notFound` while its
    /// `.allmend/` still can't be seen (it stays unavailable); else as [`Vaults::open`].
    pub fn retry<R: Runtime>(
        &self,
        folder: &Path,
        app: Option<AppHandle<R>>,
    ) -> Result<Arc<OpenVault>, ApiError> {
        if !lock(&self.unavailable).iter().any(|f| f == folder) {
            return Err(ApiError::invalid(format!(
                "{} is not a remembered folder that is unavailable",
                folder.display()
            )));
        }
        if !folder.join(VAULT_DIR).is_dir() {
            return Err(ApiError::not_found(format!(
                "{} can't be reached, or is no longer a vault",
                folder.display()
            )));
        }
        let open = self.open_as(folder, app, Some(folder), None)?;
        self.grant(&open.root);
        // Opened under another name (a link resolved differently now): the remembered one goes,
        // and the vault took its place in the remembered order.
        lock(&self.unavailable).retain(|f| f != folder);
        self.save_mounts();
        Ok(open)
    }

    /// Forgets a remembered folder that is unavailable: the user closed it (R-3.6.33).
    ///
    /// # Errors
    /// `notFound` for a folder that isn't a remembered unavailable one.
    pub fn forget(&self, folder: &Path) -> Result<(), ApiError> {
        let mut unavailable = lock(&self.unavailable);
        let before = unavailable.len();
        unavailable.retain(|f| f != folder);
        if unavailable.len() == before {
            return Err(ApiError::not_found(format!(
                "{} is not a remembered folder that is unavailable",
                folder.display()
            )));
        }
        drop(unavailable);
        lock(&self.remembered).retain(|f| f != folder);
        self.save_mounts();
        Ok(())
    }

    /// Writes the remembered folders, open and unavailable, to the mounts file in their order,
    /// replacing it in one step.
    fn save_mounts(&self) {
        let Some(file) = lock(&self.mounts_file).clone() else {
            return;
        };
        // The snapshot is taken under the lock: whoever saves last saves the newest list.
        let _saving = lock(&self.saving);
        // In the remembered order: an unavailable folder keeps its place (R-3.6.33).
        let mounts = Mounts {
            folders: lock(&self.remembered).clone(),
        };
        if let Err(e) = write_json(&file, &mounts) {
            tracing::error!(file = %file.display(), "remembering the open folders failed: {e}");
        }
    }

    /// Closes a vault: stops its watcher and forgets it; the folder is untouched.
    ///
    /// # Errors
    /// The vault isn't open.
    pub fn close(&self, id: &str) -> Result<(), ApiError> {
        let open = self.get(id)?;
        self.list
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|v| v.id != id);
        lock(&self.remembered).retain(|f| *f != open.root);
        let name = open.summary().name;
        open.stop();
        self.save_mounts();
        // The closed vault heads "Open recent" (R-3.6.149).
        let closed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let path = open.root.clone();
        self.change_recent(|recent| {
            recent.retain(|v| v.path != path);
            recent.insert(0, RecentVault { path, name, closed });
        });
        Ok(())
    }
}

impl Drop for Vaults {
    fn drop(&mut self) {
        for open in self.all() {
            open.stop();
        }
    }
}

/// `path` without the verbatim prefix Windows' `canonicalize` adds (`\\?\C:\…` becomes
/// `C:\…`, `\\?\UNC\server\share` becomes `\\server\share`), so the vault id and the path
/// in Settings are the path the user knows (portable paths, docs/spec/01-vault-format.md).
/// Other paths are returned as they are.
#[must_use]
pub fn simplified(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(without_verbatim_prefix) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    }
}

/// The text of a verbatim Windows path without its prefix, when it has one that can be dropped
/// (a drive letter or a UNC share); `None` otherwise.
#[must_use]
pub fn without_verbatim_prefix(path: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{rest}"));
    }
    let rest = path.strip_prefix(r"\\?\")?;
    let bytes = rest.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    drive.then(|| rest.to_owned())
}

/// The vault's folder at `root` as the app writes it: stamped with this computer's device and
/// this computer (R-3.3.115, R-3.3.116, R-3.1.86). The session and the shell's own writes (the
/// sandbox check) both use it, so they judge the vault alike.
pub(crate) fn native_fs_for(root: &Path, device: Option<&DeviceId>) -> NativeFs {
    NativeFs::new(root)
        .with_device(device)
        .with_computer(Some(vault_core::vault::device::this_computer()))
}

/// What a vault an open creates gets (R-3.1.65, R-3.3.3): the UI's default status names and
/// the UI's language for its starter templates, each English when absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewVault {
    /// The in-between statuses, in the user's language.
    pub statuses: Option<Vec<String>>,
    /// The UI's locale (`de-CH`), which picks the starter templates' set (R-3.1.88).
    pub locale: Option<String>,
    /// The user left "Add starter templates" unticked (R-3.6.149): no starter templates and no
    /// templates folder. False (the default) writes them.
    pub without_starters: bool,
}

/// The session of the vault in `root`, its storage stamped with `device` (R-3.3.115: the lock
/// and the per-computer state are judged by it; R-3.3.116: another computer's state is noticed);
/// a folder in no vault becomes one as `created` says.
/// The clock and ids a vault the app opens runs with: the system's.
///
/// # Errors
/// `internal` when the OS's randomness cannot be read.
pub(crate) fn vault_env() -> Result<VaultEnv, ApiError> {
    Ok(VaultEnv {
        clock: Arc::new(SystemClock),
        id_gen: Box::new(OsIdGen::new().map_err(|e| ApiError::internal(e.to_string()))?),
    })
}

fn open_session(
    id: &str,
    root: &Path,
    created: Option<&NewVault>,
    device: Option<&DeviceId>,
) -> Result<Session, ApiError> {
    let env = vault_env;
    let fs = Arc::new(native_fs_for(root, device));
    let session = match Session::open(id, fs.clone(), env()?) {
        Ok(session) => session,
        // A plain folder of notes becomes a vault (R-3.3.3), named after the folder.
        Err(e) if e.code == "notFound" => {
            let name = root
                .file_name()
                .map_or_else(|| "Vault".to_owned(), |n| n.to_string_lossy().into_owned());
            // A new vault's timezone is UTC, as `allmend init` writes (R-3.3.4); what the app
            // shows and counts as today follows the device's zone (R-3.6.32).
            // Its statuses are the UI's, in the user's language (R-3.1.65), and so are its
            // starter templates (R-3.3.3, R-3.1.88).
            let mut config = VaultConfig::new(name, "UTC");
            config.statuses = created.and_then(|c| c.statuses.clone());
            // Unless the user said no (R-3.6.149): then none, and no templates folder.
            let starters = match created {
                Some(c) if c.without_starters => None,
                c => Some(c.and_then(|c| c.locale.as_deref()).unwrap_or_default()),
            };
            Session::init_choosing_starters(id, fs, config, starters, &ACTOR, env()?)?
        }
        Err(e) => return Err(e),
    };
    // A failed compaction (R-3.3.12) or case-rename recovery (R-3.3.5) never stops the open,
    // but is reported (E9).
    for warning in session.vault().open_warnings() {
        tracing::warn!("{warning}");
    }
    // Today, the days timed tasks fall on and the zone local times are stored from (R-3.2.5,
    // R-3.1.62) are the device's at the time of asking, so a change of zone is followed
    // (R-3.6.32, `ZoneWatch`).
    Ok(session.with_now(Box::new(jiff::ZonedDateTime::now)))
}

/// Notices a change of the device's time zone while the app runs (R-3.6.32). jiff keeps the
/// system zone for up to five minutes; [`ZoneWatch::check`] asks the OS again.
#[derive(Debug)]
pub struct ZoneWatch {
    last: Mutex<jiff::tz::TimeZone>,
}

impl Default for ZoneWatch {
    fn default() -> Self {
        Self {
            last: Mutex::new(jiff::tz::TimeZone::system()),
        }
    }
}

impl ZoneWatch {
    /// Whether `current` differs from the zone seen last; it becomes the one seen last.
    pub fn changed(&self, current: jiff::tz::TimeZone) -> bool {
        let mut last = lock(&self.last);
        if *last == current {
            return false;
        }
        *last = current;
        true
    }

    /// Reads the device's zone afresh (also for every session's today) and tells the UI when it
    /// changed.
    pub fn check<R: Runtime>(&self, app: &AppHandle<R>) {
        jiff::tz::reset_system_time_zone_cache();
        if self.changed(jiff::tz::TimeZone::system()) {
            // Emitting fails only while the app shuts down.
            let _ = app.emit(CORE_EVENT, CoreEvent::TimeZoneChanged);
        }
    }
}

/// The watcher thread: outside changes go into the session, then to the UI as one event. Every
/// interval of "Check for changes by other programs" (R-3.6.87) it also takes in what the
/// history log and a scan of the files name ([`Poller`]), the scan only every
/// [`crate::changes::SAFETY_NET`] where the watcher is known to report every change; with no
/// watcher (tests), only those, at every interval.
pub(crate) fn watch<R: Runtime>(
    open: &OpenVault,
    watcher: Option<&Watcher>,
    check: &ChangeCheck,
    stop: &AtomicBool,
    app: Option<&AppHandle<R>>,
) {
    let tick = Duration::from_millis(200);
    // With no watcher, every check scans the files; with one known to report every change
    // there, the scan is a safety net (R-3.6.87).
    let mut poller = if watcher.is_some() {
        Poller::for_folder(open.root())
    } else {
        Poller::new()
    };
    while !stop.load(Ordering::SeqCst) {
        let mut events: Vec<WatchEvent> = Vec::new();
        if let Some(watcher) = watcher {
            match watcher.events().recv_timeout(tick) {
                Ok(first) => {
                    events.push(first);
                    events.extend(watcher.events().try_iter());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            std::thread::sleep(tick);
        }
        events.extend(poller.tick(open, check.every(), std::time::Instant::now()));
        if events.is_empty() {
            continue;
        }
        // A file changed: the vault's sync pushes it after its debounce (R-3.4.26).
        if let Some(link) = open.sync_slot().as_ref() {
            link.local_changed();
        }
        let Some(paths) = take_in(open, events) else {
            continue;
        };
        if let Some(app) = app {
            // Emitting fails only while the app shuts down.
            let _ = app.emit(
                CORE_EVENT,
                CoreEvent::VaultChanged {
                    vault: open.id.clone(),
                    paths,
                },
            );
        }
    }
}

/// Takes a batch of watcher events into the session; returns the paths to tell the UI about,
/// or `None` when there is nothing to tell.
///
/// The watcher reports every file that changed on disk, also those another Allmend process
/// (the CLI, `allmend mcp`) wrote and recorded itself (R-3.10.1). The UI hears of the files the
/// session now holds differently ([`Session::changed_files`]), of every change the watcher
/// recorded as made outside any vault, and of every attachment in the batch: the session keeps
/// no attachment's content, so one rewritten in place (a sync pull, an undo in another process)
/// is reported for the open file page and embeds to fetch it again. The session's own writes to
/// notes, already read, cause no reload.
///
/// A failed check (`WatchEvent::Error`) can leave changes the watcher already recorded in
/// history unreported, and nothing retries them, so the whole vault is re-read
/// ([`Session::reload`], R-3.10.1) and every note is reported changed. Failures are logged
/// once, at error level, where they are handled (E9).
pub fn take_in(open: &OpenVault, events: Vec<WatchEvent>) -> Option<Vec<VaultPath>> {
    let mut paths = Vec::new();
    let mut recorded = Vec::new();
    let mut failed = false;
    for event in events {
        match event {
            WatchEvent::FileChanged { path, change, .. } => {
                if change.is_some() || is_attachment(&path) {
                    recorded.push(path.clone());
                }
                paths.push(path);
            }
            WatchEvent::Error(error) => {
                tracing::error!(vault = %open.id, "checking outside changes failed: {error}");
                failed = true;
            }
            // A sandbox check's event (R-3.3.93): noted for the check, no change.
            WatchEvent::Probe { code } => {
                lock(&open.probes).insert(code);
            }
        }
    }
    let mut session = open.session();
    if failed {
        if let Err(e) = session.reload() {
            tracing::error!(vault = %open.id, "re-reading the vault failed: {e}");
        }
        return Some(session.notes().map(|n| n.path.clone()).collect());
    }
    if paths.is_empty() {
        return None;
    }
    // A PDF added, changed or removed: the scan takes it in soon (R-3.2.48). The wake takes
    // only the scanner's own locks, never the session's.
    if paths.iter().any(is_attachment) {
        open.wake_pdfs();
    }
    // A note that cannot be re-read keeps its last version and is re-read on the next change
    // (R-3.10.1).
    let (mut changed, read) = session.changed_files(&paths);
    if let Err(e) = read {
        tracing::error!(vault = %open.id, "re-reading changed notes failed: {e}");
    }
    changed.extend(recorded);
    changed.sort();
    changed.dedup();
    (!changed.is_empty()).then_some(changed)
}

fn note_path(path: &str) -> Result<VaultPath, ApiError> {
    VaultPath::new(path).map_err(|e| ApiError::invalid(e.to_string()))
}

// ---- Commands ----

/// The open vaults.
#[tauri::command(async)]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // Tauri passes managed state by value.
pub fn core_list_vaults(vaults: State<'_, Vaults>) -> Vec<VaultSummary> {
    vaults.listed().iter().map(|v| v.summary()).collect()
}

/// Opens the vault a folder belongs to; only a folder the user gave the shell (R-3.6.34). A
/// folder in no vault becomes one with `statuses`, the UI's default names in the user's
/// language (R-3.1.65), and the starter templates in `locale`, the UI's language (R-3.3.3);
/// without them, the English ones. `starters: false` (the user unticked "Add starter
/// templates", R-3.6.149) writes no starter templates and no templates folder.
///
/// # Errors
/// As [`Vaults::open_granted`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_open_vault<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    folder: String,
    statuses: Option<Vec<String>>,
    locale: Option<String>,
    starters: Option<bool>,
) -> Result<VaultSummary, ApiError> {
    let created = NewVault {
        statuses,
        locale,
        without_starters: starters == Some(false),
    };
    let open = vaults.open_granted(Path::new(&folder), Some(app.clone()), Some(&created))?;
    // A recent vault opened this way leaves "Open Recent" in the macOS menu too (R-3.6.149).
    crate::menu::refresh(&app);
    Ok(open.summary())
}

/// The remembered folders that couldn't be reached or opened at start (R-3.6.33).
#[tauri::command(async)]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // Tauri passes managed state by value.
pub fn core_unavailable_vaults(vaults: State<'_, Vaults>) -> Vec<String> {
    vaults
        .unavailable()
        .iter()
        .map(|f| f.display().to_string())
        .collect()
}

/// Tries a remembered unavailable folder again (R-3.6.33).
///
/// # Errors
/// As [`Vaults::retry`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_retry_vault<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    folder: String,
) -> Result<VaultSummary, ApiError> {
    let open = vaults.retry(Path::new(&folder), Some(app.clone()))?;
    // A recent vault opened this way leaves "Open Recent" in the macOS menu too (R-3.6.149).
    crate::menu::refresh(&app);
    Ok(open.summary())
}

/// Forgets a remembered unavailable folder: the user closed it (R-3.6.33).
///
/// # Errors
/// As [`Vaults::forget`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_forget_vault(vaults: State<'_, Vaults>, folder: String) -> Result<(), ApiError> {
    vaults.forget(Path::new(&folder))
}

/// Closes a vault; it heads "Open recent" (R-3.6.149), in the macOS menu too.
///
/// # Errors
/// The vault isn't open.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_close_vault<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<(), ApiError> {
    vaults.close(&vault)?;
    // Its live side ends with it: the others no longer see this computer in it (R-3.6.176).
    crate::live::vault_closed(&app, &vault);
    crate::menu::refresh(&app);
    Ok(())
}

/// What opening a folder the user picked would do: open a vault, or make the plain folder one
/// (R-3.6.149), which the UI asks about first.
///
/// # Errors
/// As [`Vaults::folder_kind`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_folder_kind(vaults: State<'_, Vaults>, folder: String) -> Result<FolderKind, ApiError> {
    vaults.folder_kind(Path::new(&folder))
}

/// The vaults closed on this device, newest first, each saying whether it can be reached
/// (R-3.6.149).
#[tauri::command(async)]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // Tauri passes managed state by value.
pub fn core_recent_vaults(vaults: State<'_, Vaults>) -> Vec<RecentVaultView> {
    vaults.recent_views()
}

/// Opens a vault from "Open recent" (R-3.6.149).
///
/// # Errors
/// As [`Vaults::open_recent`].
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_open_recent_vault<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    folder: String,
) -> Result<VaultSummary, ApiError> {
    let open = vaults.open_recent(Path::new(&folder), Some(app.clone()))?;
    crate::menu::refresh(&app);
    Ok(open.summary())
}

/// Empties "Open recent" (R-3.6.149), in the macOS menu too.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_clear_recent_vaults<R: Runtime>(app: AppHandle<R>, vaults: State<'_, Vaults>) {
    vaults.clear_recent();
    crate::menu::refresh(&app);
}

/// Tasks for a query, across the scope's vaults, merged by the first vault's view; a vault
/// whose query fails is listed beside the others' tasks (R-3.6.30, R-3.6.31). `status` is the
/// list's "To do · Done · All" choice (R-3.10.18); none lists what the query asks for. `assign`
/// is its "Assigned to" choice (R-3.10.28); none is everyone.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_query_tasks(
    vaults: State<'_, Vaults>,
    scope: Scope,
    query: TaskQuery,
    status: Option<StatusChoice>,
    assign: Option<Assignee>,
) -> Result<TaskQueryResult, ApiError> {
    merge::task_results(vaults.each(&scope, |open| {
        (
            open.id.clone(),
            open.session()
                .query_tasks_for(&query, status, assign.as_ref()),
        )
    })?)
}

/// The notes tree (R-3.10.14): the vault's folders with their direct notes, or one folder's
/// subtree with `root`.
///
/// # Errors
/// An unknown vault or root.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_folders(
    vaults: State<'_, Vaults>,
    vault: String,
    root: Option<String>,
) -> Result<Vec<FolderEntry>, ApiError> {
    vaults.get(&vault)?.session().list_folders(root.as_deref())
}

/// One task with its detail.
///
/// # Errors
/// An unknown vault or task.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_get_task(vaults: State<'_, Vaults>, task: TaskAddress) -> Result<TaskDetail, ApiError> {
    vaults.get(&task.vault)?.session().get_task(&task)
}

/// A task's context pack (R-3.10.34): what "Give this to an agent" shows before it goes.
///
/// # Errors
/// An unknown vault or task; options the pack refuses.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_get_task_context(
    vaults: State<'_, Vaults>,
    task: TaskAddress,
    options: ContextOptions,
) -> Result<ContextPack, ApiError> {
    vaults
        .get(&task.vault)?
        .session()
        .get_task_context(&task, &options)
}

/// Projects across the scope.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_projects(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<ProjectSummary>, ApiError> {
    Ok(vaults
        .each(&scope, |v| v.session().list_projects())?
        .into_iter()
        .flatten()
        .collect())
}

/// Notes across the scope, each vault's in path order; with `limit`, the first that many.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_notes(
    vaults: State<'_, Vaults>,
    scope: Scope,
    limit: Option<usize>,
) -> Result<Vec<NoteSummary>, ApiError> {
    Ok(vaults
        .each(&scope, |v| v.session().list_notes(limit))?
        .into_iter()
        .flatten()
        .take(limit.unwrap_or(usize::MAX))
        .collect())
}

/// Saved views across the scope.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_views(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<NoteSummary>, ApiError> {
    Ok(vaults
        .each(&scope, |v| v.session().list_views())?
        .into_iter()
        .flatten()
        .collect())
}

/// Assignee handles in use across the scope, once each.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_assignees(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<String>, ApiError> {
    Ok(merge::assignees(
        vaults.each(&scope, |v| v.session().list_assignees())?,
    ))
}

/// Every agent known in the scope's vaults, with its card (R-3.3.88, R-3.10.33): one entry per
/// vault an agent is known in, each vault's in its own order.
///
/// # Errors
/// An unknown vault; history can't be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_agents(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<AgentSummary>, ApiError> {
    let mut out = Vec::new();
    for agents in vaults.each(&scope, |open| open.session().list_agents())? {
        out.extend(agents?);
    }
    Ok(out)
}

/// Changes an agent's `label`, `color` or `claim` in the vault's `config.toml` as the app
/// (R-3.3.88, R-3.10.33).
///
/// # Errors
/// An unknown vault; as the session's `set_agent`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_set_agent(
    vaults: State<'_, Vaults>,
    vault: String,
    name: String,
    change: AgentChange,
) -> Result<(), ApiError> {
    vaults
        .get(&vault)?
        .session()
        .set_agent(&name, &change, &ACTOR)
}

/// Whom a task can be assigned to in the scope's vaults (R-3.10.45): each vault's people list,
/// one after another.
///
/// # Errors
/// An unknown vault; as the session's `people`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_people(vaults: State<'_, Vaults>, scope: Scope) -> Result<Vec<Person>, ApiError> {
    let mut out = Vec::new();
    for people in vaults.each(&scope, |open| open.session().people())? {
        out.extend(people?);
    }
    Ok(out)
}

/// A vault's collaborators file for Settings → People (R-3.10.45).
///
/// # Errors
/// An unknown vault; storage errors.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_people_file(vaults: State<'_, Vaults>, vault: String) -> Result<PeopleFile, ApiError> {
    vaults.get(&vault)?.session().people_file()
}

/// The handle a collaborator named `name` would get now (R-3.10.45), shown before saving.
///
/// # Errors
/// An unknown vault; storage errors.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_default_person_handle(
    vaults: State<'_, Vaults>,
    vault: String,
    name: String,
) -> Result<String, ApiError> {
    vaults.get(&vault)?.session().default_person_handle(&name)
}

/// Adds a collaborator as the app (R-3.10.46); the handle written.
///
/// # Errors
/// An unknown vault; as the session's `add_person`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_add_person(
    vaults: State<'_, Vaults>,
    vault: String,
    name: String,
    handle: Option<String>,
) -> Result<String, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .add_person(&name, handle.as_deref(), &ACTOR)
}

/// Changes a collaborator's display name as the app (R-3.10.46).
///
/// # Errors
/// An unknown vault; as the session's `set_person`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_set_person(
    vaults: State<'_, Vaults>,
    vault: String,
    handle: String,
    name: String,
) -> Result<(), ApiError> {
    vaults
        .get(&vault)?
        .session()
        .set_person(&handle, &name, &ACTOR)
}

/// Removes a collaborator as the app (R-3.10.46).
///
/// # Errors
/// An unknown vault; as the session's `remove_person`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_remove_person(
    vaults: State<'_, Vaults>,
    vault: String,
    handle: String,
) -> Result<(), ApiError> {
    vaults.get(&vault)?.session().remove_person(&handle, &ACTOR)
}

/// "Start a new list": moves a damaged collaborators file aside as the app (R-3.10.46); the
/// path it was moved to.
///
/// # Errors
/// An unknown vault; as the session's `set_aside_members_file`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_set_aside_members_file(
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<String, ApiError> {
    vaults.get(&vault)?.session().set_aside_members_file(&ACTOR)
}

/// Records a connected agent in the vault's `config.toml` as the app (R-3.10.46, R-3.6.124);
/// whether anything was written.
///
/// # Errors
/// An unknown vault; as the session's `register_agent`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_register_agent(
    vaults: State<'_, Vaults>,
    vault: String,
    name: String,
    label: Option<String>,
) -> Result<bool, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .register_agent(&name, label.as_deref(), &ACTOR)
}

/// Each agent's activity by local day in the scope's vaults (R-3.10.37): one entry per vault.
///
/// # Errors
/// An unknown vault; history can't be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_agent_activity(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<AgentActivity>, ApiError> {
    let mut out = Vec::new();
    for activity in vaults.each(&scope, |open| open.session().agent_activity())? {
        out.extend(activity?);
    }
    Ok(out)
}

/// The read log grouped for the Agents timeline in the scope's vaults (R-3.10.36), newest first
/// across them.
///
/// # Errors
/// An unknown vault; a bad `since`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_agent_reads(
    vaults: State<'_, Vaults>,
    scope: Scope,
    filter: ReadsFilter,
) -> Result<Vec<AgentReads>, ApiError> {
    let mut out = Vec::new();
    for reads in vaults.each(&scope, |open| open.session().agent_reads(&filter))? {
        out.extend(reads?);
    }
    newest_first(&mut out);
    Ok(out)
}

/// Orders read groups of several vaults (each vault's newest first) by their newest read, as a
/// time: RFC 3339 texts with fractions of different lengths don't sort as text (R-3.10.7). A
/// group whose time doesn't parse goes last; equal times keep their order.
fn newest_first(groups: &mut [AgentReads]) {
    groups.sort_by_cached_key(|g| {
        std::cmp::Reverse(
            g.reads
                .last()
                .and_then(|r| r.time.parse::<jiff::Timestamp>().ok()),
        )
    });
}

/// Whether the read log is on for every vault in scope on this device (R-3.3.97, R-3.6.90):
/// off when any of them has it off, so turning it on is always offered where one is off.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_reads_enabled(vaults: State<'_, Vaults>, scope: Scope) -> Result<bool, ApiError> {
    Ok(vaults
        .each(&scope, |open| open.session().reads_enabled())?
        .into_iter()
        .all(|on| on))
}

/// Turns the read log on or off in every vault in scope on this device (R-3.6.90).
///
/// # Errors
/// An unknown vault; storage errors (the vaults before it keep the change).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_set_reads_enabled(
    vaults: State<'_, Vaults>,
    scope: Scope,
    on: bool,
) -> Result<(), ApiError> {
    for open in vaults.scoped(&scope)? {
        open.session().set_reads_enabled(on)?;
    }
    Ok(())
}

/// "Forget what agents read" in every vault in scope on this device (R-3.6.90): how many reads
/// were forgotten.
///
/// # Errors
/// An unknown vault; storage errors.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_forget_reads(vaults: State<'_, Vaults>, scope: Scope) -> Result<usize, ApiError> {
    let mut forgotten = 0;
    for open in vaults.scoped(&scope)? {
        forgotten += open.session().forget_reads()?;
    }
    Ok(forgotten)
}

/// A note with the core's parse.
///
/// # Errors
/// An unknown vault or note.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_read_note(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
) -> Result<NoteDocument, ApiError> {
    vaults.get(&vault)?.session().read_note(&note_path(&path)?)
}

/// The core's parse of text the editor holds, not yet saved (R-3.6.49). Needs no vault.
///
/// # Errors
/// A path that isn't one.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_parse_note(path: String, text: String) -> Result<ParsedNote, ApiError> {
    vault_core::session::parse_note(&path, text)
}

/// The check of a procedure being written (R-3.10.52, R-3.6.165): null for text that is no
/// procedure, else its parts and its per-note problems. Needs no vault.
///
/// # Errors
/// A path that isn't one.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_procedure_check(
    path: String,
    text: String,
) -> Result<Option<vault_core::session::api::ProcedureCheck>, ApiError> {
    vault_core::session::procedure_check(&path, text)
}

/// One of the "/" menu's procedure items (Decision, Section, Input) on a procedure the editor
/// holds, the cursor on `line`: its replacements and the selection afterwards (R-3.10.53,
/// R-3.6.99). Needs no vault.
///
/// # Errors
/// Text that is no procedure, a line it does not have, a name that can be no input (with its
/// refusal), or an edit that would not read back (`invalid`).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_edit_procedure(
    text: String,
    line: u32,
    op: vault_core::session::api::ProcedureOp,
) -> Result<vault_core::session::api::ProcedureEdit, ApiError> {
    vault_core::session::edit_procedure(&text, line, &op)
}

/// One table op on the table whose first line is `table_line` in text the editor holds: the
/// replacement it makes and the cell to focus (R-3.1.69, R-3.6.65). Needs no vault.
///
/// # Errors
/// No table on that line, a row or column the table cannot take, or an edit that would not read
/// back (`invalid`).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_edit_table(
    text: String,
    table_line: u32,
    op: vault_core::format::TableOp,
) -> Result<vault_core::format::TableEdit, ApiError> {
    vault_core::session::edit_table(&text, table_line, &op)
}

/// A new pipe table of `columns` × `rows`, the header row counted, without a line break after
/// its last row (R-3.1.69, R-3.6.66). Needs no vault.
///
/// # Errors
/// No columns or rows, or more than the core's bound (`invalid`).
#[tauri::command(async)]
pub fn core_new_table(columns: usize, rows: usize) -> Result<String, ApiError> {
    vault_core::session::new_table(columns, rows)
}

/// The order the capture grammar for `locale` reads numeric dates in (R-3.7.12), which the date
/// field follows with "Follow language" (R-3.6.7). Needs no vault.
///
/// # Errors
/// A locale with no grammar.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_capture_date_order(locale: String) -> Result<vault_core::capture::DateOrder, ApiError> {
    vault_core::session::capture_date_order(&locale)
}

/// What a text for whoever works on a task would be written as in its `Context:` list
/// (R-3.1.72), which "Add a note for the agent" asks before listing it (R-3.6.85). Needs no
/// vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
#[must_use]
pub fn core_context_text(text: String) -> vault_core::session::api::ContextTextCheck {
    vault_core::session::context_text_check(&text)
}

/// What links to a note.
///
/// # Errors
/// An unknown vault, or a path that isn't one.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_backlinks(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
) -> Result<Vec<Backlink>, ApiError> {
    Ok(vaults.get(&vault)?.session().backlinks(&note_path(&path)?))
}

/// The link graph of a vault (R-3.10.47, R-3.2.37): a note's neighbourhood or an overview.
///
/// # Errors
/// An unknown vault; as the session's `graph`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_graph(
    vaults: State<'_, Vaults>,
    vault: String,
    request: GraphRequest,
) -> Result<Subgraph, ApiError> {
    vaults.get(&vault)?.session().graph(&request)
}

/// A page of a note-health list of a vault (R-3.10.47, R-3.2.36).
///
/// # Errors
/// An unknown vault; as the session's `note_health`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_note_health(
    vaults: State<'_, Vaults>,
    vault: String,
    request: HealthRequest,
) -> Result<HealthPage, ApiError> {
    vaults.get(&vault)?.session().note_health(&request)
}

/// Stats of a vault (R-3.10.47, R-3.2.36 to R-3.2.39).
///
/// # Errors
/// An unknown vault; as the session's `stats`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_stats(
    vaults: State<'_, Vaults>,
    vault: String,
    request: StatsRequest,
) -> Result<Stats, ApiError> {
    vaults.get(&vault)?.session().stats(&request)
}

/// What a link written in the note `from` points at (R-3.2.22), for the editor's Ctrl/Cmd-click
/// (R-3.6.19); `null` when nothing matches.
///
/// # Errors
/// An unknown vault, or a path that isn't one.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_resolve_link(
    vaults: State<'_, Vaults>,
    vault: String,
    from: String,
    link: LinkRef,
) -> Result<Option<LinkTarget>, ApiError> {
    Ok(vaults
        .get(&vault)?
        .session()
        .resolve_link(&note_path(&from)?, &link))
}

/// The text of a link from `from` to `to`, checked to resolve back (R-3.10.38).
///
/// # Errors
/// An unknown vault or note; as the session's `link_for`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_link_for(
    vaults: State<'_, Vaults>,
    vault: String,
    from: String,
    to: LinkTo,
    text: Option<String>,
    in_table_cell: bool,
) -> Result<String, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .link_for(&note_path(&from)?, &to, text.as_deref(), in_table_cell)
}

/// What each link written in `from` points at now, for chips (R-3.10.38).
///
/// # Errors
/// An unknown vault or note.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_link_states(
    vaults: State<'_, Vaults>,
    vault: String,
    from: String,
    links: Vec<LinkQuery>,
) -> Result<Vec<LinkState>, ApiError> {
    Ok(vaults
        .get(&vault)?
        .session()
        .link_states(&note_path(&from)?, &links))
}

/// What a link's preview card shows (R-3.10.38), or none.
///
/// # Errors
/// An unknown vault or note.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_link_preview(
    vaults: State<'_, Vaults>,
    vault: String,
    from: String,
    link: LinkQuery,
) -> Result<Option<LinkPreview>, ApiError> {
    Ok(vaults
        .get(&vault)?
        .session()
        .link_preview(&note_path(&from)?, &link))
}

/// What a note embed draws (R-3.10.40): the note or its section, nested embeds resolved.
///
/// # Errors
/// An unknown vault or note.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_embed(
    vaults: State<'_, Vaults>,
    vault: String,
    from: String,
    link: LinkQuery,
) -> Result<Embed, ApiError> {
    Ok(vaults
        .get(&vault)?
        .session()
        .embed(&note_path(&from)?, &link))
}

/// The vault's bookmarks (R-3.3.99).
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_bookmarks(vaults: State<'_, Vaults>, vault: String) -> Result<Bookmarks, ApiError> {
    Ok(vaults.get(&vault)?.session().bookmarks())
}

/// The template notes by title (R-3.10.39).
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_templates(
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<Vec<NoteSummary>, ApiError> {
    Ok(vaults.get(&vault)?.session().templates())
}

/// The vault's procedures by title, each with its project and inputs (R-3.10.43).
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_procedures(
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<Vec<ProcedureSummary>, ApiError> {
    Ok(vaults.get(&vault)?.session().procedures())
}

/// The procedures offered where a run is started (R-3.10.43, R-3.10.44; §Q4 (a)): in the
/// project `project`, its own first, then the vault-wide ones; without one, only the vault-wide
/// ones.
///
/// # Errors
/// An unknown vault.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_offered_procedures(
    vaults: State<'_, Vaults>,
    vault: String,
    project: Option<String>,
) -> Result<Vec<ProcedureSummary>, ApiError> {
    Ok(vaults
        .get(&vault)?
        .session()
        .offered_procedures(project.as_deref()))
}

/// What starting a procedure would write (R-3.10.54, R-3.6.118): the run's title and target,
/// its steps and the procedure's sections, read without writing.
///
/// # Errors
/// An unknown vault; as `start_procedure` (an input's refusal included).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_preview_run(
    vaults: State<'_, Vaults>,
    vault: String,
    request: vault_core::session::api::RunPreviewRequest,
) -> Result<vault_core::session::api::RunPreview, ApiError> {
    vaults.get(&vault)?.session().preview_run(&request)
}

/// What "Insert template" puts at the cursor of the note `into` (R-3.10.39).
///
/// # Errors
/// An unknown vault, template or path.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_template_text(
    vaults: State<'_, Vaults>,
    vault: String,
    template: String,
    into: Option<String>,
) -> Result<Expanded, ApiError> {
    let into = into.as_deref().map(note_path).transpose()?;
    vaults
        .get(&vault)?
        .session()
        .template_text(&note_path(&template)?, into.as_ref())
}

/// Notes, headings and tasks matching text, across the scope: the suggestion search
/// (R-3.2.24) of `[[` and the capture pickers. `from`, the note a link is being written in, is
/// left out of the notes; it names a note of a one-vault scope. With `limit`, only the first that
/// many hits of the whole answer.
///
/// # Errors
/// An unknown vault; `invalid` for a bad `from`, or one with every vault in scope.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_suggest(
    vaults: State<'_, Vaults>,
    scope: Scope,
    text: String,
    kinds: Vec<SearchKind>,
    from: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, ApiError> {
    let from = from.as_deref().map(note_path).transpose()?;
    if from.is_some() && matches!(scope, Scope::All) {
        return Err(ApiError::invalid("`from` names a note of one vault"));
    }
    Ok(vaults
        .each(&scope, |v| {
            v.session()
                .suggest_at_most(&text, &kinds, from.as_ref(), limit)
        })?
        .into_iter()
        .flatten()
        .take(limit.unwrap_or(usize::MAX))
        .collect())
}

/// Ranked search across the scope (R-3.2.29), each vault's hits merged by score
/// (`merge::search_results`).
///
/// # Errors
/// An unknown vault; the search index failing.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_search(
    vaults: State<'_, Vaults>,
    scope: Scope,
    request: SearchRequest,
) -> Result<SearchResult, ApiError> {
    let results = vaults
        .each(&scope, |v| v.session().search(&request))?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    Ok(merge::search_results(results, request.limit))
}

/// The search index of each vault in the scope (R-3.3.76): notes, tasks and how far its PDFs
/// were read (R-3.2.48), for Settings → Search and the search page's line.
///
/// # Errors
/// An unknown vault; the search index failing.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_search_status(
    vaults: State<'_, Vaults>,
    scope: Scope,
    locale: Option<String>,
) -> Result<Vec<SearchIndexStatus>, ApiError> {
    vaults
        .each(&scope, |v| {
            v.session().search_index_status(locale.as_deref())
        })?
        .into_iter()
        .collect()
}

/// "Read PDFs again" (R-3.2.48): forgets the text read of the vault's PDFs, so the scan reads
/// them anew; answers how many PDFs there are.
///
/// # Errors
/// An unknown vault; the index failing.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_read_pdfs_again(vaults: State<'_, Vaults>, vault: String) -> Result<usize, ApiError> {
    let open = vaults.get(&vault)?;
    let n = open.session().read_pdfs_again()?;
    open.wake_pdfs();
    Ok(n)
}

/// Applies ops as the app. In a vault on a sync server, "Take this" and "Release claim" count
/// only once the server committed them, and the app's person is the account's member handle
/// there (R-3.4.30, R-3.6.70; [`crate::sync::claims`]).
///
/// # Errors
/// As the session's `apply_ops`; a claim or release in a vault on a server `unavailable` when
/// the server can't confirm it (field `server`: offline or signed out).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_apply_ops(
    vaults: State<'_, Vaults>,
    accounts: State<'_, crate::accounts::Accounts>,
    vault: String,
    ops: Vec<Op>,
) -> Result<ApplyResult, ApiError> {
    let open = vaults.get(&vault)?;
    let store = accounts.store();
    // The confirmed claim reaches the server with the blocking client, which must not run on
    // the async runtime's threads.
    if let Some(confirmed) =
        crate::accounts::blocking(|| crate::sync::claims::apply(&open, &store, &ops, &ACTOR))
    {
        return confirmed;
    }
    open.session().apply_ops(&ops, &ACTOR)
}

/// Undoes a change as the app.
///
/// # Errors
/// As the session's `undo`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_undo(
    vaults: State<'_, Vaults>,
    vault: String,
    change: String,
) -> Result<ApplyResult, ApiError> {
    vaults.get(&vault)?.session().undo(&change, &ACTOR)
}

/// Undoes an actor's changes since a time as the app (R-3.10.42); `dry_run` writes nothing and
/// says what a run would do.
///
/// # Errors
/// As the session's `undo_since`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_undo_since(
    vaults: State<'_, Vaults>,
    vault: String,
    request: UndoSince,
    dry_run: bool,
) -> Result<BulkUndo, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .undo_since(&request, &ACTOR, dry_run)
}

/// Undoes these changes as the app, newest first (R-3.10.42): "Undo" after a bulk undo.
///
/// # Errors
/// As the session's `undo_changes`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_undo_changes(
    vaults: State<'_, Vaults>,
    vault: String,
    changes: Vec<String>,
    dry_run: bool,
) -> Result<BulkUndo, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .undo_changes(&changes, &ACTOR, dry_run)
}

/// Restores what an outside write overwrote, as the app (R-3.10.32): merged back with the 3-way
/// merge, keeping both.
///
/// # Errors
/// As the session's `restore`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_restore(
    vaults: State<'_, Vaults>,
    vault: String,
    change: String,
) -> Result<ApplyResult, ApiError> {
    vaults.get(&vault)?.session().restore(&change, &ACTOR)
}

/// Parses capture text with the first vault's settings (its week start, today); `date_order`
/// (`dmy`, `mdy`, `ymd`; JavaScript `dateOrder`) is the user's date format, which numeric dates
/// are read in, or null for the locale's order (R-3.7.12).
///
/// # Errors
/// No vault is open; an unknown locale.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_capture_preview(
    vaults: State<'_, Vaults>,
    text: String,
    ignored: Vec<Span>,
    locale: String,
    vault: Option<String>,
    date_order: Option<vault_core::capture::DateOrder>,
) -> Result<CapturePreview, ApiError> {
    // The vault a `#Name` is looked up in (R-3.7.15): the one named, else the first.
    let open = match vault {
        Some(id) => vaults.get(&id)?,
        None => vaults
            .all()
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::unavailable("no vault is open"))?,
    };
    let session = open.session();
    session.capture_preview(&text, &ignored, &locale, date_order)
}

/// The project a title edit names (`title_project`): its first new `#Name`, whether that
/// project exists and its key, or null (R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md).
///
/// # Errors
/// An unknown vault or task.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_title_project(
    vaults: State<'_, Vaults>,
    task: TaskAddress,
    title: String,
) -> Result<Option<vault_core::capture::CaptureProject>, ApiError> {
    vaults
        .get(&task.vault)?
        .session()
        .title_project(&task, &title)
}

/// Saves a capture as the app.
///
/// # Errors
/// As the session's `capture`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_capture(
    vaults: State<'_, Vaults>,
    request: CaptureRequest,
) -> Result<CaptureResult, ApiError> {
    vaults
        .get(&request.vault)?
        .session()
        .capture(&request, &ACTOR)
}

/// The Changes feed across the scope, newest first.
///
/// # Errors
/// An unknown vault; history can't be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_history(
    vaults: State<'_, Vaults>,
    scope: Scope,
    filter: HistoryFilter,
) -> Result<Vec<ChangeEntry>, ApiError> {
    let lists = vaults
        .each(&scope, |open| open.session().history(&filter))?
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    Ok(merge::history(lists, filter.limit))
}

/// How many changes in the scope are unreviewed (R-3.6.23): the Changes item's count in the
/// sidebar, asked after every change, so a count from each vault's log, not a page of the feed
/// (the owner, 2026-12-09: a page of 500 per vault per change).
///
/// # Errors
/// An unknown vault; history can't be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_history_unreviewed_count(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<usize, ApiError> {
    vaults
        .each(&scope, |open| open.session().unreviewed_count())?
        .into_iter()
        .sum()
}

/// A note's versions, newest first, as far as history keeps them (R-3.10.41).
///
/// # Errors
/// As the session's `note_versions`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_note_versions(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
    limit: Option<usize>,
) -> Result<NoteVersions, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .note_versions(&note_path(&path)?, limit)
}

/// One version's text (R-3.10.41).
///
/// # Errors
/// As the session's `read_version`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_read_version(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
    change: String,
) -> Result<VersionText, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .read_version(&note_path(&path)?, &change)
}

/// Restores a version as the app (R-3.10.41): a new change that can be undone.
///
/// # Errors
/// As the session's `restore_version`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_restore_version(
    vaults: State<'_, Vaults>,
    vault: String,
    path: String,
    change: String,
    expected: Option<ContentHash>,
) -> Result<ApplyResult, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .restore_version(&note_path(&path)?, &change, expected, &ACTOR)
}

/// The notes deleted within the retention period, or since `since` (R-3.10.41).
///
/// # Errors
/// As the session's `deleted_notes`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_deleted_notes(
    vaults: State<'_, Vaults>,
    vault: String,
    since: Option<String>,
) -> Result<Vec<DeletedNote>, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .deleted_notes(since.as_deref())
}

/// Review mode doesn't exist in the core yet (every change comes back reviewed).
///
/// # Errors
/// Always `unavailable`.
#[tauri::command(async)]
pub fn core_acknowledge(vault: String, changes: Vec<String>) -> Result<(), ApiError> {
    let _ = (vault, changes);
    Err(ApiError::unavailable("review mode is not in the core yet"))
}

/// Sets "Check for changes by other programs" (R-3.6.87): seconds, 0 for off; applies at
/// once to every open vault.
///
/// # Errors
/// `invalid` for an interval the setting doesn't offer.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn agents_set_change_check(vaults: State<'_, Vaults>, seconds: u64) -> Result<(), ApiError> {
    vaults.change_check().set(seconds)
}

/// The open conflicts of the vaults of `scope` (R-3.6.24, `Session::conflicts`): the conflict
/// callouts in their notes and the conflict copies of other files, each vault's in path and line
/// order; the sidebar's count, the Conflicts page and a note's cards read them.
///
/// # Errors
/// `notFound` for a vault that isn't open; storage errors.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_list_conflicts(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<vault_core::session::api::Conflict>, ApiError> {
    let mut out = Vec::new();
    for conflicts in vaults.each(&scope, |open| open.session().conflicts())? {
        out.extend(conflicts?);
    }
    Ok(out)
}

/// The sync of every open vault, and the most urgent of them for the sidebar (R-3.4.35): `local`
/// while no open vault is on a server.
#[tauri::command(async)]
#[must_use]
#[allow(clippy::needless_pass_by_value)] // Tauri passes managed state by value.
pub fn core_sync_status(vaults: State<'_, Vaults>) -> crate::sync::SyncSummary {
    crate::sync::summary(&vaults)
}

/// A conflict a sync tool or git left, as the conflict card shows it (R-3.6.142): the core's
/// conflict and what differs between its two versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncConflictCard {
    /// The conflict.
    #[serde(flatten)]
    pub conflict: SyncConflict,
    /// What differs, line by line (`removed`: only in this note; `added`: only in the other).
    pub differences: Vec<DiffLine>,
}

/// The conflicts sync tools and git left in the vaults of `scope` (R-3.1.86, R-3.1.87,
/// R-3.6.142), each vault's in path order.
///
/// # Errors
/// `notFound` for a vault that isn't open; storage errors.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_sync_conflicts(
    vaults: State<'_, Vaults>,
    scope: Scope,
) -> Result<Vec<SyncConflictCard>, ApiError> {
    let mut out = Vec::new();
    for conflicts in vaults.each(&scope, |open| {
        open.session().sync_conflicts().map(|conflicts| {
            conflicts
                .into_iter()
                .map(|conflict| SyncConflictCard {
                    differences: conflict.differences(),
                    conflict,
                })
                .collect::<Vec<_>>()
        })
    })? {
        out.extend(conflicts?);
    }
    Ok(out)
}

/// Resolves a conflict a sync tool or git left as the app (R-3.6.142): Merge, Keep this or
/// Keep the copy (the other side); each write a change the app's Undo takes back.
///
/// # Errors
/// As the session's `resolve_sync_conflict` (`conflict` when either version changed since).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_resolve_sync_conflict(
    vaults: State<'_, Vaults>,
    vault: String,
    request: ResolveSyncConflict,
) -> Result<ApplyResult, ApiError> {
    vaults
        .get(&vault)?
        .session()
        .resolve_sync_conflict(&request, &ACTOR)
}

/// The notice about the sync tools the vault's folder is in (R-3.6.141), when this device has
/// something new to be told; `null` otherwise.
///
/// # Errors
/// `notFound` for a vault that isn't open.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_sync_notice(
    vaults: State<'_, Vaults>,
    vault: String,
) -> Result<Option<SyncNotice>, ApiError> {
    Ok(vaults.get(&vault)?.session().sync_notice())
}

/// Hides the sync notice on this device (R-3.6.141).
///
/// # Errors
/// `notFound` for a vault that isn't open; storage errors.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_dismiss_sync_notice(vaults: State<'_, Vaults>, vault: String) -> Result<(), ApiError> {
    vaults.get(&vault)?.session().dismiss_sync_notice()
}

/// Tells Dropbox to leave the vault's `.allmend/local` alone (R-3.3.118), at the person's click
/// after the notice said what follows (R-3.6.141).
///
/// # Errors
/// `notFound` for a vault that isn't open; `unavailable` where the attribute can't be set.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_exclude_from_dropbox(vaults: State<'_, Vaults>, vault: String) -> Result<(), ApiError> {
    vaults.get(&vault)?.session().exclude_from_dropbox()
}

/// "Use Allmend's merge with git" (R-3.6.143) for a vault in a git repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GitMerge {
    /// What setting it up writes, with the CLI the app installs (R-3.6.74) as the driver
    /// (R-3.3.120); `written` after it wrote it.
    Ready(GitSetup),
    /// The repository's top folder: this build carries no `allmend` for git to run, so
    /// `allmend init --git` from a terminal sets it up.
    NoCli {
        /// The repository's top folder.
        repository: String,
    },
}

/// Shows (`apply` false) or writes (`apply` true) what setting up Allmend's merge with git
/// writes for the vault (R-3.3.120, R-3.6.143), as the app.
///
/// # Errors
/// `unavailable` when the vault is in no git repository; `invalid` to write it with no CLI to
/// run (no per-user copy, R-3.6.74: the answer is then `no_cli`); else as the session's
/// `git_setup`.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn core_git_merge<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    connect: State<'_, crate::connect::Connect>,
    vault: String,
    apply: bool,
) -> Result<GitMerge, ApiError> {
    let open = vaults.get(&vault)?;
    let mut session = open.session();
    // Only the per-user copy: the driver's path stays in `.git/config` (R-3.6.143).
    if let Some(cli) = connect.git_cli(&app) {
        return Ok(GitMerge::Ready(session.git_setup(&cli, apply, &ACTOR)?));
    }
    if apply {
        return Err(ApiError::invalid(
            "no `allmend` to run as git's merge driver",
        ));
    }
    // Only whether the vault is in a repository: nothing is shown or written with it.
    let repository = session
        .git_setup(Path::new(crate::cli_copy::CLI_NAME), false, &ACTOR)?
        .repository;
    Ok(GitMerge::NoCli { repository })
}

#[cfg(test)]
mod tests {
    use super::{
        ACTOR, OpenVault, Vaults, ZoneWatch, nested_vault, newest_first, open_session, simplified,
        take_in, without_verbatim_prefix,
    };
    use std::path::{Path, PathBuf};
    use vault_core::history::Actor;
    use vault_core::paths::VaultPath;
    use vault_core::vault::{NewContent, WatchEvent};

    // R-3.2.48, R-3.6.74: the app reads PDFs with the `allmend` sidecar beside its program
    // unless a helper was set (as the bridge tests set one); the set one applies to the vaults
    // opened after it.
    #[test]
    fn r_3_2_48_vaults_read_pdfs_with_the_sidecar_unless_a_helper_is_set() {
        use vault_core::pdf::runner::Helper;
        let exe = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
        let sidecar = exe
            .parent()
            .unwrap_or_else(|| panic!("a folder"))
            .join(crate::cli_copy::CLI_NAME);
        let vaults = Vaults::default();
        assert_eq!(vaults.pdf_helper(), Helper::allmend(sidecar.clone()));
        assert_eq!(super::bundled_pdf_helper(), Helper::allmend(sidecar));
        let other = Helper::allmend("/elsewhere/allmend".into());
        vaults.set_pdf_helper(other.clone());
        assert_eq!(vaults.pdf_helper(), other);
    }

    // The owner, 2026-12-09 (several large vaults open were slow to start and to answer): the
    // vaults' own work runs at once, each item on its own thread, and the answers keep the
    // items' order.
    #[test]
    fn work_on_several_vaults_runs_at_once_in_their_order() {
        use std::sync::{Condvar, Mutex};
        use std::time::Duration;
        let items: Vec<usize> = (0..5).collect();
        let arrived = (Mutex::new(0usize), Condvar::new());
        // Each waits until all have started: only work run at once gets there.
        let out = super::in_parallel(&items, |i| {
            let (count, all) = &arrived;
            let mut n = count.lock().unwrap_or_else(|e| panic!("{e}"));
            *n += 1;
            all.notify_all();
            let (n, timeout) = all
                .wait_timeout_while(n, Duration::from_secs(10), |n| *n < items.len())
                .unwrap_or_else(|e| panic!("{e}"));
            assert!(
                !timeout.timed_out(),
                "{} of {} ran at once",
                *n,
                items.len()
            );
            i * 10
        });
        assert_eq!(out, [0, 10, 20, 30, 40]);
        assert_eq!(super::in_parallel(&[7usize], |i| i + 1), [8]);
        assert!(
            super::in_parallel(&Vec::<usize>::new(), |i| *i).is_empty(),
            "nothing to do"
        );
        // A panic in one is raised again.
        let panicked = std::panic::catch_unwind(|| {
            super::in_parallel(&[1usize, 2], |i| assert_ne!(*i, 2, "the second fails"))
        });
        assert!(panicked.is_err());
    }

    // R-3.6.33, R-3.2.48 (the owner, 2026-12-09): the remembered vaults are read at once and
    // listed in their remembered order; their PDF scans start only once the startup opens are
    // done, so they don't slow them.
    #[test]
    fn startup_opens_read_the_vaults_at_once_and_start_the_pdf_scans_after() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let folders: Vec<PathBuf> = ["C", "A", "B", "D"]
            .iter()
            .map(|name| {
                let folder = dir.path().join(name);
                std::fs::create_dir_all(folder.join(".allmend")).unwrap_or_else(|e| panic!("{e}"));
                std::fs::write(folder.join("Note.md"), format!("# {name}\n"))
                    .unwrap_or_else(|e| panic!("{e}"));
                folder
            })
            .collect();
        let file = dir.path().join("mounts.json");
        // The second entry names the first's vault again: opened once.
        let mut remembered = folders.clone();
        remembered.insert(1, folders[0].join("."));
        std::fs::write(
            &file,
            serde_json::json!({ "folders": remembered }).to_string(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let vaults = Vaults::default();
        vaults.set_pdf_helper(vault_core::pdf::runner::Helper::allmend(
            "/no/such/allmend".into(),
        ));
        vaults.remember_in(file);
        vaults.start_begins();
        let starting = vaults.start_ends();
        let opened = vaults.restore::<tauri::test::MockRuntime>(None);
        let roots: Vec<PathBuf> = opened.iter().map(|v| v.root().to_path_buf()).collect();
        let canonical: Vec<PathBuf> = folders
            .iter()
            .map(|f| f.canonicalize().map_or_else(|e| panic!("{e}"), simplified))
            .collect();
        // The first vault twice (its own folder, then the same by another name), then the others.
        let mut expected = vec![canonical[0].clone()];
        expected.extend(canonical.iter().cloned());
        assert_eq!(roots, expected);
        let listed: Vec<PathBuf> = vaults
            .all()
            .iter()
            .map(|v| v.root().to_path_buf())
            .collect();
        assert_eq!(
            listed, canonical,
            "listed once each, in the remembered order"
        );
        assert!(
            vaults.all().iter().all(|v| super::lock(&v.pdfs).is_none()),
            "no PDF scan while the app starts"
        );
        drop(starting);
        assert!(
            vaults.all().iter().all(|v| super::lock(&v.pdfs).is_some()),
            "every PDF scan once it started"
        );
        // A vault opened after the start reads its PDFs at once.
        let later = dir.path().join("Later");
        std::fs::create_dir_all(later.join(".allmend")).unwrap_or_else(|e| panic!("{e}"));
        let open = vaults
            .open::<tauri::test::MockRuntime>(&later, None)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(super::lock(&open.pdfs).is_some());
        for v in vaults.all() {
            vaults.close(&v.id).unwrap_or_else(|e| panic!("{e:?}"));
        }
    }

    // R-3.2.48: a vault opened while the startup ends still reads its PDFs. The open is held at
    // `remember` (just before it is listed, after its watcher thread took the change check),
    // and the startup ends right then, over a list without the vault.
    #[test]
    fn r_3_2_48_a_vault_opened_as_the_startup_ends_reads_its_pdfs() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let folder = dir.path().join("Opened");
        std::fs::create_dir_all(folder.join(".allmend")).unwrap_or_else(|e| panic!("{e}"));
        let vaults = Vaults::default();
        vaults.set_pdf_helper(vault_core::pdf::runner::Helper::allmend(
            "/no/such/allmend".into(),
        ));
        vaults.start_begins();
        let starting = vaults.start_ends();
        let open = std::thread::scope(|s| {
            let remembered = super::lock(&vaults.remembered);
            let opening = s.spawn(|| {
                vaults
                    .open::<tauri::test::MockRuntime>(&folder, None)
                    .unwrap_or_else(|e| panic!("{e:?}"))
            });
            while std::sync::Arc::strong_count(&vaults.change_check) == 1 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            drop(starting);
            drop(remembered);
            opening
                .join()
                .unwrap_or_else(|e| std::panic::resume_unwind(e))
        });
        assert!(super::lock(&open.pdfs).is_some(), "its PDF scan started");
        vaults.close(&open.id).unwrap_or_else(|e| panic!("{e:?}"));
    }

    // R-3.3.12, E9: a history compaction that fails while the app opens a vault never stops
    // the open, and is one warning in the shell's log, no error. A compaction marker that is a
    // directory stands in for storage that fails.
    #[test]
    fn r_3_3_12_a_failed_compaction_is_logged_as_one_warning() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path();
        // A plain folder becomes a vault (R-3.3.3).
        let created = crate::logged(|| {
            open_session("v", root, None, None).unwrap_or_else(|e| panic!("{e}"));
        });
        assert_eq!(created, "");
        let marker = root.join(vault_core::history::COMPACTED_PATH);
        let _ = std::fs::remove_file(&marker);
        std::fs::create_dir_all(&marker).unwrap_or_else(|e| panic!("{e}"));
        let log = crate::logged(|| {
            open_session("v", root, None, None).unwrap_or_else(|e| panic!("{e}"));
        });
        test_support::assert_one_warning(
            &log,
            "history compaction failed, history was left as it was: ",
        );
    }

    // Portable paths (docs/spec/01-vault-format.md): the path the user sees has no verbatim
    // prefix.
    #[test]
    fn verbatim_prefixes_are_dropped() {
        assert_eq!(
            without_verbatim_prefix(r"\\?\C:\Users\me\Notes").as_deref(),
            Some(r"C:\Users\me\Notes")
        );
        assert_eq!(
            without_verbatim_prefix(r"\\?\UNC\server\share\Notes").as_deref(),
            Some(r"\\server\share\Notes")
        );
        assert_eq!(without_verbatim_prefix(r"\\?\Volume{x}\Notes"), None);
        assert_eq!(without_verbatim_prefix("/home/me/Notes"), None);
        assert_eq!(
            simplified(PathBuf::from("/home/me/Notes")),
            PathBuf::from("/home/me/Notes")
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_opened_folder_is_named_without_the_verbatim_prefix() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let vaults = Vaults::default();
        let open = vaults
            .open::<tauri::Wry>(dir.path(), None)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!open.id.starts_with(r"\\?\"), "{}", open.id);
        vaults.close(&open.id).unwrap_or_else(|e| panic!("{e}"));
    }

    // R-3.6.28: the walk for a vault below a plain folder, and its bound.
    #[test]
    fn r_3_6_28_nested_vaults_are_found_within_the_bound() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        std::fs::create_dir_all(root.join("a/b/c/.allmend"))?;
        std::fs::write(root.join("a/note.md"), "x")?;
        assert_eq!(nested_vault(root, 8, 1000), Some(root.join("a/b/c")));
        // Deeper than the bound: not found, so the folder may become a vault (assumed).
        // `a/b/c` is three levels down.
        assert_eq!(nested_vault(root, 2, 1000), None);
        assert_eq!(nested_vault(root, 3, 1000), Some(root.join("a/b/c")));
        // More entries than the bound: not found.
        assert_eq!(nested_vault(root, 8, 2), None);
        // The folder's own `.allmend/` is not one below it.
        let own = tempfile::tempdir()?;
        std::fs::create_dir(own.path().join(".allmend"))?;
        assert_eq!(nested_vault(own.path(), 8, 1000), None);
        Ok(())
    }

    // R-3.6.28: a symbolic link to a vault elsewhere is not followed.
    #[cfg(unix)]
    #[test]
    fn r_3_6_28_links_are_not_followed() -> std::io::Result<()> {
        let elsewhere = tempfile::tempdir()?;
        std::fs::create_dir(elsewhere.path().join(".allmend"))?;
        let dir = tempfile::tempdir()?;
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("link"))?;
        assert_eq!(nested_vault(dir.path(), 8, 1000), None);
        Ok(())
    }

    #[test]
    fn opening_a_missing_folder_is_not_found() {
        let vaults = Vaults::default();
        let error = vaults
            .open::<tauri::Wry>(Path::new("/no/such/folder"), None)
            .err();
        assert_eq!(error.map(|e| e.code), Some("notFound"));
    }

    // R-3.6.32: a change of the device's zone is noticed once, and a zone seen before again
    // is a change back.
    #[test]
    fn r_3_6_32_a_change_of_zone_is_noticed_once() -> Result<(), jiff::Error> {
        let watch = ZoneWatch::default();
        assert!(
            !watch.changed(jiff::tz::TimeZone::system()),
            "the zone at start"
        );
        let berlin = jiff::tz::TimeZone::get("Europe/Berlin")?;
        let tokyo = jiff::tz::TimeZone::get("Asia/Tokyo")?;
        // A fixed offset no device zone is, then Berlin: a change either way.
        assert!(watch.changed(jiff::tz::TimeZone::fixed(jiff::tz::offset(13))));
        assert!(watch.changed(berlin.clone()));
        assert!(!watch.changed(berlin.clone()));
        assert!(watch.changed(tokyo));
        assert!(watch.changed(berlin));
        Ok(())
    }

    /// The task `id`'s place in `session`.
    fn task_at(session: &vault_core::session::Session, id: &str) -> vault_core::ops::TaskRef {
        let id = vault_core::ids::TaskId::parse(id).unwrap_or_else(|e| panic!("{e}"));
        let t = session
            .index()
            .task_by_id(&id)
            .unwrap_or_else(|| panic!("no task {id}"));
        vault_core::ops::TaskRef {
            path: t.note_path().clone(),
            index: t.position(),
        }
    }

    /// The status `session` shows for the task `id`.
    fn status_of(session: &vault_core::session::Session, id: &str) -> Option<String> {
        let id = vault_core::ids::TaskId::parse(id).unwrap_or_else(|e| panic!("{e}"));
        session
            .index()
            .task_by_id(&id)
            .and_then(|t| t.shown_status().map(str::to_owned))
    }

    /// What the watcher reports for `path` now (as `Watcher` builds it).
    fn event_for(open: &OpenVault, path: &VaultPath) -> WatchEvent {
        let seen = open
            .session()
            .vault()
            .observe(path, &Actor::External)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("nothing to report for {path}"));
        WatchEvent::FileChanged {
            path: seen.path,
            new_hash: seen.hash,
            change: seen.change.map(Box::new),
        }
    }

    // R-3.10.1, R-3.6.20: a claim another Allmend process wrote (the CLI's `claim --as`, which
    // records its own history) is taken in and reported to the UI; the app's own write, read
    // already, reports nothing, so it causes no reload. Decision
    // 2026-11-30-the-watcher-reports-what-changed-on-disk.
    #[test]
    fn r_3_10_1_take_in_reports_other_processes_writes_and_not_its_own() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path();
        std::fs::write(
            root.join("Agents.md"),
            "# Agents\n- [ ] Launch @assign(agent:scout) @id(t-launch)\n- [ ] Mine @id(t-mine)\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let open = OpenVault::for_tests(root);
        let path = VaultPath::new("Agents.md").unwrap_or_else(|e| panic!("{e}"));
        // Another process: its own session on the folder, claiming as an agent.
        let mut other = open_session("v", root, None, None).unwrap_or_else(|e| panic!("{e}"));
        let scout = Actor::Agent("scout".into());
        let who = other.claimant(&scout, None, Some("one"));
        let claimed = other
            .claim(&task_at(&other, "t-launch"), &who, false, &scout)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(
            matches!(claimed, vault_core::session::ClaimResult::Claimed { .. }),
            "{claimed:?}"
        );
        let claimed_status = status_of(&other, "t-launch");
        assert!(claimed_status.is_some());
        assert_ne!(status_of(&open.session(), "t-launch"), claimed_status);
        let event = event_for(&open, &path);
        // History has the claim already: the watcher records nothing.
        assert!(
            matches!(&event, WatchEvent::FileChanged { change: None, .. }),
            "{event:?}"
        );
        assert_eq!(take_in(&open, vec![event]), Some(vec![path.clone()]));
        assert_eq!(status_of(&open.session(), "t-launch"), claimed_status);
        // The app's own write: in the session already, nothing to tell the UI.
        {
            let mut session = open.session();
            let me = session.claimant(&ACTOR, None, None);
            let at = task_at(&session, "t-mine");
            let mine = session
                .claim(&at, &me, false, &ACTOR)
                .unwrap_or_else(|e| panic!("{e:?}"));
            assert!(
                matches!(mine, vault_core::session::ClaimResult::Claimed { .. }),
                "{mine:?}"
            );
        }
        assert_eq!(take_in(&open, vec![event_for(&open, &path)]), None);
        // A change outside any vault is still recorded and reported.
        let text =
            std::fs::read_to_string(root.join("Agents.md")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join("Agents.md"), format!("{text}- [ ] From vim\n"))
            .unwrap_or_else(|e| panic!("{e}"));
        let event = event_for(&open, &path);
        assert!(
            matches!(
                &event,
                WatchEvent::FileChanged {
                    change: Some(_),
                    ..
                }
            ),
            "{event:?}"
        );
        assert_eq!(take_in(&open, vec![event]), Some(vec![path]));
        // Another process rewrites an attachment in place and records it (a sync pull): the
        // session holds no content of it, so it is reported for the file page to fetch again.
        let scan = VaultPath::new("scan.png").unwrap_or_else(|e| panic!("{e}"));
        let write = |bytes: &[u8], expected| {
            other
                .vault()
                .write(&scan, expected, &NewContent::Bytes(bytes.to_vec()), &scout)
                .unwrap_or_else(|e| panic!("{e}"))
        };
        write(b"one", None);
        let event = event_for(&open, &scan);
        assert_eq!(take_in(&open, vec![event]), Some(vec![scan.clone()]));
        let first = event_for(&open, &scan);
        let WatchEvent::FileChanged { new_hash, .. } = &first else {
            panic!("{first:?}")
        };
        write(b"two", new_hash.as_ref());
        let event = event_for(&open, &scan);
        assert!(
            matches!(&event, WatchEvent::FileChanged { change: None, .. }),
            "{event:?}"
        );
        assert_eq!(take_in(&open, vec![event]), Some(vec![scan]));
    }

    #[test]
    fn r_3_10_36_read_groups_of_several_vaults_newest_first_by_time() {
        use vault_core::session::api::{AgentReads, ReadItem};
        use vault_core::vault::reads::ReadKind;
        let group = |vault: &str, time: &str| AgentReads {
            vault: vault.into(),
            actor: "agent:claude".into(),
            task: None,
            task_title: Some(vault.into()),
            day: "2026-11-25".into(),
            reads: vec![ReadItem {
                time: time.into(),
                kind: ReadKind::Note,
                path: Some("a.md".into()),
                id: None,
            }],
        };
        // As text "…05Z" sorts after "…05.5Z"; as times it is earlier.
        let mut groups = vec![
            group("a", "2026-11-25T10:00:05Z"),
            group("b", "2026-11-25T10:00:05.5Z"),
            group("c", "not a time"),
            group("d", "2026-11-25T10:00:06.25Z"),
        ];
        newest_first(&mut groups);
        let order: Vec<&str> = groups
            .iter()
            .filter_map(|g| g.task_title.as_deref())
            .collect();
        assert_eq!(order, ["d", "b", "a", "c"]);
    }
}
