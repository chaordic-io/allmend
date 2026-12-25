// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client's sync state in `.allmend/local/sync/` (R-3.4.21): the last pulled revision, the
//! base manifest (the server's files at that revision) and the base contents for 3-way merges.

use serde::{Deserialize, Serialize};

use crate::paths::VaultPath;
use crate::vault::{Fs, FsError};

use super::wire::{BlobHash, Manifest, Rev};

/// The folder of the sync state.
pub const SYNC_DIR: &str = concat!(vault_dir!(), "/local/sync");

/// The state file.
pub const STATE_PATH: &str = concat!(vault_dir!(), "/local/sync/state.json");

/// The folder of base contents, each named by its SHA-256.
pub const BASE_BLOBS_DIR: &str = concat!(vault_dir!(), "/local/sync/blobs");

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
    /// The member's role in the vault as the server last reported it (`GET /vaults/{id}`),
    /// learnt at each sync round; `None` until a server told it. This is a local, unsynced
    /// cache of the server's answer, kept under `.allmend/local/` and never in a vault file:
    /// membership and roles live only on the server (CLAUDE.md), which checks every write
    /// itself. It only lets the device skip writes the server would refuse (R-3.3.72).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<MemberRole>,
    /// A link (R-3.4.34) whose round has not finished yet: until one does, every pull refuses a
    /// file that has no base and differs from the server's version (`SyncError::Differ`), with
    /// nothing written, instead of merging it against an empty base (R-3.4.10).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub linking: bool,
    /// Files a pull merged another device's version into while they held a local agent's own
    /// work not pushed yet (a refused agent's changes wait, R-3.4.36), with that agent
    /// (`agent:<name>`): the merge is this device's change, and its push names the agent as a
    /// co-author (R-3.9.14; product owner 2026-12-25), until a push of the file commits. Local
    /// and unsynced, like the rest of this file: lost, the file goes as the device's alone.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub merged_agents:
        std::collections::BTreeMap<crate::sync::wire::VaultPath, Vec<crate::sync::wire::Actor>>,
}

/// A member's role in a vault, as `allmend-server` names it (R-2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberRole {
    /// Reads only.
    Viewer,
    /// Reads and writes.
    Editor,
    /// Everything.
    Owner,
}

impl MemberRole {
    /// The role named `name` in the server's answer; `None` for a name this version doesn't know.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "viewer" => Some(Self::Viewer),
            "editor" => Some(Self::Editor),
            "owner" => Some(Self::Owner),
            _ => None,
        }
    }

    /// The role's name as the server writes it (`viewer`, `editor`, `owner`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Editor => "editor",
            Self::Owner => "owner",
        }
    }

    /// Whether the role may write files (editors and owners, R-2.2).
    #[must_use]
    pub const fn can_write(self) -> bool {
        !matches!(self, Self::Viewer)
    }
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
    #[error("`{path}` cannot be read: {0}", path = STATE_PATH)]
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
