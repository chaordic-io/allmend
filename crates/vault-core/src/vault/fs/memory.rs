// SPDX-License-Identifier: AGPL-3.0-or-later
//! An in-memory [`Fs`]: for tests, and the base of the web adapter (browser folder or OPFS).

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use crate::paths::VaultPath;
use crate::vault::hash::ContentHash;

use super::{Fs, FsError, Listing, SwapOutcome, SyncLockGuard, is_local, is_unlisted};

/// A vault kept in memory. Folders exist implicitly while they hold a file; a folder made by
/// [`Fs::create_folder`] is kept, empty, until it is removed or emptied by the vault (R-3.3.1).
#[derive(Debug, Default)]
pub struct MemoryFs {
    files: Mutex<BTreeMap<VaultPath, Vec<u8>>>,
    /// The folders made by `create_folder`, with their parents. Always locked after `files`.
    folders: Mutex<BTreeSet<VaultPath>>,
    lock: Mutex<()>,
    /// Whether a sync client holds the sync lock ([`Fs::sync_lock`]), and the wait for it.
    syncing: Mutex<bool>,
    sync_free: Condvar,
}

impl MemoryFs {
    /// An empty vault.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn files(&self) -> MutexGuard<'_, BTreeMap<VaultPath, Vec<u8>>> {
        // A panic while holding the map cannot leave it half-updated: every update is one call.
        self.files.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn folders(&self) -> MutexGuard<'_, BTreeSet<VaultPath>> {
        self.folders.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every folder made by `create_folder`, with its parents, as spelt (for the test storages).
    #[cfg(test)]
    pub(crate) fn made_folders(&self) -> Vec<VaultPath> {
        self.folders().iter().cloned().collect()
    }

    /// Fails if `path` is a folder (made empty, or a prefix of a file) or sits under a file.
    fn check_slot(
        &self,
        files: &BTreeMap<VaultPath, Vec<u8>>,
        op: &'static str,
        path: &VaultPath,
    ) -> Result<(), FsError> {
        if self.folders().contains(path) {
            return Err(kind_error(op, path, ErrorKind::IsADirectory));
        }
        check_file_slot(files, op, path)
    }

    /// Forgets the made folders that held `path` and hold nothing now, innermost first, outside
    /// `.allmend/`, as [`super::NativeFs`] removes them: a folder the vault empties is removed.
    fn prune(&self, files: &BTreeMap<VaultPath, Vec<u8>>, path: &VaultPath) {
        if path.as_str().starts_with(concat!(vault_dir!(), "/")) {
            return;
        }
        let mut folders = self.folders();
        let mut folder = path.parent();
        while let Some(f) = folder {
            if holds_any(files, &folders, &f) {
                return;
            }
            folders.remove(&f);
            folder = f.parent();
        }
    }
}

/// Whether anything (a file, or a made folder) is under `folder`.
fn holds_any(
    files: &BTreeMap<VaultPath, Vec<u8>>,
    folders: &BTreeSet<VaultPath>,
    folder: &VaultPath,
) -> bool {
    let prefix = format!("{}/", folder.as_str());
    files.keys().any(|k| k.as_str().starts_with(&prefix))
        || folders.iter().any(|k| k.as_str().starts_with(&prefix))
}

fn kind_error(op: &'static str, path: &VaultPath, kind: ErrorKind) -> FsError {
    FsError::Io {
        op,
        path: path.to_string(),
        kind,
        message: kind.to_string(),
    }
}

/// Fails if `path` is a folder (a prefix of a file) or sits under a file.
fn check_file_slot(
    files: &BTreeMap<VaultPath, Vec<u8>>,
    op: &'static str,
    path: &VaultPath,
) -> Result<(), FsError> {
    let folder = format!("{}/", path.as_str());
    if files.keys().any(|k| k.as_str().starts_with(&folder)) {
        return Err(kind_error(op, path, ErrorKind::IsADirectory));
    }
    let mut parent = path.parent();
    while let Some(p) = parent {
        if files.contains_key(&p) {
            return Err(kind_error(op, path, ErrorKind::NotADirectory));
        }
        parent = p.parent();
    }
    Ok(())
}

impl Fs for MemoryFs {
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError> {
        let files = self.files();
        if let Some(bytes) = files.get(path) {
            return Ok(Some(bytes.clone()));
        }
        self.check_slot(&files, "read", path)?;
        Ok(None)
    }

    fn exists(&self, path: &VaultPath) -> Result<bool, FsError> {
        Ok(self.files().contains_key(path))
    }

