// SPDX-License-Identifier: AGPL-3.0-or-later
//! Storage behind a vault: the [`Fs`] trait and its implementations (R-3.3.1 to R-3.3.3).
//!
//! Every path is a [`VaultPath`], relative to the vault root. [`NativeFs`] keeps the vault as a
//! real folder on disk (docs/decisions/2026-11-25-clients-keep-vaults-as-real-folders-on-local-disk.md);
//! [`MemoryFs`] keeps it in memory, for tests and as the base of the web adapter. Both pass the
//! same contract suite (`tests/vaultio/fs_contract.rs`).

#[cfg(not(target_arch = "wasm32"))]
mod lease;
mod memory;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(test)]
pub(crate) mod testing;

pub use memory::MemoryFs;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::real_folder;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{LockTry, NOT_OWNER_HINT, NativeFs};

use crate::paths::{PathError, VaultPath};

use super::hash::ContentHash;

/// The folder under `.allmend/` that is never synced, listed or watched (R-3.3.1).
pub const LOCAL_DIR: &str = concat!(vault_dir!(), "/local");

/// The marker in the names of the temporary files atomic writes use (R-3.3.2).
pub const TEMP_MARKER: &str = concat!(vault_dir!(), "-tmp-");

/// Why a storage operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FsError {
    /// The operating system (or the browser storage) reported an error.
    #[error("{op} `{path}`: {message}")]
    Io {
        /// The operation (`read`, `write`, …).
        op: &'static str,
        /// The path it was applied to.
        path: String,
        /// The kind of error, for callers that branch on it.
        kind: std::io::ErrorKind,
        /// The error text.
        message: String,
    },
    /// A rename's or create's target already exists.
    #[error("`{0}` already exists")]
    AlreadyExists(VaultPath),
    /// The file to rename or remove does not exist.
    #[error("`{0}` does not exist")]
    NotFound(VaultPath),
    /// The path goes through a symbolic link, which is never followed (R-3.3.1): reads and
    /// writes by path refuse it, as the listing skips it.
    #[error("`{0}` goes through a symbolic link, which the vault does not follow")]
    Symlink(VaultPath),
    /// The vault's write lock is no longer this writer's, or may not be: it went longer than
    /// half its lease without renewing it, so another writer may have broken it as stale
    /// (R-3.3.7). Nothing was written; the vault reports it as a conflict to retry.
    #[error(
        "the vault's write lock was not renewed in time and another writer may have taken it; \
         nothing was written, try again"
    )]
    LockLost,
    /// The storage keeps files only, so it cannot hold an empty folder (the server's store,
    /// R-3.3.1): a folder there exists while it holds a file.
    #[error("`{0}` cannot be created empty here: this storage keeps files, not empty folders")]
    NoEmptyFolders(VaultPath),
}

impl FsError {
    /// Wraps an `std::io::Error` from `op` on `path`.
    #[must_use]
    pub fn io<P: std::fmt::Display + ?Sized>(
        op: &'static str,
        path: &P,
        err: &std::io::Error,
    ) -> Self {
        Self::Io {
            op,
            path: path.to_string(),
            kind: err.kind(),
            message: err.to_string(),
        }
    }
}

/// A file the listing found but left out, and why (R-3.3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedPath {
    /// The path as found, relative to the root, `/`-separated (lossy if it was not UTF-8).
    pub path: String,
    /// Why it was left out.
    pub reason: SkipReason,
}

/// Why a listing left a file out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// The name breaks the portable-path rules (R-3.1.1).
    NotPortable(PathError),
    /// The name is not valid UTF-8.
    NotUtf8,
    /// The name is not in Unicode NFC on disk (macOS can store NFD names), so its vault path
    /// (R-3.1.2) would not name the file on every platform.
    NotNfc,
    /// A symbolic link; links are never followed (R-3.3.1).
    Symlink,
}

/// Every file in the vault, in path order, and the ones left out (R-3.3.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    /// The files, in path order.
    pub files: Vec<VaultPath>,
    /// The files left out, in the order found.
    pub skipped: Vec<SkippedPath>,
}

/// What [`Fs::swap`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwapOutcome {
    /// The file had the expected content and now has the new content (or is gone).
    Swapped {
        /// The content that was replaced (`None` if the file did not exist).
        replaced: Option<Vec<u8>>,
    },
    /// The file did not have the expected content; nothing was written.
    Mismatch {
        /// The file's content now (`None` if it does not exist).
        current: Option<Vec<u8>>,
        /// Content another program wrote while the swap ran, which the swap displaced before it
        /// noticed and could not put back (R-3.3.7). The caller keeps it in history.
        superseded: Vec<Vec<u8>>,
    },
}

