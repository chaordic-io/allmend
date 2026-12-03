// SPDX-License-Identifier: AGPL-3.0-or-later
//! The domain types stored in a vault store (`docs/spec/04-sync.md` "Model", `docs/SPEC.md` 3.5).
//!
//! The sync wire types (revisions, blob hashes, paths, actors, changes, manifests) are defined
//! once in `vault_core::sync::wire` (E2) and re-exported here under the same names, so this
//! crate's API and JSON are unchanged. The store's own objects are below: a snapshot
//! `snapshots/<rev>.json` holds a [`Snapshot`], and `vault.json` holds a [`VaultMeta`].
//!
//! Two more objects are written by this crate and documented here, since clients that sync
//! straight to a bucket use the same layout:
//!
//! - `log/<rev, 12 digits>.json`: one [`Change`] as JSON, with its fields at the top level next
//!   to `"format": `[`FORMAT_VERSION`] (R-3.5.3).
//! - `gc/lease/<epoch, 12 digits>.json`: one GC lease epoch (R-3.5.10), an object with
//!   `format` ([`FORMAT_VERSION`]), `epoch` (the number in its key), `holder` (who took it),
//!   `acquired` and `expires` (RFC 3339 timestamps) and `released` (true for the epoch a holder
//!   writes to give the lease up, with `expires` equal to `acquired`). The highest epoch is the
//!   lease; a process takes it by creating the next number create-only.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub use vault_core::sync::wire::{
    Actor, ActorKind, ApplyError, BlobHash, Change, ChangeError, DeviceId, Manifest, Op,
    OpConflict, ParseError, Rev, VaultId, VaultPath,
};

/// The version of the store layout and its JSON objects written by this crate.
pub const FORMAT_VERSION: u32 = 1;

/// `vault.json`: written once when the vault is created (R-3.5.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultMeta {
    /// The layout version ([`FORMAT_VERSION`]).
    pub format: u32,
    /// The vault.
    pub vault_id: VaultId,
    /// When it was created.
    pub created: Timestamp,
}

/// `snapshots/<rev>.json`: the full manifest at a revision (R-3.5.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The layout version ([`FORMAT_VERSION`]).
    pub format: u32,
    /// The revision.
    pub rev: Rev,
    /// The timestamp of the change at `rev`.
    pub timestamp: Timestamp,
    /// The files at `rev`.
    pub manifest: Manifest,
    /// The client change ids of the changes up to `rev`, within [`ID_WINDOW`] of it, so a cold
    /// head load reads no more of the log than the manifest needs (R-3.9.13). Absent in a
    /// snapshot written before they were recorded. Derived data: comparing a snapshot with the
    /// log ([`Snapshot::same_state`]) leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<ChangeIds>,
}

impl Snapshot {
    /// Whether `self` and `other` describe the same state: format, revision, timestamp and
    /// manifest (R-3.5.7). The ids are derived and may be known to a different depth.
    #[must_use]
    pub fn same_state(&self, other: &Self) -> bool {
        self.format == other.format
            && self.rev == other.rev
            && self.timestamp == other.timestamp
            && self.manifest == other.manifest
    }
}

/// How many of a vault's latest changes a retry is recognised among by its client change id
/// (R-3.9.13).
pub const ID_WINDOW: u64 = 1000;

/// The client change ids of a stretch of the log that ends at some revision: those of every
/// change after `after`, as (revision, id) in ascending order (R-3.9.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeIds {
    /// The ids are complete for the changes after this revision.
    pub after: Rev,
    /// The changes that carried an id, ascending.
    pub ids: Vec<(Rev, String)>,
}

impl ChangeIds {
    /// No ids, complete after `after`.
    #[must_use]
    pub const fn after(after: Rev) -> Self {
        Self {
            after,
            ids: Vec::new(),
        }
    }

    /// Drops the ids more than [`ID_WINDOW`] before `head`.
    pub fn trim(&mut self, head: Rev) {
        let floor = head.get().saturating_sub(ID_WINDOW);
        if self.after.get() < floor {
            self.after = Rev::new(floor).unwrap_or(self.after);
        }
        let after = self.after;
        self.ids.retain(|(rev, _)| *rev > after);
    }

    /// Whether these ids fit a stretch ending at `rev`: `after` at or before it, and every id
    /// after `after`, at or before `rev`, ascending.
    #[must_use]
    pub fn fits(&self, rev: Rev) -> bool {
        self.after <= rev
            && self.ids.iter().all(|(r, _)| *r > self.after && *r <= rev)
            && self.ids.windows(2).all(|w| w[0].0 < w[1].0)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Trimming keeps exactly the ids within the window of the head that were known, and
        /// what fitted still fits.
        #[test]
        fn trim_keeps_the_window(
            after in 0_u64..3000,
            gaps in proptest::collection::vec(1_u64..40, 0..120),
            ahead in 0_u64..2500,
        ) {
            let mut revs = Vec::new();
            let mut at = after;
            for g in gaps {
                at += g;
                revs.push(at);
            }
            let head = Rev::new(at + ahead).unwrap();
            let mut ids = ChangeIds {
                after: Rev::new(after).unwrap(),
                ids: revs.iter().map(|r| (Rev::new(*r).unwrap(), r.to_string())).collect(),
            };
            prop_assert!(ids.fits(head));
            ids.trim(head);
            prop_assert!(ids.fits(head));
            let floor = head.get().saturating_sub(ID_WINDOW);
            prop_assert_eq!(ids.after.get(), after.max(floor));
            let kept: Vec<u64> = ids.ids.iter().map(|(r, _)| r.get()).collect();
            let want: Vec<u64> = revs.into_iter().filter(|r| *r > after.max(floor)).collect();
            prop_assert_eq!(kept, want);
        }
    }

    #[test]
    fn ids_that_do_not_fit_are_told_apart() {
        let r = |n| Rev::new(n).unwrap();
        let ids = |after, revs: &[u64]| ChangeIds {
            after: r(after),
            ids: revs.iter().map(|n| (r(*n), String::new())).collect(),
        };
        assert!(ids(2, &[3, 5]).fits(r(5)));
        assert!(!ids(2, &[3, 6]).fits(r(5)), "past the revision");
        assert!(!ids(3, &[3]).fits(r(5)), "at `after`");
        assert!(!ids(2, &[4, 3]).fits(r(5)), "out of order");
        assert!(!ids(6, &[]).fits(r(5)), "after past the revision");
    }
}
