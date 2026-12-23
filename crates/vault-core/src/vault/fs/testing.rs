// SPDX-License-Identifier: AGPL-3.0-or-later
//! A storage for tests, over a [`MemoryFs`], for what memory alone cannot show: a read that
//! meddles or fails, a late `exists`, contended swaps, stamps, and counts of reads and swaps.

#![allow(clippy::unwrap_used)] // tests: a poisoned lock is the failure report

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::{Fs, FsError, Listing, MemoryFs, Stamp, SwapOutcome, SyncLockGuard};
use crate::paths::VaultPath;
use crate::vault::ContentHash;

/// The test storage. With `late`, `exists` always says no, as if another program created a
/// file right after the check; with `stamped`, every file has a stamp that changes on each
/// write, as on a disk; [`TestFs::stamp_as`] fixes one file's stamp whatever its content.
/// When `trigger` is next read (after `trigger_skip` more reads of it) it first writes
/// `meddle`'s content; every read of `churn` first changes it; a read of `fail` fails
/// once, and so does a remove of `fail_remove` and a rename from `fail_rename`. It counts reads and records the order of note swaps.
#[derive(Default)]
pub(crate) struct TestFs {
    pub inner: Arc<MemoryFs>,
    pub late: bool,
    /// Every swap of a note reports that another program wrote it first (`theirs-N`, after it
    /// displaced `lost-N`), to drive retries and superseded versions deterministically.
    pub contended: bool,
    pub stamped: bool,
    pub trigger: Mutex<Option<(VaultPath, VaultPath, String)>>,
    /// How many reads of `trigger` pass before it meddles.
    pub trigger_skip: AtomicUsize,
    pub fail: Mutex<Option<VaultPath>>,
    /// While set, every read of this file fails, as a file that stays unreadable does.
    pub fail_always: Mutex<Option<VaultPath>>,
    /// While set, every read of this file first adds a comment line to it, as another program
    /// that keeps writing it does.
    pub churn: Mutex<Option<VaultPath>>,
    pub fail_remove: Mutex<Option<VaultPath>>,
    /// A rename from this path fails once, as a busy file does.
    pub fail_rename: Mutex<Option<VaultPath>>,
    /// While set, every rename from a temporary name fails, as when the disk goes away.
    pub fail_temp_renames: std::sync::atomic::AtomicBool,
    /// When set, the next listing fails (once), as a folder that cannot be read does.
    pub fail_list: std::sync::atomic::AtomicBool,
    /// While set, every write, append, rename, remove and swap fails, as on storage mounted
    /// read-only.
    pub read_only: std::sync::atomic::AtomicBool,
    /// While set, the sync lock is never waited for, as in the browser, whose one thread cannot
    /// wait for a holder that runs on it: taken, it answers `None` at once.
    pub no_wait_sync_lock: std::sync::atomic::AtomicBool,
    /// After a swap of this file, tells the sender and then waits this long before returning,
    /// still under the write lock its caller holds: a write caught between its swap and its
    /// history record, as on a loaded machine.
    pub pause_after_swap:
        Mutex<Option<(VaultPath, std::sync::mpsc::Sender<()>, std::time::Duration)>>,
    pub swaps: Mutex<Vec<String>>,
    pub reads: AtomicUsize,
    pub read_paths: Mutex<Vec<VaultPath>>,
    pub stamps: Mutex<HashMap<VaultPath, Stamp>>,
    pub writes: Mutex<HashMap<VaultPath, i128>>,
}

impl TestFs {
    /// Gives `path` this stamp from now on, whatever its content, while it exists.
    pub fn stamp_as(&self, path: &VaultPath, stamp: Stamp) {
        self.stamps.lock().unwrap().insert(path.clone(), stamp);
    }

    /// When `trigger` is next read, writes `content` to `path` first.
    pub fn on_read(&self, trigger: &str, path: &str, content: &str) {
        let vp = |p: &str| VaultPath::new(p).unwrap();
        *self.trigger.lock().unwrap() = Some((vp(trigger), vp(path), content.to_owned()));
    }

    /// [`TestFs::on_read`] after `skip` reads of `trigger` have passed untouched.
    pub fn on_later_read(&self, trigger: &str, skip: usize, path: &str, content: &str) {
        self.trigger_skip.store(skip, Ordering::SeqCst);
        self.on_read(trigger, path, content);
    }

    /// How many reads there were of files under `folder`.
    pub fn reads_under(&self, folder: &str) -> usize {
        let prefix = format!("{folder}/");
        self.read_paths
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.as_str().starts_with(&prefix))
            .count()
    }

    /// How many reads there were.
    pub fn read_count(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    fn wrote(&self, path: &VaultPath) {
        *self.writes.lock().unwrap().entry(path.clone()).or_default() += 1;
    }

    /// Fails when the storage is read-only ([`TestFs::read_only`]).
    fn writable(&self, op: &'static str, path: &VaultPath) -> Result<(), FsError> {
        if self.read_only.load(Ordering::SeqCst) {
            let e = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read-only");
            return Err(FsError::io(op, path, &e));
        }
        Ok(())
    }
}