/// A file's size and modification time ([`Fs::stamp`]), and where the platform has them, its
/// status-change time and identity, which no program can set back: a sync tool or a restore
/// that keeps the source's modification time still changes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// The size in bytes.
    pub len: u64,
    /// The modification time, in nanoseconds since the Unix epoch.
    pub modified_nanos: i128,
    /// The status-change time (`ctime`), in nanoseconds since the Unix epoch; 0 where there is
    /// none.
    pub changed_nanos: i128,
    /// The device and file number (`dev`, `ino`); 0 where there are none. A file replaced by a
    /// rename (an atomic write) gets a new one.
    pub file_id: (u64, u64),
}

impl Stamp {
    /// Whether the stamp has a status-change time or a file identity, which a rewrite that sets
    /// the modification time back still changes. Without them (off Unix) a same-size rewrite
    /// under an old modification time keeps the stamp, so only `Session::refresh` trusts such a
    /// stamp, never the sync scan.
    #[must_use]
    pub fn shows_rewrites(&self) -> bool {
        self.changed_nanos != 0 || self.file_id != (0, 0)
    }
}

/// The storage a vault lives on. Implementations are safe to share between threads.
///
/// Contract (R-3.3.1 to R-3.3.3, checked for every implementation by the same suite):
/// - `read` of a missing file is `Ok(None)`; writes create missing folders;
/// - `write_atomic` and `swap` never leave a partial file: readers see the old or the new content;
/// - `swap` compares and replaces in one step with respect to other callers of the same storage,
///   and, as far as the platform allows, with respect to other programs (R-3.3.7);
/// - `with_lock` serialises every process and thread that uses the same vault; a write that
///   replaces content inside it fails with [`FsError::LockLost`] rather than run once the lock
///   may have passed to another writer;
/// - `list` walks the whole vault except `.allmend/local/` and temporary files, and reports names
///   it cannot use;
/// - a folder made by `create_folder` stays, empty, until `remove_folder` removes it or a
///   `remove`, `rename` or `swap` takes the last file out of it: a folder the vault empties is
///   removed with every parent that it leaves empty (R-3.3.1).
pub trait Fs: Send + Sync {
    /// The file's content, or `None` if it does not exist.
    ///
    /// # Errors
    /// Storage errors, and a path that is a folder.
    fn read(&self, path: &VaultPath) -> Result<Option<Vec<u8>>, FsError>;

    /// The file's content from byte `offset` to the end (empty if the file is shorter), or `None`
    /// if it does not exist. History uses it to read only what was appended. The default reads
    /// the whole file and drops the first `offset` bytes; a store that can seek overrides it.
    ///
    /// # Errors
    /// Storage errors.
    fn read_from(&self, path: &VaultPath, offset: u64) -> Result<Option<Vec<u8>>, FsError> {
        Ok(self.read(path)?.map(|bytes| {
            let start = usize::try_from(offset)
                .unwrap_or(usize::MAX)
                .min(bytes.len());
            bytes[start..].to_vec()
        }))
    }

