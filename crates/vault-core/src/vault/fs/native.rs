// SPDX-License-Identifier: AGPL-3.0-or-later
//! The native [`Fs`]: a real folder on local disk.
//!
//! Atomic writes go through a temporary file in the target's folder, flushed, then renamed over
//! the target, and the folder is flushed too (R-3.3.2). The compare-and-swap uses an atomic
//! exchange of the temporary file and the target (`renameat2(RENAME_EXCHANGE)` on Linux and
//! Android, `RENAME_SWAP` on Apple platforms), so the content it replaces is exactly the content it
//! checked, even when another program writes at the same moment (R-3.3.7). Where the exchange is
//! not available (Windows, or a file system that refuses it) it checks the hash immediately before
//! a plain rename.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::paths::VaultPath;
use crate::vault::hash::ContentHash;

use super::lease::{self, LeaseConfig};
use super::{
    Fs, FsError, LOCAL_DIR, Listing, SkipReason, SkippedPath, Stamp, SwapOutcome, SyncLockGuard,
    TEMP_MARKER, is_local, is_temp_name,
};

/// How many times a swap that met another writer tries to put the newest content back.
const MAX_RESTORE_ROUNDS: usize = 8;

/// The lock file every writer of a vault holds around its writes (R-3.3.7), and with it the
/// lock folder ([`lease`]), which also holds across a VM's shared folder.
const LOCK_FILE: &str = "write.lock";

/// The folder of the sync lock file, `.allmend/local/sync/` (R-3.4.21).
const SYNC_LOCK_DIR: &str = concat!(vault_dir!(), "/local/sync");

/// The lock file a sync client holds for a whole round or confirmed write (R-3.4.21): a kernel
/// lock, so one client of the folder syncs at a time whatever process it runs in.
const SYNC_LOCK_FILE: &str = "sync.lock";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A vault kept as a folder on local disk.
#[derive(Debug, Clone)]
pub struct NativeFs {
    root: PathBuf,
    atomic_exchange: bool,
    /// This computer's device (R-3.3.115), when the caller knows it: the lock folder's
    /// records carry it and the vault's device stamp is checked against it.
    device: Option<String>,
    /// This computer (R-3.3.116, R-3.1.86), when the caller knows it.
    computer: Option<crate::vault::device::Computer>,
    #[cfg(test)]
    seams: Seams,
    /// Test only: where this writer keeps its lock file and lock folder instead of
    /// `.allmend/local/`, so two writers on one folder model a mount the lock does not cross.
    #[cfg(test)]
    locks_at: Option<PathBuf>,
}

/// Test-only switches that model a mount the kernel lock does not cross (R-3.3.7), so the
/// lock folder can be tested on one machine; not compiled outside the crate's own tests.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seams {
    /// Take the lock file's kernel lock (off: as on a mount whose locks stay on one side).
    pub kernel_lock: bool,
    /// Take the lock folder (off: the lock as it was before the folder, for comparison).
    pub lock_dir: bool,
    /// The lock folder's timings.
    pub lease: LeaseConfig,
    /// A pause between the check and the rename of the swap without an exchange, which
    /// widens its window.
    pub swap_pause: std::time::Duration,
    /// Called with the vault's root before each write that replaces content is checked
    /// against the lock, to act as another writer at that moment.
    pub before_write: Option<fn(&Path)>,
}

/// The release build's switches: the kernel lock and the lock folder, always.
#[cfg(not(test))]
#[derive(Debug, Clone, Copy)]
struct Seams {
    kernel_lock: bool,
    lock_dir: bool,
    lease: LeaseConfig,
}

#[cfg(test)]
impl Default for Seams {
    fn default() -> Self {
        Self {
            kernel_lock: true,
            lock_dir: true,
            lease: LeaseConfig::default(),
            swap_pause: std::time::Duration::ZERO,
            before_write: None,
        }
    }
}

