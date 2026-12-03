// SPDX-License-Identifier: AGPL-3.0-or-later
//! The store's error type.

use jiff::Timestamp;

use crate::config::ConfigError;
use crate::model::{BlobHash, ChangeError, Rev};

/// Everything a store operation can fail with. The variants a caller acts on are typed:
/// [`StoreError::Conflict`] (retry at the next revision), [`StoreError::MissingBlobs`] (upload
/// them first), [`StoreError::LeaseHeld`] (another GC runs).
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    /// The configuration is not usable.
    #[error("invalid store configuration: {0}")]
    Config(#[from] ConfigError),
    /// A request to the object store failed (network, permissions, server error).
    #[error("object store request failed: {0}")]
    Backend(#[source] object_store::Error),
    /// The store accepted a second create-only write of the probe key: it ignores
    /// `If-None-Match`, so it cannot order commits (R-3.5.8).
    #[error("the store does not honour create-only conditional writes (If-None-Match: *)")]
    ConditionalWritesUnsupported,
    /// Another writer committed this revision first (R-3.5.3). Re-read the head, re-check the
    /// ops and retry at the next revision.
    #[error("revision {rev} was committed by another writer")]
    Conflict {
        /// The revision that was taken.
        rev: Rev,
    },
    /// The change refers to blobs that are not in the store (R-3.5.4).
    #[error("{} referenced blob(s) are not in the store", hashes.len())]
    MissingBlobs {
        /// The missing blobs.
        hashes: Vec<BlobHash>,
    },
    /// The change's parent revision does not exist yet, so committing it would leave a gap
    /// (R-3.5.4).
    #[error("revision {rev} cannot be committed: its parent does not exist")]
    ParentMissing {
        /// The revision that was to be committed.
        rev: Rev,
    },
    /// The change is not well formed.
    #[error("invalid change: {0}")]
    InvalidChange(#[from] ChangeError),
    /// The vault has no `vault.json`.
    #[error("the vault does not exist")]
    VaultNotFound,
    /// `vault.json` exists already (R-3.5.1).
    #[error("the vault exists already")]
    VaultExists,
    /// The revision does not exist (it is above the head).
    #[error("revision {rev} does not exist")]
    RevNotFound {
        /// The revision asked for.
        rev: Rev,
    },
    /// The blob is not in the store.
    #[error("blob {hash} is not in the store")]
    BlobNotFound {
        /// The blob.
        hash: BlobHash,
    },
    /// Content does not match the hash it is stored or offered under (R-3.5.2).
    #[error("blob content hashes to {actual}, not {expected}")]
    BlobHashMismatch {
        /// The address.
        expected: BlobHash,
        /// The hash of the content.
        actual: BlobHash,
    },
    /// An object in the store is not what the layout says it must be. This is a broken
    /// invariant: never retry, report it.
    #[error("corrupt store object {key}: {reason}")]
    Corrupt {
        /// The object's key.
        key: String,
        /// What is wrong.
        reason: String,
    },
    /// Another process holds the GC lease (R-3.5.10).
    #[error("the GC lease is held by {holder} until {expires}")]
    LeaseHeld {
        /// Its holder.
        holder: String,
        /// When it expires.
        expires: Timestamp,
    },
    /// This process's GC lease expired or was taken over; stop (R-3.5.10).
    #[error("the GC lease was lost")]
    LeaseLost,
}

impl StoreError {
    /// Whether this is a [`StoreError::Conflict`].
    #[must_use]
    pub const fn is_conflict(&self) -> bool {
        matches!(self, Self::Conflict { .. })
    }

    pub(crate) fn corrupt(key: &dyn std::fmt::Display, reason: &dyn std::fmt::Display) -> Self {
        Self::Corrupt {
            key: key.to_string(),
            reason: reason.to_string(),
        }
    }
}

impl From<object_store::Error> for StoreError {
    fn from(e: object_store::Error) -> Self {
        Self::Backend(e)
    }
}