    fn len(&self, path: &VaultPath) -> Result<Option<u64>, FsError> {
        let files = self.files();
        if let Some(bytes) = files.get(path) {
            return Ok(Some(bytes.len() as u64));
        }
        self.check_slot(&files, "stat", path)?;
        Ok(None)
    }

    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        let mut files = self.files();
        self.check_slot(&files, "write", path)?;
        files.insert(path.clone(), data.to_vec());
        Ok(())
    }

    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError> {
        let mut files = self.files();
        self.check_slot(&files, "append", path)?;
        files
            .entry(path.clone())
            .or_default()
            .extend_from_slice(data);
        Ok(())
    }

    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        let mut files = self.files();
        if !files.contains_key(from) {
            return Err(FsError::NotFound(from.clone()));
        }
        if files.contains_key(to) {
            return Err(FsError::AlreadyExists(to.clone()));
        }
        self.check_slot(&files, "rename", to)?;
        if let Some(bytes) = files.remove(from) {
            files.insert(to.clone(), bytes);
        }
        self.prune(&files, from);
        Ok(())
    }

    fn remove(&self, path: &VaultPath) -> Result<(), FsError> {
        let mut files = self.files();
        match files.remove(path) {
            Some(_) => {
                self.prune(&files, path);
                Ok(())
            }
            None => Err(FsError::NotFound(path.clone())),
        }
    }

    fn create_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        let files = self.files();
        if files.contains_key(path) {
            return Err(FsError::AlreadyExists(path.clone()));
        }
        check_file_slot(&files, "create folder", path).or_else(|e| match e {
            // A folder of a file already stands there: nothing to make.
            FsError::Io {
                kind: ErrorKind::IsADirectory,
                ..
            } => Ok(()),
            e => Err(e),
        })?;
        let mut folders = self.folders();
        let mut folder = Some(path.clone());
        while let Some(f) = folder {
            folder = f.parent();
            folders.insert(f);
        }
        Ok(())
    }

    fn remove_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        let files = self.files();
        let mut folders = self.folders();
        if holds_any(&files, &folders, path) {
            return Err(kind_error(
                "remove folder",
                path,
                ErrorKind::DirectoryNotEmpty,
            ));
        }
        if folders.remove(path) {
            Ok(())
        } else {
            Err(FsError::NotFound(path.clone()))
        }
    }

    fn empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        let files = self.files();
        let folders = self.folders();
        Ok(folders
            .iter()
            .filter(|f| !is_unlisted(f.as_str()))
            .filter(|f| {
                // `.allmend/local/` counts as holding the vault's own files, made empty or not.
                let prefix = format!("{}/", f.as_str());
                !files.keys().any(|k| k.as_str().starts_with(&prefix))
                    && !folders
                        .iter()
                        .any(|k| k.as_str().starts_with(&prefix) && is_local(k.as_str()))
            })
            .cloned()
            .collect())
    }

    fn list(&self) -> Result<Listing, FsError> {
        Ok(Listing {
            files: self
                .files()
                .keys()
                .filter(|p| !is_unlisted(p.as_str()))
                .cloned()
                .collect(),
            skipped: Vec::new(),
        })
    }

    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError> {
        let mut files = self.files();
        let current = files.get(path).cloned();
        if current.as_deref().map(ContentHash::of).as_ref() != expected {
            return Ok(SwapOutcome::Mismatch {
                current,
                superseded: Vec::new(),
            });
        }
        match new {
            Some(bytes) => {
                self.check_slot(&files, "write", path)?;
                files.insert(path.clone(), bytes.to_vec());
            }
            None => {
                if files.remove(path).is_some() {
                    self.prune(&files, path);
                }
            }
        }
        Ok(SwapOutcome::Swapped { replaced: current })
    }

    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        f()
    }

    /// In process (R-3.4.21): the clients that share this storage take turns; nothing outside
    /// the process can reach it.
    fn sync_lock(&self, wait: bool) -> Result<Option<SyncLockGuard<'_>>, FsError> {
        let mut held = self.syncing.lock().unwrap_or_else(PoisonError::into_inner);
        while *held {
            if !wait || cfg!(target_arch = "wasm32") {
                // The browser's one thread cannot wait for a holder that runs on it.
                return Ok(None);
            }
            held = self
                .sync_free
                .wait(held)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *held = true;
        Ok(Some(Box::new(MemorySyncLock(self))))
    }
}

/// [`MemoryFs`]'s sync lock while held; dropping it frees the lock for the next waiter.
struct MemorySyncLock<'a>(&'a MemoryFs);

impl Drop for MemorySyncLock<'_> {
    fn drop(&mut self) {
        *self
            .0
            .syncing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = false;
        self.0.sync_free.notify_one();
    }
}