impl NativeFs {
    /// The vault in the folder `root`, using the platform's atomic exchange where it exists.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            atomic_exchange: cfg!(any(
                target_os = "linux",
                target_os = "android",
                target_vendor = "apple"
            )),
            device: None,
            computer: None,
            #[cfg(test)]
            seams: Seams::default(),
            #[cfg(test)]
            locks_at: None,
        }
    }

    /// The vault in `root`, using only renames and hard links, as on Windows. The compare-and-swap
    /// then has a short window in which another program's write can be replaced (R-3.3.7). For
    /// file systems that refuse the exchange, and for testing the fallback.
    #[must_use]
    pub fn portable(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            atomic_exchange: false,
            device: None,
            computer: None,
            #[cfg(test)]
            seams: Seams::default(),
            #[cfg(test)]
            locks_at: None,
        }
    }

    /// The same vault written by the device `device` (R-3.3.115, [`crate::vault::device`]): the
    /// desktop app and the CLI pass the device of the computer's user account; a writer that has
    /// none (a sandbox) passes nothing and judges no other device.
    #[must_use]
    pub fn with_device(mut self, device: Option<&crate::vault::DeviceId>) -> Self {
        self.device = device.map(|d| d.as_str().to_owned());
        self
    }

    /// The same vault on the computer `computer` (R-3.3.116, R-3.1.86): the desktop app and the
    /// CLI pass [`crate::vault::device::this_computer`]; tests pass one of their own.
    #[must_use]
    pub fn with_computer(mut self, computer: Option<crate::vault::device::Computer>) -> Self {
        self.computer = computer;
        self
    }

    /// The same vault with its lock file and lock folder in `dir`, out of the other writers'
    /// sight: a mount the lock does not cross (R-3.3.93's tests).
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_private_locks(mut self, dir: impl Into<PathBuf>) -> Self {
        self.locks_at = Some(dir.into());
        self
    }

    /// The folder of the lock file and the lock folder: `.allmend/local/`.
    fn lock_home(&self) -> PathBuf {
        #[cfg(test)]
        if let Some(dir) = &self.locks_at {
            return dir.clone();
        }
        self.root.join(LOCAL_DIR)
    }

    /// The same vault with the test switches `seams`.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_seams(mut self, seams: Seams) -> Self {
        self.seams = seams;
        self
    }

    /// The test switches; outside the crate's tests, the kernel lock and the lock folder
    /// with their real timings, always.
    #[cfg(test)]
    fn seams(&self) -> Seams {
        self.seams
    }

    #[cfg(test)]
    fn pause_in_swap(&self) {
        std::thread::sleep(self.seams.swap_pause);
    }

    #[cfg(not(test))]
    #[allow(clippy::unused_self)] // the test build reads its switches from `self`
    fn seams(&self) -> Seams {
        Seams {
            kernel_lock: true,
            lock_dir: true,
            lease: LeaseConfig::default(),
        }
    }

    #[cfg(not(test))]
    #[allow(clippy::unused_self)] // the test build pauses here
    fn pause_in_swap(&self) {}

    /// [`FsError::LockLost`] when this thread holds the vault's lock folder and it is no longer
    /// its own, or may not be (R-3.3.7): checked before every write that replaces content.
    fn may_write(&self) -> Result<(), FsError> {
        #[cfg(test)]
        if let Some(hook) = self.seams.before_write {
            hook(&self.root);
        }
        lease::check_current(&self.root).map_err(|lease::Lost| FsError::LockLost)
    }

    /// The vault's folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The absolute path of a vault path.
    #[must_use]
    pub fn absolute(&self, path: &VaultPath) -> PathBuf {
        let mut out = self.root.clone();
        out.extend(path.segments());
        out
    }

    fn parent_dir(&self, path: &VaultPath) -> PathBuf {
        path.parent()
            .map_or_else(|| self.root.clone(), |p| self.absolute(&p))
    }

    /// Removes the folders that held `path` and are empty now, innermost first, up to the vault
    /// root, outside `.allmend/`. A folder the vault empties is removed (R-3.3.1, R-3.3.5): on
    /// storage that folds case one left behind would keep its spelling for the next file
    /// created in any spelling of it (R-3.10.16). A folder made empty on purpose
    /// ([`Fs::create_folder`]) is never touched here: only a removal or rename out of it prunes.
    /// Best effort: a folder that is not empty, or cannot be removed, ends it.
    fn prune_empty(&self, path: &VaultPath) {
        if path.as_str().starts_with(concat!(vault_dir!(), "/")) {
            return;
        }
        let mut folder = path.parent();
        while let Some(f) = folder {
            if fs::remove_dir(self.absolute(&f)).is_err() {
                return;
            }
            folder = f.parent();
        }
    }

    /// Creates the folder that will hold `path`.
    fn ensure_parent(&self, op: &'static str, path: &VaultPath) -> Result<PathBuf, FsError> {
        let dir = self.parent_dir(path);
        fs::create_dir_all(&dir).map_err(|e| FsError::io(op, path, &e))?;
        Ok(dir)
    }

    /// Writes `data` to a new temporary file in `dir`, flushed to disk.
    fn write_temp(dir: &Path, path: &VaultPath, data: &[u8]) -> Result<PathBuf, FsError> {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!("{TEMP_MARKER}{}-{n}", std::process::id()));
        let result = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .and_then(|mut file| {
                file.write_all(data)?;
                file.sync_all()
            });
        match result {
            Ok(()) => Ok(temp),
            Err(e) => {
                let _ = fs::remove_file(&temp); // best effort: the write already failed
                Err(FsError::io("write", path, &e))
            }
        }
    }

    fn read_abs(path: &VaultPath, abs: &Path) -> Result<Option<Vec<u8>>, FsError> {
        match fs::read(abs) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(FsError::io("read", path, &e)),
        }
    }

    /// Renames `from` to `to` unless `to` exists. `Ok(false)` if it exists.
    fn rename_no_replace(&self, path: &VaultPath, from: &Path, to: &Path) -> Result<bool, FsError> {
        if self.atomic_exchange {
            match platform::rename_no_replace(from, to) {
                Ok(()) => return Ok(true),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
                Err(e) if !platform::is_unsupported(&e) => {
                    return Err(FsError::io("rename", path, &e));
                }
                Err(_) => {} // fall through to the portable way
            }
        }
        // A hard link fails if the target exists, which makes create-if-absent atomic.
        match fs::hard_link(from, to) {
            Ok(()) => {
                fs::remove_file(from).map_err(|e| FsError::io("rename", path, &e))?;
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(_) => {
                // No hard links on this file system: check, then rename (a short window).
                if to.symlink_metadata().is_ok() {
                    return Ok(false);
                }
                fs::rename(from, to).map_err(|e| FsError::io("rename", path, &e))?;
                Ok(true)
            }
        }
    }

    fn sync_dir(dir: &Path) {
        // Flushes the folder entry of a rename. Best effort: not every platform can open a folder,
        // and the data itself is already flushed.
        #[cfg(unix)]
        if let Ok(d) = File::open(dir) {
            let _ = d.sync_all();
        }
        #[cfg(not(unix))]
        let _ = dir;
    }

    /// Collects the folders under `dir` (named `prefix`) that hold no file at any depth into
    /// `out`; whether `dir` itself holds one. Unusable names and links are left out, as `walk`
    /// skips them; a skipped file still makes its folder hold one. With `shown`, hidden folders
    /// (a name starting with `.`) are not collected, nor what they hold: each is only checked
    /// for a file, which stops at the first one found. Without `out`, nothing is collected and
    /// the walk stops as soon as a file is found.
    fn walk_empty(
        dir: &Path,
        prefix: &str,
        mut out: Option<&mut Vec<VaultPath>>,
        shown: bool,
    ) -> Result<bool, FsError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound && prefix.is_empty() => return Ok(false),
            Err(e) => return Err(FsError::io("list", prefix, &e)),
        };
        let mut holds = false;
        for entry in entries {
            if holds && out.is_none() {
                return Ok(true);
            }
            let entry = entry.map_err(|e| FsError::io("list", prefix, &e))?;
            let os_name = entry.file_name();
            let Some(name) = os_name.to_str() else {
                holds = true;
                continue;
            };
            let rel = format!("{prefix}{name}");
            if is_local(&rel) {
                // `.allmend/local/` holds the vault's own files.
                holds = true;
                continue;
            }
            let kind = entry
                .file_type()
                .map_err(|e| FsError::io("list", &rel, &e))?;
            if !kind.is_dir() || kind.is_symlink() {
                holds = true;
                continue;
            }
            let hidden = shown && name.starts_with('.');
            let start = out.as_ref().map_or(0, |o| o.len());
            let inner = if hidden { None } else { out.as_deref_mut() };
            if Self::walk_empty(&entry.path(), &format!("{rel}/"), inner, shown)? {
                holds = true;
                continue;
            }
            match VaultPath::new(&rel) {
                Ok(p) if p.as_str() == rel => {
                    if let Some(o) = out.as_deref_mut().filter(|_| !hidden) {
                        o.insert(start, p);
                    }
                }
                // A folder with a name the vault cannot use is not listed (nor what it holds).
                _ => {
                    if let Some(o) = out.as_deref_mut() {
                        o.truncate(start);
                    }
                    holds = true;
                }
            }
        }
        Ok(holds)
    }

    fn walk(dir: &Path, prefix: &str, out: &mut Listing) -> Result<(), FsError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound && prefix.is_empty() => return Ok(()),
            Err(e) => return Err(FsError::io("list", prefix, &e)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| FsError::io("list", prefix, &e))?;
            found.push(entry);
        }
        for entry in found {
            let os_name = entry.file_name();
            let Some(name) = os_name.to_str() else {
                out.skipped.push(SkippedPath {
                    path: format!("{prefix}{}", os_name.to_string_lossy()),
                    reason: SkipReason::NotUtf8,
                });
                continue;
            };
            let rel = format!("{prefix}{name}");
            if is_local(&rel) || is_temp_name(name) {
                continue;
            }
            let kind = entry
                .file_type()
                .map_err(|e| FsError::io("list", &rel, &e))?;
            if kind.is_symlink() {
                out.skipped.push(SkippedPath {
                    path: rel,
                    reason: SkipReason::Symlink,
                });
            } else if kind.is_dir() {
                Self::walk(&entry.path(), &format!("{rel}/"), out)?;
            } else {
                match VaultPath::new(&rel) {
                    Ok(p) if p.as_str() == rel => out.files.push(p),
                    Ok(_) => out.skipped.push(SkippedPath {
                        path: rel,
                        reason: SkipReason::NotNfc,
                    }),
                    Err(e) => out.skipped.push(SkippedPath {
                        path: rel,
                        reason: SkipReason::NotPortable(e),
                    }),
                }
            }
        }
        Ok(())
    }

    /// Replace with an existing file: exchange where possible, else check and rename.
    fn swap_replace(
        &self,
        path: &VaultPath,
        target: &Path,
        expected: &ContentHash,
        data: &[u8],
    ) -> Result<SwapOutcome, FsError> {
        let dir = self.ensure_parent("write", path)?;
        let temp = Self::write_temp(&dir, path, data)?;
        let result = self
            .may_write()
            .and_then(|()| self.swap_replace_from(path, target, &temp, expected, data));
        let _ = fs::remove_file(&temp); // already gone unless the swap left content in it
        Self::sync_dir(&dir);
        result
    }

    fn swap_replace_from(
        &self,
        path: &VaultPath,
        target: &Path,
        temp: &Path,
        expected: &ContentHash,
        data: &[u8],
    ) -> Result<SwapOutcome, FsError> {
        if self.atomic_exchange {
            match platform::exchange(temp, target) {
                Ok(()) => {
                    let displaced = Self::read_abs(path, temp)?.unwrap_or_default();
                    if ContentHash::of(&displaced) == *expected {
                        return Ok(SwapOutcome::Swapped {
                            replaced: Some(displaced),
                        });
                    }
                    return Self::restore(path, target, temp, displaced, ContentHash::of(data));
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    return Ok(SwapOutcome::Mismatch {
                        current: Self::read_abs(path, target)?,
                        superseded: Vec::new(),
                    });
                }
                Err(e) if !platform::is_unsupported(&e) => {
                    return Err(FsError::io("write", path, &e));
                }
                Err(_) => {} // fall through to the portable way
            }
        }
        // Check immediately before the rename; another program's write in between is replaced.
        // Another Allmend writer's cannot be: it waits for the lock folder (R-3.3.7).
        let current = Self::read_abs(path, target)?;
        if current.as_deref().map(ContentHash::of).as_ref() != Some(expected) {
            return Ok(SwapOutcome::Mismatch {
                current,
                superseded: Vec::new(),
            });
        }
        self.pause_in_swap();
        fs::rename(temp, target).map_err(|e| FsError::io("write", path, &e))?;
        Ok(SwapOutcome::Swapped { replaced: current })
    }

    /// After an exchange displaced content another program wrote (`keep`, now in `temp`), puts
    /// the newest content written by others back and reports what it could not keep.
    fn restore(
        path: &VaultPath,
        target: &Path,
        temp: &Path,
        mut keep: Vec<u8>,
        mut expect_back: ContentHash,
    ) -> Result<SwapOutcome, FsError> {
        let mut superseded = Vec::new();
        for _ in 0..MAX_RESTORE_ROUNDS {
            platform::exchange(temp, target).map_err(|e| FsError::io("write", path, &e))?;
            let got = Self::read_abs(path, temp)?.unwrap_or_default();
            if ContentHash::of(&got) == expect_back {
                return Ok(SwapOutcome::Mismatch {
                    current: Some(keep),
                    superseded,
                });
            }
            // A newer write arrived meanwhile: it is the one to keep.
            expect_back = ContentHash::of(&keep);
            superseded.push(std::mem::replace(&mut keep, got));
        }
        let current = Self::read_abs(path, target)?;
        if let Some(rest) = Self::read_abs(path, temp)? {
            superseded.push(rest);
        }
        Ok(SwapOutcome::Mismatch {
            current,
            superseded,
        })
    }
}

