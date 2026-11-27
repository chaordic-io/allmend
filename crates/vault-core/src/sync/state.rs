//! The client's sync state in `.mimirbase/local/sync/` (R-3.4.21): the last pulled revision, the
//! base manifest (the server's files at that revision) and the base contents for 3-way merges.

use serde::{Deserialize, Serialize};

use crate::paths::VaultPath;
use crate::vault::{Fs, FsError};

use super::wire::{BlobHash, Manifest, Rev};

/// The folder of the sync state.
pub const SYNC_DIR: &str = ".mimirbase/local/sync";

/// The state file.
pub const STATE_PATH: &str = ".mimirbase/local/sync/state.json";

/// The folder of base contents, each named by its SHA-256.
pub const BASE_BLOBS_DIR: &str = ".mimirbase/local/sync/blobs";

/// The persisted sync state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    /// The layout version of this file (1).
    pub format: u32,
    /// The last revision pulled.
    pub rev: Rev,
    /// The server's files at `rev`: each file's base.
    pub bases: Manifest,
    /// A push that may have reached the server without an answer: a retry of the same ops
    /// reuses its client change id (R-3.4.25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_push: Option<PendingPush>,
    /// Paths a pull could not write for a file/folder clash, with the server's version of each
    /// (`None`: deleted there). Their bases stay as they were; each later pull tries them again,
    /// so they arrive once the clash is gone (R-3.4.22).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub clashed: std::collections::BTreeMap<crate::sync::wire::VaultPath, Option<BlobHash>>,
}

/// The client change id of a push, and the hash of the ops it was for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingPush {
    /// The client change id.
    pub change_id: String,
    /// The SHA-256 of the ops' JSON: the id is reused only for exactly these ops.
    pub ops_hash: BlobHash,
}

fn fixed(path: &str) -> VaultPath {
    VaultPath::new(path).unwrap_or_else(|_| unreachable!("a constant valid path"))
}

/// A base blob's path.
#[must_use]
pub fn base_blob_path(hash: &BlobHash) -> VaultPath {
    fixed(&format!("{BASE_BLOBS_DIR}/{hash}"))
}

/// Why the sync state cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    /// Storage failed.
    #[error(transparent)]
    Fs(#[from] FsError),
    /// The file is not a sync state.
    #[error("`.mimirbase/local/sync/state.json` cannot be read: {0}")]
    Corrupt(String),
}

impl SyncState {
    /// Reads the state; a vault that never synced has the empty state.
    ///
    /// # Errors
    /// Storage errors, or a file that is not a sync state.
    pub fn load(fs: &dyn Fs) -> Result<Self, StateError> {
        match fs.read(&fixed(STATE_PATH))? {
            None => Ok(Self {
                format: 1,
                ..Self::default()
            }),
            Some(bytes) => {
                serde_json::from_slice(&bytes).map_err(|e| StateError::Corrupt(e.to_string()))
            }
        }
    }

    /// Writes the state atomically (R-3.3.2).
    ///
    /// # Errors
    /// Storage errors.
    pub fn save(&self, fs: &dyn Fs) -> Result<(), FsError> {
        let text = serde_json::to_vec_pretty(self).unwrap_or_default();
        fs.write_atomic(&fixed(STATE_PATH), &text)
    }
}