impl Fs for TestFs {
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.read_paths.lock().unwrap().push(path.clone());
        if self.fail.lock().unwrap().take_if(|p| p == path).is_some()
            || self.fail_always.lock().unwrap().as_ref() == Some(path)
        {
            return Err(FsError::io("read", path, &std::io::Error::other("busy")));
        }
        let meddle = self.trigger.lock().unwrap().take_if(|(t, _, _)| {
            t == path
                && self
                    .trigger_skip
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                    .is_err()
        });
        if let Some((_, p, content)) = meddle {
            self.inner.write_atomic(&p, content.as_bytes())?;
        }
        if self.churn.lock().unwrap().as_ref() == Some(path) {
            let mut bytes = self.inner.read(path)?.unwrap_or_default();
            let n = self.reads.load(Ordering::SeqCst);
            bytes.extend_from_slice(format!("# another program, read {n}\n").as_bytes());
            self.inner.write_atomic(path, &bytes)?;
        }
        self.inner.read(path)
    }
    fn exists(&self, path: &VaultPath) -> Result<bool, FsError> {
        if self.late {
            return Ok(false);
        }
        self.inner.exists(path)
    }
    fn len(&self, path: &VaultPath) -> Result<Option<u64>, FsError> {
        self.inner.len(path)
    }
    fn stamp(&self, path: &VaultPath) -> Result<Option<Stamp>, FsError> {
        if !self.inner.exists(path)? {
            return Ok(None);
        }
        if let Some(stamp) = self.stamps.lock().unwrap().get(path) {
            return Ok(Some(*stamp));
        }
        let version = self.writes.lock().unwrap().get(path).copied().unwrap_or(0);
        Ok(self.stamped.then_some(Stamp {
            len: 0,
            modified_nanos: version,
            changed_nanos: version,
            // A disk's file identity, so the sync scan trusts the stamp as on Unix.
            file_id: (1, 1),
        }))
    }
    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.writable("write", path)?;
        self.wrote(path);
        self.inner.write_atomic(path, data)
    }
    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        self.writable("append", path)?;
        self.wrote(path);
        self.inner.append(path, data)
    }
    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.writable("rename", from)?;
        if self
            .fail_rename
            .lock()
            .unwrap()
            .take_if(|p| p == from)
            .is_some()
        {
            return Err(FsError::io("rename", from, &std::io::Error::other("busy")));
        }
        if self.fail_temp_renames.load(Ordering::SeqCst) && super::is_temp_name(from.file_name()) {
            return Err(FsError::io("rename", from, &std::io::Error::other("gone")));
        }
        self.wrote(from);
        self.wrote(to);
        self.inner.rename(from, to)
    }
    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        self.writable("remove", path)?;
        if self
            .fail_remove
            .lock()
            .unwrap()
            .take_if(|p| p == path)
            .is_some()
        {
            return Err(FsError::io("remove", path, &std::io::Error::other("busy")));
        }
        self.wrote(path);
        self.inner.remove(path)
    }
    fn list(&self) -> Result<Listing, FsError> {
        if self.fail_list.swap(false, Ordering::SeqCst) {
            return Err(FsError::io("list", "", &std::io::Error::other("busy")));
        }
        self.inner.list()
    }
    fn create_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.writable("create folder", path)?;
        self.inner.create_folder(path)
    }
    fn remove_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.writable("remove folder", path)?;
        self.inner.remove_folder(path)
    }
    fn empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        self.inner.empty_folders()
    }
    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        self.writable("swap", path)?;
        if path.is_markdown() {
            self.swaps.lock().unwrap().push(path.as_str().to_owned());
        }
        self.wrote(path);
        if self.contended
            && !super::is_local(path.as_str())
            && path.as_str() != crate::vault::CONFIG_PATH
        {
            let n = self.inner.read(path)?.map_or(0, |b| b.len());
            let theirs = format!("theirs-{n}");
            self.inner.write_atomic(path, theirs.as_bytes())?;
            return Ok(SwapOutcome::Mismatch {
                current: Some(theirs.into_bytes()),
                superseded: vec![format!("lost-{n}").into_bytes()],
            });
        }
        let out = self.inner.swap(path, expected, new);
        if let Some((_, swapped, pause)) = self
            .pause_after_swap
            .lock()
            .unwrap()
            .take_if(|(p, _, _)| p == path)
        {
            swapped.send(()).unwrap();
            std::thread::sleep(pause);
        }
        out
    }
    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        self.inner.with_lock(f)
    }
    fn sync_lock(&self, wait: bool) -> Result<Option<SyncLockGuard<'_>>, FsError> {
        let wait = wait && !self.no_wait_sync_lock.load(Ordering::SeqCst);
        self.inner.sync_lock(wait)
    }
}