/// How long after its last modification a file's stamp is trusted: a write within the
/// filesystem's timestamp granularity of the stamp could keep the same size and time.
const SETTLED: std::time::Duration = std::time::Duration::from_secs(2);

/// The status-change time and the file's identity ([`Stamp`]), where the platform has them.
#[cfg(unix)]
fn identity(meta: &fs::Metadata) -> (i128, (u64, u64)) {
    use std::os::unix::fs::MetadataExt as _;
    let changed = i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec());
    (changed, (meta.dev(), meta.ino()))
}

/// No status-change time or file identity off Unix: the size and modification time alone.
#[cfg(not(unix))]
fn identity(_meta: &fs::Metadata) -> (i128, (u64, u64)) {
    (0, (0, 0))
}

/// `base` joined with `parts`, unless one of the folders it passes through below `base` is a
/// symbolic link (what is written there would land where it points, and a reset would delete
/// there), a file, or cannot be read. Folders not there yet are fine: they are made as real
/// folders.
pub(crate) fn real_folder<'a>(
    base: &Path,
    parts: impl IntoIterator<Item = &'a str>,
) -> Option<PathBuf> {
    let mut path = base.to_path_buf();
    for part in parts {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => return None,
        }
    }
    Some(path)
}

impl Fs for NativeFs {
    /// `<root>/.allmend/local/`, unless a part of it is a symbolic link (the index would be
    /// written where it points) or a file. The search index checks its own folders below it
    /// the same way ([`real_folder`]).
    fn local_dir(&self) -> Option<std::path::PathBuf> {
        real_folder(&self.root, LOCAL_DIR.split('/'))
    }

    fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    fn computer(&self) -> Option<&crate::vault::device::Computer> {
        self.computer.as_ref()
    }

    fn root_dir(&self) -> Option<std::path::PathBuf> {
        Some(self.root.clone())
    }

    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        self.refuse_symlink(path)?;
        Self::read_abs(path, &self.absolute(path)).map_err(|e| self.clash(path, e))
    }

    fn exists(&self, path: &VaultPath) -> Result<bool, FsError> {
        self.refuse_symlink(path)?;
        match fs::metadata(self.absolute(path)) {
            Ok(meta) => Ok(meta.is_file()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(FsError::io("stat", path, &e)),
        }
    }

    fn len(&self, path: &VaultPath) -> Result<Option<u64>, FsError> {
        self.refuse_symlink(path)?;
        let stat = match fs::metadata(self.absolute(path)) {
            Ok(meta) if meta.is_file() => return Ok(Some(meta.len())),
            // A folder at `path` fails as a read of it does.
            Ok(_) => std::io::Error::from(ErrorKind::IsADirectory),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => e,
        };
        Err(self.clash(path, FsError::io("stat", path, &stat)))
    }

    fn stamp(&self, path: &VaultPath) -> Result<Option<Stamp>, FsError> {
        self.refuse_symlink(path)?;
        let meta = match fs::metadata(self.absolute(path)) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(FsError::io("stat", path, &e)),
        };
        let Ok(modified) = meta.modified() else {
            return Ok(None);
        };
        let Ok(since_epoch) = modified.duration_since(std::time::UNIX_EPOCH) else {
            return Ok(None);
        };
        let modified_nanos = i128::try_from(since_epoch.as_nanos()).unwrap_or(i128::MAX);
        let (changed_nanos, file_id) = identity(&meta);
        // Settled by the later of the two times: ctime moves on every change, also when a tool
        // set the modification time back to the source's.
        let latest = modified_nanos.max(changed_nanos);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i128::try_from(d.as_nanos()).unwrap_or(i128::MAX));
        let settled = now - latest >= i128::try_from(SETTLED.as_nanos()).unwrap_or(i128::MAX);
        Ok(settled.then_some(Stamp {
            len: meta.len(),
            modified_nanos,
            changed_nanos,
            file_id,
        }))
    }

    fn read_from(&self, path: &VaultPath, offset: u64) -> Result<Option<Vec<u8>>, FsError> {
        self.refuse_symlink(path)?;
        let mut file = match File::open(self.absolute(path)) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(FsError::io("read", path, &e)),
        };
        let mut out = Vec::new();
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_to_end(&mut out))
            .map_err(|e| FsError::io("read", path, &e))?;
        Ok(Some(out))
    }

    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.refuse_symlink(path)?;
        self.write_atomic_inner(path, data)
            .map_err(|e| self.clash(path, e))
    }

    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.refuse_symlink(path)?;
        self.append_inner(path, data)
            .map_err(|e| self.clash(path, e))
    }

    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.refuse_symlink(from)?;
        self.refuse_symlink(to)?;
        self.rename_inner(from, to, true)
            .map_err(|e| self.clash(to, e))
    }

    fn rename_back(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.refuse_symlink(from)?;
        self.refuse_symlink(to)?;
        self.rename_inner(from, to, false)
            .map_err(|e| self.clash(to, e))
    }

    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        self.refuse_symlink(path)?;
        self.remove_inner(path)
    }

    fn list(&self) -> Result<Listing, FsError> {
        let mut out = Listing::default();
        Self::walk(&self.root, "", &mut out)?;
        out.files.sort();
        Ok(out)
    }

    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        self.refuse_symlink(path)?;
        self.swap_inner(path, expected, new)
            .map_err(|e| self.clash(path, e))
    }

    fn create_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.refuse_symlink(path)?;
        let abs = self.absolute(path);
        if fs::symlink_metadata(&abs).is_ok_and(|m| !m.is_dir()) {
            return Err(FsError::AlreadyExists(path.clone()));
        }
        fs::create_dir_all(&abs)
            .map_err(|e| self.clash(path, FsError::io("create folder", path, &e)))?;
        Self::sync_dir(&self.parent_dir(path));
        Ok(())
    }

    fn remove_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.refuse_symlink(path)?;
        let abs = self.absolute(path);
        if !fs::symlink_metadata(&abs).is_ok_and(|m| m.is_dir()) {
            return Err(FsError::NotFound(path.clone()));
        }
        fs::remove_dir(&abs).map_err(|e| {
            // Every OS reports a folder that is not empty in its own words.
            let full = fs::read_dir(&abs).is_ok_and(|mut d| d.next().is_some());
            let kind = if full {
                ErrorKind::DirectoryNotEmpty
            } else {
                e.kind()
            };
            FsError::io("remove folder", path, &std::io::Error::new(kind, e))
        })?;
        Self::sync_dir(&self.parent_dir(path));
        Ok(())
    }

    fn empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        let mut out = Vec::new();
        Self::walk_empty(&self.root, "", Some(&mut out), false)?;
        out.sort();
        Ok(out)
    }

    fn shown_empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        let mut out = Vec::new();
        Self::walk_empty(&self.root, "", Some(&mut out), true)?;
        out.sort();
        Ok(out)
    }

    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        let dir = self.lock_home();
        let file = self.open_lock_file()?;
        let seams = self.seams();
        if seams.kernel_lock {
            file.lock()
                .map_err(|e| FsError::io("lock", LOCK_FILE, &e))?;
        }
        // Taken under the kernel lock, so of the writers on one kernel only one waits for it.
        let held = if seams.lock_dir {
            Some(
                lease::acquire(&dir, seams.lease, self.device.as_deref())
                    .map_err(|e| FsError::io("lock", lease::LOCK_DIR, &e))?,
            )
        } else {
            None
        };
        let scope = held.as_ref().map(|h| lease::enter(&self.root, h));
        let result = f();
        drop(scope);
        drop(held); // releases the lock folder
        let _ = file.unlock(); // closing the file releases the lock as well
        result
    }
    /// A kernel lock on `.allmend/local/sync/sync.lock` (`flock`, `LockFileEx`), released when
    /// the guard closes the file, or when the process ends (R-3.4.21). Each call opens the file
    /// anew, so two clients in one process on one folder exclude each other as two processes do.
    ///
    /// Refused, with nothing made, when a part of `.allmend/local/sync/` is a symbolic link or
    /// a file: the folder and the lock file would be made where it points (R-3.3.1), as the
    /// sync state beside them is refused.
    fn sync_lock(&self, wait: bool) -> Result<Option<SyncLockGuard<'_>>, FsError> {
        let dir = real_folder(&self.root, SYNC_LOCK_DIR.split('/')).ok_or_else(|| {
            let path = format!("{SYNC_LOCK_DIR}/{SYNC_LOCK_FILE}");
            VaultPath::new(&path).map_or_else(
                |e| FsError::io("lock", &path, &std::io::Error::other(e.to_string())),
                FsError::Symlink,
            )
        })?;
        let file = self.open_lock_at(&dir, SYNC_LOCK_FILE)?;
        if wait {
            file.lock()
                .map_err(|e| FsError::io("lock", SYNC_LOCK_FILE, &e))?;
        } else {
            match file.try_lock() {
                Ok(()) => {}
                Err(fs::TryLockError::WouldBlock) => return Ok(None),
                Err(fs::TryLockError::Error(e)) => {
                    return Err(FsError::io("lock", SYNC_LOCK_FILE, &e));
                }
            }
        }
        Ok(Some(Box::new(file)))
    }
}

