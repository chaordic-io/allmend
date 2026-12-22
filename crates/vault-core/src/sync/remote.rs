// SPDX-License-Identifier: AGPL-3.0-or-later
//! A vault's remote (R-3.3.62): `.allmend/local/remote.json`, the server and the vault's id there,
//! per device and never synced; and disconnecting a vault from it (docs/proposals/app-sync.md
//! §3.2): the remote and the sync state go, every file stays, and the server vault is untouched.
//!
//! The file's shape is the CLI's (`{"server": …, "vault_id": …}`), so a folder the CLI cloned
//! syncs in the desktop app and the reverse.

use serde::{Deserialize, Serialize};

use crate::paths::VaultPath;
use crate::vault::members::{MEMBERS_CACHE_PATH, REMOTE_PATH};
use crate::vault::{Fs, FsError};

use super::state::{BASE_BLOBS_DIR, STATE_PATH, SYNC_DIR, StateError, SyncState, base_blob_path};

/// A vault's remote: the server and the vault id there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    /// The server's base URL, without a trailing `/`.
    pub server: String,
    /// The vault's id on the server.
    pub vault_id: String,
}

/// Why the remote cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteError {
    /// Storage failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The file is there but is not a remote.
    #[error("`{path}` cannot be read: {0}", path = REMOTE_PATH)]
    Corrupt(String),
}

fn fixed(path: &str) -> VaultPath {
    VaultPath::new(path).unwrap_or_else(|_| unreachable!("a constant valid path"))
}

impl Remote {
    /// The vault's remote, `None` for a vault on this device only.
    ///
    /// # Errors
    /// Storage errors, or a file that is not a remote (left as it is).
    pub fn load(fs: &dyn Fs) -> Result<Option<Self>, RemoteError> {
        match fs.read(&fixed(REMOTE_PATH))? {
            None => Ok(None),
            Some(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| RemoteError::Corrupt(e.to_string())),
        }
    }

    /// Writes the remote, atomically (R-3.3.2), as the CLI writes it.
    ///
    /// # Errors
    /// Storage errors.
    pub fn save(&self, fs: &dyn Fs) -> Result<(), FsError> {
        let text = serde_json::to_string_pretty(self).unwrap_or_default();
        fs.write_atomic(&fixed(REMOTE_PATH), text.as_bytes())
    }
}

/// Removes what a vault's sync keeps on this device: the remote first (so nothing syncs the
/// folder from then on), then, under the folder's sync lock (R-3.4.21), the sync state, its base
/// contents and the member cache. Every vault file stays, and so does the lock file, which another
/// client may hold. Removing what is already gone is no failure.
///
/// # Errors
/// Storage errors; what was removed before stays removed.
pub fn disconnect(fs: &dyn Fs) -> Result<(), StateError> {
    remove(fs, &fixed(REMOTE_PATH))?;
    let _lock = fs.sync_lock(true)?;
    clear_state(fs)?;
    remove(fs, &fixed(MEMBERS_CACHE_PATH))?;
    for folder in [BASE_BLOBS_DIR, SYNC_DIR] {
        // A folder that still holds something (the lock file, a stray file) stays.
        let _ = fs.remove_folder(&fixed(folder));
    }
    Ok(())
}

/// Removes the sync state and the base contents it names: the folder syncs from scratch next
/// time. A state that cannot be read is removed all the same; its base contents then stay.
///
/// # Errors
/// Storage errors.
pub(super) fn clear_state(fs: &dyn Fs) -> Result<(), StateError> {
    if let Ok(state) = SyncState::load(fs) {
        let mut hashes: Vec<_> = state.bases.iter().map(|(_, h)| *h).collect();
        hashes.sort();
        hashes.dedup();
        for hash in hashes {
            remove(fs, &base_blob_path(&hash))?;
        }
    }
    remove(fs, &fixed(STATE_PATH))?;
    Ok(())
}

/// Removes `path`; one that is not there is removed already.
fn remove(fs: &dyn Fs, path: &VaultPath) -> Result<(), FsError> {
    let removed = fs.remove(path);
    if matches!(removed, Err(FsError::NotFound(_))) {
        return Ok(());
    }
    removed
}