    /// Replaces the file's content (or creates the file) atomically: through a temporary file in
    /// the same folder and a rename, flushed to disk (R-3.3.2). No comparison; [`Fs::swap`] is the
    /// compare-and-swap.
    ///
    /// # Errors
    /// Storage errors; the temporary file is removed on failure.
    fn write_atomic(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError>;

    /// Appends `data` to the file (creating it) in one write, so concurrent appenders that each
    /// hold [`Fs::with_lock`] never interleave (R-3.3.9).
    ///
    /// # Errors
    /// Storage errors.
    fn append(&self, path: &VaultPath, data: &[u8]) -> Result<(), FsError>;

    /// Renames a file. Fails if `to` exists, so a rename never replaces a file.
    ///
    /// # Errors
    /// [`FsError::NotFound`], [`FsError::AlreadyExists`], storage errors.
    fn rename(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError>;

    /// Renames a file back to the path this writer found it at, undoing a step of its own (a
    /// case-only rename's put-back from its temporary name): as [`Fs::rename`], never replacing
    /// a file, but not refused with [`FsError::LockLost`], since a no-replace rename back to
    /// where the file was overwrites no other writer's content, and refusing it would leave the
    /// file under a temporary name (R-3.3.7). The default is [`Fs::rename`].
    ///
    /// # Errors
    /// As [`Fs::rename`], never [`FsError::LockLost`] where a store checks its lock.
    fn rename_back(&self, from: &VaultPath, to: &VaultPath) -> Result<(), FsError> {
        self.rename(from, to)
    }

    /// Removes a file.
    ///
    /// # Errors
    /// [`FsError::NotFound`], storage errors.
    fn remove(&self, path: &VaultPath) -> Result<(), FsError>;

    /// The hash of the file's content, or `None` if it does not exist.
    ///
    /// # Errors
    /// Storage errors.
    fn hash(&self, path: &VaultPath) -> Result<Option<ContentHash>, FsError> {
        Ok(self.read(path)?.map(|bytes| ContentHash::of(&bytes)))
    }

    /// Whether the file exists. The default reads it; a store that can ask cheaply overrides it.
    ///
    /// # Errors
    /// Storage errors.
    fn exists(&self, path: &VaultPath) -> Result<bool, FsError> {
        Ok(self.read(path)?.is_some())
    }

    /// The file's size in bytes, or `None` if it does not exist. The default reads the file; a
    /// store that can ask cheaply overrides it, so a listing of sizes never copies contents.
    ///
    /// # Errors
    /// Storage errors.
    fn len(&self, path: &VaultPath) -> Result<Option<u64>, FsError> {
        Ok(self.read(path)?.map(|bytes| bytes.len() as u64))
    }

    /// A stamp of the file (its size and modification time) that changes whenever its content
    /// does, so a reader can skip re-reading a file it has already read; `None` when the storage
    /// has none it can trust (the default), the file is missing, or it was modified so recently
    /// that a later write could keep the same stamp.
    ///
    /// # Errors
    /// Storage errors.
    fn stamp(&self, _path: &VaultPath) -> Result<Option<Stamp>, FsError> {
        Ok(None)
    }

    /// The vault's `.allmend/local/` as a folder of the device's own filesystem, for state
    /// that needs real files (the search index, R-3.2.29); `None` (the default) where the
    /// storage is not a local folder.
    fn local_dir(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// The vault's folder on this computer's disk, for what looks at the folder around it (the
    /// sync tools it is in, R-3.3.118); `None` for storage that is no local folder.
    fn root_dir(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// The device this storage writes as (R-3.3.115): `None` for storage that has none (memory,
    /// the server's store, a writer in a sandbox).
    fn device(&self) -> Option<&str> {
        None
    }

    /// This computer as the vault's device stamp records it (R-3.3.116, R-3.1.86): `None` for
    /// storage that has none (memory, the server's store, the browser).
    fn computer(&self) -> Option<&crate::vault::device::Computer> {
        None
    }

    /// Every file, recursively, except `.allmend/local/` and temporary files (R-3.3.1).
    ///
    /// # Errors
    /// Storage errors.
    fn list(&self) -> Result<Listing, FsError>;

    /// Creates the folder `path` and every missing parent, empty (R-3.3.1). A folder that exists
    /// is kept as it is. The default refuses: a storage that keeps files only has no empty
    /// folders.
    ///
    /// # Errors
    /// [`FsError::NoEmptyFolders`] where the storage cannot hold one; a file at `path` or at one
    /// of its parents (`AlreadyExists`, `NotADirectory`); storage errors.
    fn create_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        Err(FsError::NoEmptyFolders(path.clone()))
    }

    /// Removes the folder `path` if it holds nothing (no file, no folder); its parents are kept.
    ///
    /// # Errors
    /// [`FsError::NotFound`] when there is no such folder; a folder that is not empty
    /// (`DirectoryNotEmpty`); storage errors.
    fn remove_folder(&self, path: &VaultPath) -> Result<(), FsError> {
        Err(FsError::NotFound(path.clone()))
    }

    /// Every folder that holds no file at any depth (only empty folders, or nothing), in path
    /// order, except under `.allmend/local/` (R-3.3.1). Folders with names the listing would skip
    /// are left out. The default has none.
    ///
    /// # Errors
    /// Storage errors.
    fn empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        Ok(Vec::new())
    }

    /// [`Fs::empty_folders`] without the hidden ones (a segment starting with `.`), which no
    /// tree shows (R-3.10.14): what the notes tree reads on every change. A storage may answer
    /// it without listing what hidden folders hold (`.git/` can hold thousands of folders); the
    /// default filters the full list.
    ///
    /// # Errors
    /// Storage errors.
    fn shown_empty_folders(&self) -> Result<Vec<VaultPath>, FsError> {
        Ok(self
            .empty_folders()?
            .into_iter()
            .filter(|f| !f.segments().any(|s| s.starts_with('.')))
            .collect())
    }

    /// Compare-and-swap: if the file's hash is `expected` (`None`: the file must not exist),
    /// replace its content with `new` (`None`: remove it); otherwise write nothing (R-3.3.7).
    ///
    /// # Errors
    /// Storage errors.
    fn swap(
        &self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        new: Option<&[u8]>,
    ) -> Result<SwapOutcome, FsError>;

    /// Runs `f` while holding the vault's write lock, which every thread and process using this
    /// vault takes around its writes and history appends (R-3.3.7). Not re-entrant.
    ///
    /// # Errors
    /// The lock cannot be taken, or `f` failed.
    fn with_lock(&self, f: &mut dyn FnMut() -> Result<(), FsError>) -> Result<(), FsError>;

    /// Takes the vault's sync lock (R-3.4.21), which a sync client holds for a whole round or
    /// confirmed write, so that of all the clients on one folder (the app, `allmend watch`,
    /// `allmend sync`, a stdio MCP agent, in any process) only one syncs at a time. With `wait`
    /// it blocks until the lock is free; without, it answers `Ok(None)` when another holds it.
    /// The lock is held while the returned guard lives; dropping it releases the lock. Not
    /// re-entrant. It is apart from the write lock ([`Fs::with_lock`]), which a round takes for
    /// each of its writes inside it.
    ///
    /// The default grants it at once: a storage that only one client reaches (the server's
    /// store; the browser's, which a Web Lock per vault guards) needs no lock of its own.
    ///
    /// # Errors
    /// The lock cannot be taken (its file cannot be made or locked).
    fn sync_lock(&self, wait: bool) -> Result<Option<SyncLockGuard<'_>>, FsError> {
        let _ = wait; // granted either way
        Ok(Some(Box::new(())))
    }
}

/// The vault's sync lock while held ([`Fs::sync_lock`]): whatever keeps it (a locked file, a
/// guard); dropping it releases the lock.
pub type SyncLockGuard<'a> = Box<dyn Send + Sync + 'a>;

/// Whether a path is under `.allmend/local/` (R-3.3.1), ignoring letter case and Unicode
/// normalisation as the case key does: on a case-insensitive filesystem (macOS, Windows)
/// `.allmend/Local/x` is the same folder, so it is never synced or written as a vault file.
#[must_use]
pub fn is_local(path: &str) -> bool {
    use unicode_normalization::UnicodeNormalization as _;
    // Only the first segments matter: `LOCAL_DIR` and the `/` after it.
    let head: String = path
        .chars()
        .take(LOCAL_DIR.len() + 1)
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .nfc()
        .collect();
    head.strip_prefix(LOCAL_DIR)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether a file name is one of the temporary files atomic writes use (R-3.3.2).
#[must_use]
pub fn is_temp_name(name: &str) -> bool {
    name.contains(TEMP_MARKER)
}

/// Whether a listing leaves `path` out silently: `.allmend/local/` and temporary files (R-3.3.1).
#[must_use]
pub fn is_unlisted(path: &str) -> bool {
    is_local(path) || path.rsplit('/').next().is_some_and(is_temp_name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn r_3_3_1_unlisted_paths() {
        // R-3.3.1
        assert!(is_local(".allmend/local"));
        assert!(is_local(".allmend/local/history/log.jsonl"));
        assert!(!is_local(".allmend/config.toml"));
        assert!(!is_local(".allmend/localx"));
        // A case-insensitive filesystem holds these in the real `.allmend/local/`.
        assert!(is_local(".allmend/Local/history/blobs/x"));
        assert!(is_local(".ALLMEND/LOCAL"));
        assert!(is_local(".Allmend/local/sync/state.json"));
        assert!(!is_local(".allmend/Localx/y"));
        assert!(is_unlisted("a/.x.md.allmend-tmp-1"));
        assert!(!is_unlisted("a/x.md"));
        let err = FsError::io("read", "a.md", &std::io::Error::other("boom"));
        assert!(err.to_string().contains("read `a.md`: boom"));
    }
}