/// What a writer found when it tried the vault's write lock without waiting, while another
/// writer said it held it ([`NativeFs::try_lock_once`]): `true` means it got that part of the
/// lock, so that part does not reach it from the other writer (a check of a sandbox's mount,
/// R-3.3.93).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LockTry {
    /// The kernel lock on `write.lock` (`flock`, `LockFileEx`) was free.
    pub kernel_free: bool,
    /// The lock folder (`write.lock.d`) could be made.
    pub folder_free: bool,
}

/// The fix for a vault whose files belong to another user (R-3.3.94), added to the error.
pub const NOT_OWNER_HINT: &str = "the vault's files belong to another user: run the sandbox or \
     container as your own user (Docker: `--user \"$(id -u):$(id -g)\"`; rootless Podman: \
     `--userns=keep-id`)";

impl NativeFs {
    /// Opens (creating it) the lock file every writer holds, `.allmend/local/write.lock`. Refused
    /// for want of permission where the vault's files belong to another user, the error says so
    /// and how to fix it (R-3.3.94).
    fn open_lock_file(&self) -> Result<File, FsError> {
        self.open_lock_at(&self.lock_home(), LOCK_FILE)
    }

    /// Opens (creating it and its folder) the lock file `name` in `dir`, with the fix in the
    /// error where the vault's files belong to another user (R-3.3.94).
    fn open_lock_at(&self, dir: &Path, name: &'static str) -> Result<File, FsError> {
        let lock_path = dir.join(name);
        fs::create_dir_all(dir)
            .and_then(|()| {
                OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&lock_path)
            })
            .map_err(|e| {
                let mut error = FsError::io("lock", name, &e);
                if e.kind() == ErrorKind::PermissionDenied
                    && owned_by_another(&[&lock_path, dir, &self.root])
                    && let FsError::Io { message, .. } = &mut error
                {
                    message.push_str("; ");
                    message.push_str(NOT_OWNER_HINT);
                }
                error
            })
    }

    /// Whether this process may open the vault's lock file for writing: `false` when it is
    /// refused for want of permission (R-3.3.93's "files owned by you").
    ///
    /// # Errors
    /// Any other failure to open it.
    pub fn lock_file_writable(&self) -> Result<bool, FsError> {
        match self.open_lock_file() {
            Ok(_) => Ok(true),
            Err(FsError::Io {
                kind: ErrorKind::PermissionDenied,
                ..
            }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Tries the vault's write lock once, without waiting, and lets it go at once (R-3.3.93):
    /// the kernel lock on `write.lock` and the lock folder, each on its own. Used only by the
    /// check of a sandbox's mount while the other side holds the lock; a writer never uses it.
    ///
    /// # Errors
    /// The lock file or the folder can't be opened or made for another reason than being held.
    pub fn try_lock_once(&self) -> Result<LockTry, FsError> {
        let file = self.open_lock_file()?;
        let kernel_free = match file.try_lock() {
            Ok(()) => {
                let _ = file.unlock(); // closing the file releases it as well
                true
            }
            Err(fs::TryLockError::WouldBlock) => false,
            Err(fs::TryLockError::Error(e)) => {
                return Err(FsError::io("lock", LOCK_FILE, &e));
            }
        };
        let folder = self.lock_home().join(lease::LOCK_DIR);
        let folder_free = match fs::create_dir(&folder) {
            Ok(()) => {
                // Empty and this writer's alone: a writer that found it there waits and then
                // makes its own, as after any release.
                let _ = fs::remove_dir(&folder);
                true
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
            Err(e) => return Err(FsError::io("lock", lease::LOCK_DIR, &e)),
        };
        Ok(LockTry {
            kernel_free,
            folder_free,
        })
    }

    /// Whether the platform's atomic exchange works in the folder `dir` (R-3.3.7, R-3.3.93):
    /// two temporary files are made there, exchanged and removed. `false` where the platform
    /// has none (Windows) or the file system refuses it (9P, some FUSE servers).
    ///
    /// # Errors
    /// The temporary files can't be made.
    pub fn exchange_works(dir: &Path) -> Result<bool, FsError> {
        fs::create_dir_all(dir).map_err(|e| FsError::io("write", &dir.display(), &e))?;
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let a = dir.join(format!("{TEMP_MARKER}x-{pid}-{n}-a"));
        let b = dir.join(format!("{TEMP_MARKER}x-{pid}-{n}-b"));
        let made = fs::write(&a, b"a").and_then(|()| fs::write(&b, b"b"));
        let result = made.map(|()| {
            platform::exchange(&a, &b).is_ok()
                && fs::read(&a).is_ok_and(|bytes| bytes == b"b")
                && fs::read(&b).is_ok_and(|bytes| bytes == b"a")
        });
        let _ = fs::remove_file(&a);
        let _ = fs::remove_file(&b);
        result.map_err(|e| FsError::io("write", &dir.display(), &e))
    }
}

/// Whether the first of `paths` that exists belongs to another user than this process's
/// (Unix); `false` where that can't be told.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
fn owned_by_another(paths: &[&Path]) -> bool {
    owner_is_not(paths, rustix::process::geteuid().as_raw())
}

/// Whether the first of `paths` that exists belongs to another user than `me` (Unix).
#[cfg(unix)]
fn owner_is_not(paths: &[&Path], me: u32) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    paths
        .iter()
        .find_map(|p| fs::metadata(p).ok())
        .is_some_and(|meta| meta.uid() != me)
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
fn owned_by_another(_paths: &[&Path]) -> bool {
    false
}

/// The trait's operations, before [`NativeFs::clash`] names their errors.
impl NativeFs {
    /// [`FsError::Symlink`] if any segment of `path` is a symbolic link (or, on Windows, a
    /// junction), so that no read or write by path leaves the vault through one; symbolic links
    /// are never followed, as the listing skips them (R-3.3.1). The vault's root folder itself
    /// may be a link. Segments that do not exist yet end the check: a write creates real
    /// folders.
    pub(crate) fn refuse_symlink(&self, path: &VaultPath) -> Result<(), FsError> {
        let mut abs = self.root.clone();
        for segment in path.segments() {
            abs.push(segment);
            match fs::symlink_metadata(&abs) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(FsError::Symlink(path.clone()));
                }
                Ok(meta) if meta.is_dir() => {}
                // A file, nothing there, or unreadable: the operation itself reports it.
                Ok(_) | Err(_) => return Ok(()),
            }
        }
        Ok(())
    }

    /// `e`, with a file/folder clash at `path` reported as one kind on every OS: `IsADirectory`
    /// when a folder stands at `path`, `NotADirectory` when a file stands where one of its
    /// folders should be. Windows reports these as `PermissionDenied` or `AlreadyExists`.
    fn clash(&self, path: &VaultPath, e: FsError) -> FsError {
        let FsError::Io {
            op,
            path: shown,
            kind,
            message,
        } = e
        else {
            return e;
        };
        let kind = if matches!(kind, ErrorKind::NotADirectory | ErrorKind::IsADirectory) {
            kind
        } else {
            self.clash_kind(path).unwrap_or(kind)
        };
        FsError::Io {
            op,
            path: shown,
            kind,
            message,
        }
    }

    fn clash_kind(&self, path: &VaultPath) -> Option<ErrorKind> {
        let abs = self.absolute(path);
        if fs::metadata(&abs).is_ok_and(|m| m.is_dir()) {
            return Some(ErrorKind::IsADirectory);
        }
        let mut dir = abs.parent();
        while let Some(d) = dir.filter(|d| *d != self.root) {
            if fs::metadata(d).is_ok_and(|m| m.is_file()) {
                return Some(ErrorKind::NotADirectory);
            }
            dir = d.parent();
        }
        None
    }

    fn write_atomic_inner(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        let dir = self.ensure_parent("write", path)?;
        let temp = Self::write_temp(&dir, path, data)?;
        let target = self.absolute(path);
        // Only a write that replaces a file can lose content another writer gave it; a new
        // file (a history blob, named by its content) is written whatever the lock says.
        if target.symlink_metadata().is_ok()
            && let Err(e) = self.may_write()
        {
            let _ = fs::remove_file(&temp); // nothing written
            return Err(e);
        }
        if let Err(e) = fs::rename(&temp, &target) {
            let _ = fs::remove_file(&temp); // best effort: the rename already failed
            return Err(FsError::io("write", path, &e));
        }
        Self::sync_dir(&dir);
        Ok(())
    }

    fn append_inner(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.ensure_parent("append", path)?;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.absolute(path))
            .and_then(|mut file| {
                file.write_all(data)?;
                file.sync_data()
            })
            .map_err(|e| FsError::io("append", path, &e))
    }

    /// A no-replace rename; `checked`: refused when the lock was lost ([`Self::may_write`]),
    /// which a rename back to where the file was ([`Fs::rename_back`]) is not.
    fn rename_inner(&self, from: &VaultPath, to: &VaultPath, checked: bool) -> Result<(), FsError> {
        let source = self.absolute(from);
        if source.symlink_metadata().is_err() {
            return Err(FsError::NotFound(from.clone()));
        }
        let dir = self.ensure_parent("rename", to)?;
        if checked {
            self.may_write()?;
        }
        if !self.rename_no_replace(to, &source, &self.absolute(to))? {
            return Err(FsError::AlreadyExists(to.clone()));
        }
        Self::sync_dir(&dir);
        Self::sync_dir(&self.parent_dir(from));
        self.prune_empty(from);
        Ok(())
    }

    fn remove_inner(&self, path: &VaultPath) -> Result<(), FsError> {
        self.may_write()?;
        match fs::remove_file(self.absolute(path)) {
            Ok(()) => {
                self.prune_empty(path);
                Ok(())
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Err(FsError::NotFound(path.clone())),
            Err(e) => Err(FsError::io("remove", path, &e)),
        }
    }

    fn swap_inner(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        let target = self.absolute(path);
        let current = Self::read_abs(path, &target)?;
        if current.as_deref().map(ContentHash::of).as_ref() != expected {
            return Ok(SwapOutcome::Mismatch {
                current,
                superseded: Vec::new(),
            });
        }
        match (expected, new) {
            (Some(expected), Some(data)) => self.swap_replace(path, &target, expected, data),
            (None, Some(data)) => {
                let dir = self.ensure_parent("write", path)?;
                let temp = Self::write_temp(&dir, path, data)?;
                let created = self
                    .may_write()
                    .and_then(|()| self.rename_no_replace(path, &temp, &target));
                let _ = fs::remove_file(&temp); // left behind only when the target existed
                Self::sync_dir(&dir);
                if created? {
                    Ok(SwapOutcome::Swapped { replaced: None })
                } else {
                    Ok(SwapOutcome::Mismatch {
                        current: Self::read_abs(path, &target)?,
                        superseded: Vec::new(),
                    })
                }
            }
            (Some(expected), None) => self.swap_remove(path, &target, expected),
            (None, None) => Ok(SwapOutcome::Swapped { replaced: None }),
        }
    }
}

impl NativeFs {
    /// Removes a file only if it has the expected hash: it is first moved aside in one step, then
    /// checked, and put back if it changed.
    fn swap_remove(
        &self,
        path: &VaultPath,
        target: &Path,
        expected: &ContentHash,
    ) -> Result<SwapOutcome, FsError> {
        let dir = self.parent_dir(path);
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let aside = dir.join(format!("{TEMP_MARKER}{}-{n}", std::process::id()));
        self.may_write()?;
        match fs::rename(target, &aside) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Ok(SwapOutcome::Mismatch {
                    current: Self::read_abs(path, target)?,
                    superseded: Vec::new(),
                });
            }
            Err(e) => return Err(FsError::io("remove", path, &e)),
        }
        let grabbed = Self::read_abs(path, &aside)?.unwrap_or_default();
        if ContentHash::of(&grabbed) == *expected {
            fs::remove_file(&aside).map_err(|e| FsError::io("remove", path, &e))?;
            Self::sync_dir(&dir);
            self.prune_empty(path);
            return Ok(SwapOutcome::Swapped {
                replaced: Some(grabbed),
            });
        }
        if self.rename_no_replace(path, &aside, target)? {
            Self::sync_dir(&dir);
            return Ok(SwapOutcome::Mismatch {
                current: Some(grabbed),
                superseded: Vec::new(),
            });
        }
        // Someone created the file again meanwhile: theirs is newer.
        let _ = fs::remove_file(&aside); // its content is returned as superseded
        Ok(SwapOutcome::Mismatch {
            current: Self::read_abs(path, target)?,
            superseded: vec![grabbed],
        })
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
mod platform {
    use std::io;
    use std::path::Path;

    use rustix::fs::{CWD, RenameFlags, renameat_with};

    pub fn exchange(a: &Path, b: &Path) -> io::Result<()> {
        renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(io::Error::from)
    }

    pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(io::Error::from)
    }

    /// The file system or kernel does not offer the flag.
    pub fn is_unsupported(e: &io::Error) -> bool {
        matches!(
            rustix::io::Errno::from_io_error(e),
            Some(
                rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS | rustix::io::Errno::OPNOTSUPP
            )
        )
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
mod platform {
    use std::io;
    use std::path::Path;

    pub fn exchange(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    pub fn rename_no_replace(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    pub fn is_unsupported(e: &io::Error) -> bool {
        e.kind() == io::ErrorKind::Unsupported
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn p(s: &str) -> VaultPath {
        VaultPath::new(s).unwrap()
    }

    // R-3.3.1: Windows reports a clash as `PermissionDenied` or `AlreadyExists`; it is named
    // `IsADirectory` or `NotADirectory` as on Unix, and other errors keep their kind.
    #[test]
    fn clashes_get_one_kind_whatever_the_os_reported() {
        let dir = tempfile::tempdir().unwrap();
        let fs = NativeFs::new(dir.path());
        fs.write_atomic(&p("a/b.md"), b"x").unwrap();
        let reported = |kind: ErrorKind| FsError::io("write", "x", &std::io::Error::from(kind));
        let kind_of = |e: FsError| match e {
            FsError::Io { kind, .. } => kind,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            kind_of(fs.clash(&p("a"), reported(ErrorKind::PermissionDenied))),
            ErrorKind::IsADirectory
        );
        assert_eq!(
            kind_of(fs.clash(&p("a/b.md/c.md"), reported(ErrorKind::AlreadyExists))),
            ErrorKind::NotADirectory
        );
        assert_eq!(
            kind_of(fs.clash(&p("a/c.md"), reported(ErrorKind::PermissionDenied))),
            ErrorKind::PermissionDenied
        );
        assert!(matches!(
            fs.clash(&p("a"), FsError::NotFound(p("a"))),
            FsError::NotFound(_)
        ));
    }

    fn temp_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| is_temp_name(n))
            .collect()
    }

    /// A fresh vault folder in each mode: plain and portable.
    fn both_modes() -> [NativeFs; 2] {
        [
            NativeFs::new(tempfile::tempdir().unwrap().keep()),
            NativeFs::portable(tempfile::tempdir().unwrap().keep()),
        ]
    }

    /// Writes `content` at `a.md` behind the vault's back, as another program would; returns the
    /// vault path and the file on disk.
    fn written_outside(fs_impl: &NativeFs, content: &[u8]) -> (VaultPath, PathBuf) {
        let path = p("a.md");
        let target = fs_impl.absolute(&path);
        fs::write(&target, content).unwrap();
        (path, target)
    }

    /// The mismatch a swap reports when it finds `current` and superseded nothing.
    fn mismatch(current: Option<&[u8]>) -> SwapOutcome {
        SwapOutcome::Mismatch {
            current: current.map(<[u8]>::to_vec),
            superseded: Vec::new(),
        }
    }

    /// The exchange displaced content another program wrote after the check: it is put back
    /// and the swap reports a mismatch (R-3.3.7).
    #[test]
    fn r_3_3_93_a_held_lock_is_refused_once_and_a_free_one_let_go() {
        let dir = tempfile::tempdir().unwrap();
        let fs_a = NativeFs::new(dir.path());
        let free = LockTry {
            kernel_free: true,
            folder_free: true,
        };
        assert_eq!(fs_a.try_lock_once().unwrap(), free);
        assert_eq!(fs_a.try_lock_once().unwrap(), free, "let go at once");
        let fs_b = NativeFs::new(dir.path());
        let mut inside = None;
        fs_a.with_lock(&mut || {
            inside = Some(fs_b.try_lock_once().unwrap());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            inside,
            Some(LockTry {
                kernel_free: false,
                folder_free: false
            })
        );
        assert!(fs_a.lock_file_writable().unwrap());
        let works = NativeFs::exchange_works(&dir.path().join("x")).unwrap();
        if cfg!(target_os = "linux") {
            assert!(works, "a local Linux folder exchanges");
        }
        if cfg!(windows) {
            assert!(!works, "Windows has no exchange");
        }
        assert_eq!(temp_files(&dir.path().join("x")), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[test]
    fn r_3_3_94_files_of_another_user_are_told_apart() {
        use std::os::unix::fs::MetadataExt as _;
        let dir = tempfile::tempdir().unwrap();
        let mine = fs::metadata(dir.path()).unwrap().uid();
        let missing = dir.path().join("missing");
        assert!(!owner_is_not(&[&missing, dir.path()], mine));
        assert!(owner_is_not(&[&missing, dir.path()], mine + 1));
        assert!(!owner_is_not(&[&missing], mine + 1), "nothing to tell by");
        assert!(NOT_OWNER_HINT.contains("--user \"$(id -u):$(id -g)\""));
        assert!(NOT_OWNER_HINT.contains("--userns=keep-id"));
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn r_3_3_94_a_lock_file_refused_by_another_users_folder_says_how_to_fix_it() {
        // A vault whose `.allmend/local` lies in a folder of another user (here root's), so
        // the lock file can't be made: the error names the cause and the fix (R-3.3.94).
        if rustix::process::geteuid().is_root() {
            return; // root may write there
        }
        // Root's folder on a writable volume: on macOS `/` is the read-only system volume, which
        // refuses with EROFS before ownership is asked (found on the first macOS gate run,
        // 2026-12-11); /private/var is root's, on the data volume.
        let roots = if cfg!(target_vendor = "apple") {
            "/private/var"
        } else {
            "/"
        };
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".allmend")).unwrap();
        std::os::unix::fs::symlink(roots, dir.path().join(LOCAL_DIR)).unwrap();
        let err = NativeFs::new(dir.path())
            .with_lock(&mut || Ok(()))
            .unwrap_err();
        let FsError::Io { kind, message, .. } = &err else {
            panic!("{err:?}")
        };
        assert_eq!(*kind, ErrorKind::PermissionDenied);
        assert!(message.ends_with(NOT_OWNER_HINT), "{message}");
        assert!(!NativeFs::new(dir.path()).lock_file_writable().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn r_3_3_1_the_sync_lock_is_never_made_through_a_symbolic_link() {
        // R-3.3.1, R-3.4.21 (decision 2026-11-27-paths-through-a-symlink-are-refused): a
        // `.allmend/local/sync` or `.allmend/local` that is a symbolic link is refused, and
        // nothing is made where it points. Regression: the lock followed the link.
        let lock = format!("{SYNC_LOCK_DIR}/{SYNC_LOCK_FILE}");
        for linked in [SYNC_LOCK_DIR, LOCAL_DIR] {
            let dir = tempfile::tempdir().unwrap();
            let target = tempfile::tempdir().unwrap();
            let link = dir.path().join(linked);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(target.path(), &link).unwrap();
            let fs_impl = NativeFs::new(dir.path());
            for wait in [true, false] {
                let err = fs_impl.sync_lock(wait).err().unwrap();
                assert_eq!(err, FsError::Symlink(VaultPath::new(&lock).unwrap()));
            }
            assert_eq!(
                fs::read_dir(target.path()).unwrap().count(),
                0,
                "made through {linked}"
            );
        }
        // A real folder still works, made where it is missing.
        let dir = tempfile::tempdir().unwrap();
        assert!(NativeFs::new(dir.path()).sync_lock(true).unwrap().is_some());
        assert!(dir.path().join(&lock).is_file());
    }

    #[test]
    fn r_3_3_7_exchange_puts_outside_content_back() {
        // R-3.3.7
        for fs_impl in both_modes() {
            let (path, target) = written_outside(&fs_impl, b"theirs");
            let dir = fs_impl.parent_dir(&path);
            let temp = NativeFs::write_temp(&dir, &path, b"ours").unwrap();
            // The caller checked "base", but "theirs" arrived before the exchange.
            let expected = ContentHash::of(b"base");
            let out = fs_impl
                .swap_replace_from(&path, &target, &temp, &expected, b"ours")
                .unwrap();
            let _ = fs::remove_file(&temp);
            assert_eq!(out, mismatch(Some(b"theirs")));
            assert_eq!(fs::read(&target).unwrap(), b"theirs");
            assert_eq!(temp_files(&dir), Vec::<String>::new());
            fs::remove_dir_all(fs_impl.root()).unwrap();
        }
    }

    /// A delete whose file changed after the check moves it back (R-3.3.7).
    #[test]
    fn r_3_3_7_remove_puts_changed_file_back() {
        // R-3.3.7
        for fs_impl in both_modes() {
            let (path, target) = written_outside(&fs_impl, b"theirs");
            let out = fs_impl
                .swap_remove(&path, &target, &ContentHash::of(b"base"))
                .unwrap();
            assert_eq!(out, mismatch(Some(b"theirs")));
            assert_eq!(fs::read(&target).unwrap(), b"theirs");
            // The file vanished before the move: a mismatch with nothing there.
            fs::remove_file(&target).unwrap();
            let out = fs_impl
                .swap_remove(&path, &target, &ContentHash::of(b"theirs"))
                .unwrap();
            assert_eq!(out, mismatch(None));
            assert_eq!(temp_files(fs_impl.root()), Vec::<String>::new());
            fs::remove_dir_all(fs_impl.root()).unwrap();
        }
    }

    /// The target vanished between the check and the exchange (R-3.3.7).
    #[test]
    fn r_3_3_7_exchange_with_vanished_target() {
        // R-3.3.7
        let fs_impl = NativeFs::new(tempfile::tempdir().unwrap().keep());
        let path = p("a.md");
        let target = fs_impl.absolute(&path);
        let dir = fs_impl.parent_dir(&path);
        let temp = NativeFs::write_temp(&dir, &path, b"ours").unwrap();
        let out = fs_impl
            .swap_replace_from(&path, &target, &temp, &ContentHash::of(b"base"), b"ours")
            .unwrap();
        let _ = fs::remove_file(&temp);
        assert_eq!(out, mismatch(None));
        fs::remove_dir_all(fs_impl.root()).unwrap();
    }

    /// The exchange works on the file systems the tests use (overlay /tmp, the workspace).
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn r_3_3_7_platform_exchange_swaps() {
        // R-3.3.7
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        platform::exchange(&a, &b).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"b");
        assert_eq!(fs::read(&b).unwrap(), b"a");
        platform::rename_no_replace(&a, &dir.path().join("c")).unwrap();
        let exists = platform::rename_no_replace(&b, &dir.path().join("c")).unwrap_err();
        assert_eq!(exists.kind(), ErrorKind::AlreadyExists);
        assert!(!platform::is_unsupported(&exists));
        assert!(platform::is_unsupported(
            &std::io::Error::from_raw_os_error(rustix::io::Errno::INVAL.raw_os_error())
        ));
    }

    #[test]
    fn r_3_3_2_create_when_target_appeared() {
        // R-3.3.2
        for fs_impl in both_modes() {
            let (path, target) = written_outside(&fs_impl, b"there");
            let temp = NativeFs::write_temp(fs_impl.root(), &path, b"x").unwrap();
            assert!(!fs_impl.rename_no_replace(&path, &temp, &target).unwrap());
            fs::remove_file(&temp).unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"there");
            fs::remove_dir_all(fs_impl.root()).unwrap();
        }
    }
}
