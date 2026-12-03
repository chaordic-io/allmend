// SPDX-License-Identifier: AGPL-3.0-or-later
//! The file watcher (native only; R-3.3.13): notices changes to the vault folder, records the
//! ones made outside any vault in history, and reports every file that changed on disk.
//!
//! Raw events from the `notify` crate are collected until the folder has been quiet for the
//! debounce interval, then each touched path is checked once: its content hash is compared with
//! history's newest record of it. Writes made through a vault (in this or any other process) are
//! in history already, so only real outside changes are recorded. Recording and reporting are
//! separate: every checked file is reported, with the record when this check made one, because
//! a write by another Allmend process (the CLI, `allmend mcp`) is new to this process's readers
//! though history has it (R-3.10.1). Readers compare the hash with what they hold to skip their
//! own writes. Editors that save through a temporary file and a rename produce one change of
//! the target; the temporary file is gone by the time it is checked and leaves nothing behind.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use notify::event::{AccessKind, AccessMode, EventKind};
use notify::{Event, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::history::{Actor, ChangeRecord};
use crate::paths::VaultPath;

use super::{ContentHash, Observed, Vault, VaultError, is_watch_ignored};

/// How the watcher runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchOptions {
    /// How long the folder must be quiet before changes are checked.
    pub debounce: Duration,
    /// Who outside changes are attributed to: [`Actor::External`] for the app's own watcher, or
    /// the actor `allmend watch --as …` names (docs/spec/03-agents-mcp-cli.md "Attribution").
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
    /// A file's content may have changed on disk; history has the change.
    FileChanged {
        /// The file.
        path: VaultPath,
        /// Its new hash (`None`: it was removed).
        new_hash: Option<ContentHash>,
        /// The history record the watcher made, when the change was made outside any vault;
        /// `None` when a vault had recorded it already (this process's own write, or another
        /// Allmend process's: the CLI, `allmend mcp`).
        change: Option<Box<ChangeRecord>>,
    },
    /// Checking or recording a change failed; the watcher keeps running.
    Error(String),
    /// A sandbox's "Check connection" created its event file in the vault's root
    /// (`probe::EVENT_PREFIX`, R-3.3.93): the code it names. Never a change: the file is a
    /// temporary one, so nothing lists, records or reports it otherwise.
    Probe {
        /// The check's code.
        code: String,
    },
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
        // Only events that can change content: opening a file or listing a folder does not, and
        // the watcher's own reads would otherwise report the files it just checked, again and
        // again ([`may_change`]).
        let config = notify::Config::default()
            .with_event_kinds(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE);
        let mut notify =
            RecommendedWatcher::new(raw_tx, config).map_err(|e| watch_error(&root, &e))?;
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
                for code in probe_codes(root, &event.paths) {
                    let _ = out.send(WatchEvent::Probe { code });
                }
                if may_change(event.kind) {
                    pending.extend(event.paths);
                    last_event = Instant::now();
                }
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
        vault.observe_all(&options.actor)
    } else {
        let paths = std::mem::take(pending);
        check_paths(vault, root, &options.actor, &paths)
    };
    match changes {
        Ok(changes) => {
            for seen in changes {
                let _ = out.send(WatchEvent::FileChanged {
                    path: seen.path,
                    new_hash: seen.hash,
                    change: seen.change.map(Box::new),
                });
            }
        }
        Err(e) => {
            let _ = out.send(WatchEvent::Error(e.to_string()));
        }
    }
}

/// Whether an event can mean new content: anything but an access, except a file closed after
/// writing. A backend that ignores the event mask still reports opens and reads, as the
/// watcher's own checks cause them; taken as changes, they would be checked and reported every
/// debounce interval, forever (2026-11-30).
fn may_change(kind: EventKind) -> bool {
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

/// The codes of the sandbox checks whose event files are among `paths` (R-3.3.93), each once.
fn probe_codes(root: &Path, paths: &[PathBuf]) -> BTreeSet<String> {
    paths
        .iter()
        .filter_map(|p| relative(root, p))
        .filter_map(|rel| super::probe::event_code(&rel).map(str::to_owned))
        .collect()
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
) -> Result<Vec<Observed>, VaultError> {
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
        out.extend(vault.observe(path, actor)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use notify::event::{AccessKind, AccessMode, CreateKind, DataChange, EventKind, ModifyKind};
    use notify::event::{RemoveKind, RenameMode};

    use super::may_change;

    #[test]
    fn r_3_3_13_only_a_close_after_writing_counts_among_accesses() {
        // R-3.3.13: the fallback for a backend that ignores the event mask. Decision
        // 2026-11-30-the-watcher-reports-what-changed-on-disk.
        for kind in [
            EventKind::Access(AccessKind::Close(AccessMode::Write)),
            EventKind::Create(CreateKind::File),
            EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            EventKind::Remove(RemoveKind::File),
            EventKind::Any,
            EventKind::Other,
        ] {
            assert!(may_change(kind), "{kind:?}");
        }
        for kind in [
            EventKind::Access(AccessKind::Open(AccessMode::Any)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Access(AccessKind::Close(AccessMode::Any)),
            EventKind::Access(AccessKind::Read),
            EventKind::Access(AccessKind::Any),
        ] {
            assert!(!may_change(kind), "{kind:?}");
        }
    }
}
