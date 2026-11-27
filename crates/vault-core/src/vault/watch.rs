//! The file watcher (native only; R-3.3.13): notices changes other programs make to the vault
//! folder, records them in history and reports them.
//!
//! Raw events from the `notify` crate are collected until the folder has been quiet for the
//! debounce interval, then each touched path is checked once: its content hash is compared with
//! history's newest record of it. Writes made through a vault (in this or any other process) are
//! in history already, so only real outside changes are recorded and reported. Editors that save
//! through a temporary file and a rename produce one change of the target; the temporary file
//! is gone by the time it is checked and leaves nothing behind.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::history::{Actor, ChangeRecord};
use crate::paths::VaultPath;

use super::{ContentHash, Vault, VaultError, is_watch_ignored};

/// How the watcher runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchOptions {
    /// How long the folder must be quiet before changes are checked.
    pub debounce: Duration,
    /// Who outside changes are attributed to: [`Actor::External`] for the app's own watcher, or
    /// the actor `mimirbase watch --as …` names (docs/spec/03-agents-mcp-cli.md "Attribution").
    pub actor: Actor,
}

impl Default for WatchOptions {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(150),
            actor: Actor::External,
        }
    }
}

/// What the watcher reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// A file changed outside the vault's write path; history has the change.
    FileChanged {
        /// The file.
        path: VaultPath,
        /// Its new hash (`None`: it was removed).
        new_hash: Option<ContentHash>,
        /// The history record.
        change: Box<ChangeRecord>,
    },
    /// Checking or recording a change failed; the watcher keeps running.
    Error(String),
}

/// A running watcher. Events arrive on [`Watcher::events`]; dropping it stops the watcher.
pub struct Watcher {
    events: Receiver<WatchEvent>,
    notify: Option<RecommendedWatcher>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

impl Watcher {
    /// Starts watching the vault folder `root` (the folder of the vault's [`super::NativeFs`]).
    ///
    /// # Errors
    /// The operating system refused to watch the folder.
    pub fn start(vault: Vault, root: &Path, options: WatchOptions) -> Result<Self, VaultError> {
        let root = root
            .canonicalize()
            .map_err(|e| super::FsError::io("watch", &root.display(), &e))?;
        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
        let mut notify = notify::recommended_watcher(raw_tx).map_err(|e| watch_error(&root, &e))?;
        notify
            .watch(&root, RecursiveMode::Recursive)
            .map_err(|e| watch_error(&root, &e))?;
        let (tx, events) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("vault-watch".into())
            .spawn(move || run(&vault, &root, &options, &raw_rx, &tx))
            .map_err(|e| super::FsError::io("watch", "thread", &e))?;
        Ok(Self {
            events,
            notify: Some(notify),
            thread: Some(thread),
        })
    }

    /// The reported changes, in the order they were checked.
    #[must_use]
    pub fn events(&self) -> &Receiver<WatchEvent> {
        &self.events
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // Dropping the notify watcher closes the raw channel, which ends the thread.
        self.notify.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join(); // a panicked watcher thread has nothing left to report
        }
    }
}

fn watch_error(root: &Path, e: &notify::Error) -> VaultError {
    VaultError::Fs(super::FsError::Io {
        op: "watch",
        path: root.display().to_string(),
        kind: std::io::ErrorKind::Other,
        message: e.to_string(),
    })
}

fn run(
    vault: &Vault,
    root: &Path,
    options: &WatchOptions,
    raw: &Receiver<notify::Result<Event>>,
    out: &Sender<WatchEvent>,
) {
    let mut pending: BTreeSet<PathBuf> = BTreeSet::new();
    let mut rescan = false;
    let mut last_event = Instant::now();
    loop {
        match raw.recv_timeout(options.debounce) {
            Ok(Ok(event)) => {
                rescan |= event.need_rescan();
                pending.extend(event.paths);
                last_event = Instant::now();
                continue;
            }
            Ok(Err(e)) => {
                rescan = true;
                let _ = out.send(WatchEvent::Error(e.to_string()));
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                flush(vault, root, options, &mut pending, &mut rescan, out);
                return;
            }
        }
        if (!pending.is_empty() || rescan) && last_event.elapsed() >= options.debounce {
            flush(vault, root, options, &mut pending, &mut rescan, out);
        }
    }
}

fn flush(
    vault: &Vault,
    root: &Path,
    options: &WatchOptions,
    pending: &mut BTreeSet<PathBuf>,
    rescan: &mut bool,
    out: &Sender<WatchEvent>,
) {
    let changes = if std::mem::take(rescan) {
        pending.clear();
        vault.reconcile(&options.actor)
    } else {
        let paths = std::mem::take(pending);
        check_paths(vault, root, &options.actor, &paths)
    };
    match changes {
        Ok(changes) => {
            for change in changes {
                let _ = out.send(WatchEvent::FileChanged {
                    path: change.path.clone(),
                    new_hash: change.after,
                    change: Box::new(change),
                });
            }
        }
        Err(e) => {
            let _ = out.send(WatchEvent::Error(e.to_string()));
        }
    }
}

/// The vault path of an absolute path under `root`, if it is one.
fn relative(root: &Path, abs: &Path) -> Option<String> {
    let rel = abs.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    let joined = parts?.join("/");
    (!joined.is_empty()).then_some(joined)
}

fn check_paths(
    vault: &Vault,
    root: &Path,
    actor: &Actor,
    paths: &BTreeSet<PathBuf>,
) -> Result<Vec<ChangeRecord>, VaultError> {
    let mut files: BTreeSet<VaultPath> = BTreeSet::new();
    let mut added_folders: Vec<String> = Vec::new();
    let mut gone: Vec<String> = Vec::new();
    for abs in paths {
        let Some(rel) = relative(root, abs) else {
            continue;
        };
        if is_watch_ignored(&rel) {
            continue;
        }
        if abs.is_dir() {
            added_folders.push(format!("{rel}/"));
            continue;
        }
        if !abs.exists() {
            // Possibly a removed folder: every file history knows under it.
            gone.push(format!("{rel}/"));
        }
        match VaultPath::new(&rel) {
            Ok(path) if path.as_str() == rel => {
                files.insert(path);
            }
            // Not portable or not NFC: `list` reports it; history leaves it out.
            _ => {}
        }
    }
    let under = |path: &VaultPath, folders: &[String]| {
        folders
            .iter()
            .any(|f| path.as_str().starts_with(f.as_str()))
            && !is_watch_ignored(path.as_str())
    };
    if !gone.is_empty() {
        vault.history().refresh()?;
        files.extend(
            vault
                .history()
                .known_paths()
                .into_iter()
                .filter(|p| under(p, &gone)),
        );
    }
    if !added_folders.is_empty() {
        files.extend(
            vault
                .fs()
                .list()?
                .files
                .into_iter()
                .filter(|p| under(p, &added_folders)),
        );
    }
    let mut out = Vec::new();
    for path in &files {
        out.extend(vault.record_external(path, actor)?);
    }
    Ok(out)
}