/// A storage that folds letter case as macOS and Windows do (R-3.1.3): a path names the file
/// whose spelling differs only in case, a new file keeps the spelling it was created with, and
/// a rename to any spelling of an existing file fails, as the no-replace rename does there. A
/// folder keeps the spelling it was created with while it holds a file (temporary files
/// included) or a folder, or while it is made empty: a file or folder written, made or renamed
/// into any spelling of it lands in it as it is spelt. Once it holds nothing it is gone, as
/// [`super::NativeFs`] removes a folder it empties.
#[derive(Default)]
pub(crate) struct FoldingFs {
    pub inner: MemoryFs,
    /// While set, every rename from a temporary name fails, as when the disk goes away.
    pub fail_temp_renames: std::sync::atomic::AtomicBool,
    /// Every file stored, as spelt.
    stored: Mutex<std::collections::BTreeSet<VaultPath>>,
}

impl FoldingFs {
    /// The spelling `path` has on this storage: an existing file's, else `path` in its folders
    /// as they are spelt (`path` itself too when it is a `folder`).
    fn spelled_as(&self, path: &VaultPath, folder: bool) -> VaultPath {
        let stored = self.stored.lock().unwrap();
        let key = path.case_key();
        if let Some(file) = stored.iter().find(|f| f.case_key() == key) {
            return file.clone();
        }
        // Every folder there is, as spelt: a file's folders, and the folders made empty.
        let made = self.inner.made_folders();
        let folders: Vec<Vec<&str>> = stored
            .iter()
            .map(|f| {
                let mut s: Vec<&str> = f.segments().collect();
                s.pop();
                s
            })
            .chain(made.iter().map(|f| f.segments().collect()))
            .collect();
        let segments: Vec<&str> = path.segments().collect();
        let mut out: Vec<String> = Vec::new();
        for (i, segment) in segments.iter().enumerate() {
            let spelt = (folder || i + 1 < segments.len())
                .then(|| {
                    folders.iter().find_map(|theirs| {
                        let same = theirs.len() > i
                            && theirs[..i].iter().zip(&out).all(|(a, b)| a == b)
                            && theirs[i].to_lowercase() == segment.to_lowercase();
                        same.then(|| theirs[i].to_owned())
                    })
                })
                .flatten();
            out.push(spelt.unwrap_or_else(|| (*segment).to_owned()));
        }
        VaultPath::new(&out.join("/")).unwrap()
    }

    /// The spelling the file `path` has on this storage ([`Self::spelled_as`]).
    fn spelled(&self, path: &VaultPath) -> VaultPath {
        self.spelled_as(path, false)
    }

    /// Notes whether `path` is stored after an operation on it.
    fn track(&self, path: &VaultPath) -> Result<(), FsError> {
        let there = self.inner.read(path)?.is_some();
        let mut stored = self.stored.lock().unwrap();
        if there {
            stored.insert(path.clone());
        } else {
            stored.remove(path);
        }
        Ok(())
    }
}

impl Fs for FoldingFs {
    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        let path = self.spelled(path);
        let out = self.inner.swap(&path, expected, new);
        self.track(&path)?;
        out
    }
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        self.inner.read(&self.spelled(path))
    }
    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        let path = self.spelled(path);
        self.inner.write_atomic(&path, data)?;
        self.track(&path)
    }
    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        let path = self.spelled(path);
        self.inner.append(&path, data)?;
        self.track(&path)
    }
    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        if self.fail_temp_renames.load(Ordering::SeqCst) && super::is_temp_name(from.file_name()) {
            return Err(FsError::io("rename", from, &std::io::Error::other("gone")));
        }
        let (from, target) = (self.spelled(from), self.spelled(to));
        if self.inner.exists(&target)? {
            return Err(FsError::AlreadyExists(to.clone()));
        }
        self.inner.rename(&from, &target)?;
        self.track(&from)?;
        self.track(&target)
    }
    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        let path = self.spelled(path);
        self.inner.remove(&path)?;
        self.track(&path)
    }
    fn list(&self) -> Result<Listing, FsError> {
        self.inner.list()
    }
    fn create_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.inner.create_folder(&self.spelled_as(path, true))
    }
    fn remove_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        self.inner.remove_folder(&self.spelled_as(path, true))
    }
    fn empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        self.inner.empty_folders()
    }
    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        self.inner.with_lock(f)
    }
}
