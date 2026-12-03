// SPDX-License-Identifier: AGPL-3.0-or-later
//! The authoritative vault store on S3-compatible object storage (`docs/spec/05-server.md`
//! "Storage" and "Vault store layout", `docs/SPEC.md` 3.5).
//!
//! A [`Store`] is a bucket that passed the conditional-write probe; [`Store::vault`] gives a
//! [`VaultStore`] with the operations on one vault: blobs, commits (create-only log objects),
//! the head, the log, manifests, snapshots and GC. `allmend-server` builds on it; clients that sync
//! straight to a bucket will later use the same layout.

mod config;
mod error;
mod gc;
mod keys;
mod model;
mod store;

pub use config::{ConfigError, Credentials, S3Config, Secret};
pub use error::StoreError;
pub use gc::{GcLease, GcPolicy, GcReport, Reachable};
pub use keys::{parse_rev_file, rev_name};
pub use model::{
    Actor, ActorKind, ApplyError, BlobHash, Change, ChangeError, ChangeIds, DeviceId,
    FORMAT_VERSION, ID_WINDOW, Manifest, Op, OpConflict, ParseError, Rev, Snapshot, VaultId,
    VaultMeta, VaultPath,
};
pub use store::{BlobStream, SnapshotOutcome, Store, VaultStore};
