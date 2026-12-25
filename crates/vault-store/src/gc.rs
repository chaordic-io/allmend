// SPDX-License-Identifier: AGPL-3.0-or-later
//! Garbage collection of unreachable blobs, under a lease (`docs/SPEC.md` 3.5, R-3.5.9 and
//! R-3.5.10).
//!
//! Deleting is in two steps so a blob that a commit started to use while GC ran is never lost:
//! a sweep moves unreachable blobs older than the grace period to `trash/`, and a later sweep
//! restores trashed blobs that became reachable and deletes the ones still unreachable once
//! they have been in the trash longer than the grace period. Reads fall back to the trash.

use std::collections::BTreeSet;

use futures_util::TryStreamExt;
use jiff::{SignedDuration, Timestamp};
use object_store::ObjectStoreExt;
use serde::{Deserialize, Serialize};
use tracing::{debug, instrument};

use crate::error::StoreError;
use crate::model::{BlobHash, FORMAT_VERSION, Manifest, Rev};
use crate::store::{
    Created, VaultStore, apply, check_format, create_only, decode, get, list, list_revs, to_json,
};

/// How often a sweep re-checks its lease while deleting.
const LEASE_CHECK_EVERY: usize = 64;

/// The GC lease of one vault, held by this process until `expires`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GcLease {
    epoch: Rev,
    holder: String,
    expires: Timestamp,
    /// The `now` the lease was taken at, and the moment on this process's monotonic clock it was
    /// taken: a check adds the time passed since, so a long sweep notices that its lease
    /// expired even though it was given one `now` (R-3.5.10).
    acquired: Timestamp,
    started: std::time::Instant,
}

impl GcLease {
    /// Who holds it.
    #[must_use]
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// When it expires.
    #[must_use]
    pub const fn expires(&self) -> Timestamp {
        self.expires
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LeaseFile {
    format: u32,
    epoch: Rev,
    holder: String,
    acquired: Timestamp,
    expires: Timestamp,
    released: bool,
}

/// How GC treats time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GcPolicy {
    /// Every blob referenced by a change inside this window (back from now) is kept, as is
    /// every blob of the manifest just before the window.
    pub retention: SignedDuration,
    /// Blobs younger than this are never moved to the trash (they may belong to a commit in
    /// progress), and trashed blobs are deleted only after this long in the trash.
    pub grace: SignedDuration,
    /// How long the lease is held; longer than one run takes.
    pub lease_ttl: SignedDuration,
}

/// The blobs GC must keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reachable {
    /// The head when they were computed.
    pub head: Rev,
    /// The kept blobs.
    pub hashes: BTreeSet<BlobHash>,
}

/// What a sweep did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GcReport {
    /// Unreachable blobs moved to the trash.
    pub trashed: Vec<BlobHash>,
    /// Trashed blobs that were reachable again and were moved back.
    pub restored: Vec<BlobHash>,
    /// Trashed blobs deleted for good.
    pub purged: Vec<BlobHash>,
}

fn shift(t: Timestamp, d: SignedDuration) -> Result<Timestamp, StoreError> {
    t.checked_add(d)
        .map_err(|e| StoreError::corrupt(&"<gc time>", &e))
}

fn mtime(meta: &object_store::ObjectMeta) -> Result<Timestamp, StoreError> {
    let dt = meta.last_modified;
    Timestamp::new(
        dt.timestamp(),
        i32::try_from(dt.timestamp_subsec_nanos()).unwrap_or(0),
    )
    .map_err(|e| StoreError::corrupt(&meta.location, &e))
}

/// The time to check `lease` at: `now`, or the lease's start plus the time passed since on the
/// monotonic clock, whichever is later.
fn lease_clock(lease: &GcLease, now: Timestamp) -> Timestamp {
    let passed = SignedDuration::try_from(lease.started.elapsed()).unwrap_or(SignedDuration::MAX);
    let clock = lease.acquired.checked_add(passed).unwrap_or(Timestamp::MAX);
    now.max(clock)
}

fn blob_of(meta: &object_store::ObjectMeta) -> Result<BlobHash, StoreError> {
    meta.location
        .filename()
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| StoreError::corrupt(&meta.location, &"not a blob hash"))
}

impl VaultStore {
    async fn lease_file(&self, epoch: Rev) -> Result<Option<LeaseFile>, StoreError> {
        let key = self.keys.lease(epoch);
        let Some(bytes) = get(&self.s3, &key).await? else {
            return Ok(None);
        };
        let file: LeaseFile = decode(&key, &bytes)?;
        check_format(&key, file.format)?;
        Ok(Some(file))
    }

    /// Takes the vault's GC lease for `ttl`. Leases are numbered epochs, each created with a
    /// create-only write: the next epoch can be created only by one process, and only once
    /// the current one is released or expired (R-3.5.10).
    ///
    /// # Errors
    /// [`StoreError::LeaseHeld`] while another holder's lease is live.
    #[instrument(level = "debug", name = "vault_store.gc_lease", skip_all,
        fields(vault = %self.id, holder = %holder))]
    pub async fn acquire_gc_lease(
        &self,
        holder: &str,
        ttl: SignedDuration,
        now: Timestamp,
    ) -> Result<GcLease, StoreError> {
        let epochs: Vec<Rev> = list_revs(&self.s3, &self.keys.leases_dir(), None)
            .try_collect()
            .await?;
        let current = epochs.iter().max().copied();
        if let Some(epoch) = current
            && let Some(file) = self.lease_file(epoch).await?
            && !file.released
            && file.expires > now
        {
            return Err(StoreError::LeaseHeld {
                holder: file.holder,
                expires: file.expires,
            });
        }
        let epoch = current.unwrap_or(Rev::ZERO).next().ok_or_else(|| {
            StoreError::corrupt(&self.keys.leases_dir(), &"lease epochs exhausted")
        })?;
        let file = LeaseFile {
            format: FORMAT_VERSION,
            epoch,
            holder: holder.to_owned(),
            acquired: now,
            expires: shift(now, ttl)?,
            released: false,
        };
        if create_only(&self.s3, &self.keys.lease(epoch), to_json(&file)?).await?
            == Created::Existed
        {
            let other = self.lease_file(epoch).await?;
            return Err(StoreError::LeaseHeld {
                holder: other
                    .as_ref()
                    .map_or_else(String::new, |o| o.holder.clone()),
                expires: other.map_or(file.expires, |o| o.expires),
            });
        }
        // Older epochs are history; only the highest one counts.
        for old in epochs.into_iter().filter(|e| *e < epoch) {
            self.s3.delete(&self.keys.lease(old)).await?;
        }
        Ok(GcLease {
            epoch,
            holder: file.holder,
            expires: file.expires,
            acquired: now,
            started: std::time::Instant::now(),
        })
    }

    /// Checks `lease` is still held: not expired at `now` (or at the time that has passed on
    /// this process's clock since the lease was taken, whichever is later), and no later epoch
    /// exists (R-3.5.10). Any epoch above the lease's counts, not only the next one: a later
    /// acquirer deletes the epochs below its own.
    ///
    /// # Errors
    /// [`StoreError::LeaseLost`].
    pub async fn check_gc_lease(&self, lease: &GcLease, now: Timestamp) -> Result<(), StoreError> {
        if lease_clock(lease, now) >= lease.expires || self.later_epoch_exists(lease).await? {
            return Err(StoreError::LeaseLost);
        }
        Ok(())
    }

    async fn later_epoch_exists(&self, lease: &GcLease) -> Result<bool, StoreError> {
        let mut later = std::pin::pin!(list_revs(
            &self.s3,
            &self.keys.leases_dir(),
            Some(&self.keys.lease(lease.epoch)),
        ));
        while let Some(epoch) = later.try_next().await? {
            if epoch > lease.epoch {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Releases `lease`, so another process can take it at once.
    ///
    /// # Errors
    /// [`StoreError::LeaseLost`] when it was taken over meanwhile.
    pub async fn release_gc_lease(&self, lease: GcLease, now: Timestamp) -> Result<(), StoreError> {
        // A later epoch means another holder took over, and may have deleted the next number:
        // re-creating it would be a stale release (R-3.5.10).
        if self.later_epoch_exists(&lease).await? {
            return Err(StoreError::LeaseLost);
        }
        let epoch = lease.epoch.next().ok_or(StoreError::LeaseLost)?;
        let file = LeaseFile {
            format: FORMAT_VERSION,
            epoch,
            holder: lease.holder,
            acquired: now,
            expires: now,
            released: true,
        };
        match create_only(&self.s3, &self.keys.lease(epoch), to_json(&file)?).await? {
            Created::New => Ok(()),
            Created::Existed => Err(StoreError::LeaseLost),
        }
    }

    /// The blobs GC must keep for a retention window starting at `cutoff`: the manifest at the
    /// last revision before the window, plus every blob put by a change inside it. Once one
    /// change is inside the window, all later ones are, whatever their clocks say (R-3.5.9).
    ///
    /// # Errors
    /// [`StoreError::Corrupt`] when the log does not replay.
    #[instrument(level = "debug", name = "vault_store.gc_reachable", skip_all,
        fields(vault = %self.id))]
    pub async fn gc_reachable(&self, cutoff: Timestamp) -> Result<Reachable, StoreError> {
        let head = self.head().await?;
        let (start, mut manifest) = self.gc_start(cutoff, head).await?;
        let mut at = start;
        let mut hashes = BTreeSet::new();
        let mut in_window = false;
        let mut log = std::pin::pin!(self.log_after(start, Some(head)));
        while let Some(change) = log.try_next().await? {
            if !in_window && change.timestamp >= cutoff {
                in_window = true;
                hashes.extend(manifest.iter().map(|(_, h)| *h));
            }
            apply(&self.keys, &mut manifest, &change)?;
            if in_window {
                hashes.extend(change.put_hashes());
            }
            at = change.rev;
        }
        if !in_window {
            hashes.extend(manifest.iter().map(|(_, h)| *h));
        }
        Ok(Reachable { head: at, hashes })
    }

    /// Where the scan of [`VaultStore::gc_reachable`] starts: the newest snapshot at or below
    /// `head` such that every change up to and including it is stamped before `cutoff`, with
    /// its manifest. Change timestamps come from the clocks of whichever processes committed,
    /// so a change several snapshots back can be stamped inside the window while every change
    /// since is not; starting after it would skip that change (R-3.5.9). The log is walked
    /// once from the start to its first change inside the window; timestamps are read from
    /// the small log objects, and only the chosen snapshot's manifest is downloaded.
    async fn gc_start(&self, cutoff: Timestamp, head: Rev) -> Result<(Rev, Manifest), StoreError> {
        let revs = self.snapshot_revs().await?;
        let Some(&newest) = revs.iter().rev().find(|&&r| r <= head) else {
            return Ok((Rev::ZERO, Manifest::new()));
        };
        let mut first_in_window = None;
        let mut log = std::pin::pin!(self.log_after(Rev::ZERO, Some(newest)));
        while let Some(change) = log.try_next().await? {
            if change.timestamp >= cutoff {
                first_in_window = Some(change.rev);
                break;
            }
        }
        let start = revs
            .iter()
            .rev()
            .copied()
            .find(|&r| r <= newest && first_in_window.is_none_or(|first| r < first));
        match start {
            Some(rev) => Ok((rev, self.snapshot(rev).await?.manifest)),
            None => Ok((Rev::ZERO, Manifest::new())),
        }
    }

    /// One sweep under `lease`: restores trashed blobs that are reachable, deletes trashed
    /// blobs that are unreachable and older than `grace`, and moves unreachable blobs older than
    /// `grace` to the trash (R-3.5.9).
    ///
    /// # Errors
    /// [`StoreError::LeaseLost`] when the lease ends during the sweep (it stops there).
    #[instrument(level = "debug", name = "vault_store.gc_sweep", skip_all,
        fields(vault = %self.id, head = %reachable.head))]
    pub async fn gc_sweep(
        &self,
        lease: &GcLease,
        reachable: &Reachable,
        grace: SignedDuration,
        now: Timestamp,
    ) -> Result<GcReport, StoreError> {
        let old = shift(now, -grace)?;
        let mut report = GcReport::default();
        let mut touched = 0usize;

        self.check_gc_lease(lease, now).await?;
        let trash: Vec<_> = list(&self.s3, &self.keys.trash_dir(), None)
            .try_collect()
            .await?;
        for meta in &trash {
            let hash = blob_of(meta)?;
            if reachable.hashes.contains(&hash) {
                if !self.has_blob(&hash).await? {
                    self.s3.copy(&meta.location, &self.keys.blob(&hash)).await?;
                }
                self.s3.delete(&meta.location).await?;
                report.restored.push(hash);
            } else if mtime(meta)? < old {
                if touched.is_multiple_of(LEASE_CHECK_EVERY) {
                    self.check_gc_lease(lease, now).await?;
                }
                touched += 1;
                self.s3.delete(&meta.location).await?;
                report.purged.push(hash);
            }
        }

        let blobs: Vec<_> = list(&self.s3, &self.keys.blobs_dir(), None)
            .try_collect()
            .await?;
        for meta in &blobs {
            let hash = blob_of(meta)?;
            if reachable.hashes.contains(&hash) || mtime(meta)? >= old {
                continue;
            }
            if touched.is_multiple_of(LEASE_CHECK_EVERY) {
                self.check_gc_lease(lease, now).await?;
            }
            touched += 1;
            self.s3
                .copy(&meta.location, &self.keys.trash(&hash))
                .await?;
            self.s3.delete(&meta.location).await?;
            report.trashed.push(hash);
        }
        debug!(
            trashed = report.trashed.len(),
            restored = report.restored.len(),
            purged = report.purged.len(),
            "gc sweep done"
        );
        Ok(report)
    }

    /// Computes what is reachable and sweeps under `lease`, which the caller took
    /// ([`VaultStore::acquire_gc_lease`]) and releases: for a caller that does more work under
    /// the same lease, before or after the sweep. [`VaultStore::run_gc`] is this with the lease
    /// taken and released around it.
    ///
    /// # Errors
    /// Anything [`VaultStore::gc_reachable`] or [`VaultStore::gc_sweep`] returns.
    pub async fn gc_under_lease(
        &self,
        lease: &GcLease,
        policy: GcPolicy,
        now: Timestamp,
    ) -> Result<GcReport, StoreError> {
        let reachable = self.gc_reachable(shift(now, -policy.retention)?).await?;
        self.gc_sweep(lease, &reachable, policy.grace, now).await
    }

    /// One whole GC run: takes the lease, computes what is reachable, sweeps, releases the
    /// lease (also when the sweep fails).
    ///
    /// # Errors
    /// [`StoreError::LeaseHeld`] when another GC runs; anything the steps return.
    #[instrument(level = "info", name = "vault_store.gc", skip_all, fields(vault = %self.id))]
    pub async fn run_gc(
        &self,
        holder: &str,
        policy: GcPolicy,
        now: Timestamp,
    ) -> Result<GcReport, StoreError> {
        let lease = self.acquire_gc_lease(holder, policy.lease_ttl, now).await?;
        let result = self.gc_under_lease(&lease, policy, now).await;
        let released = self.release_gc_lease(lease, now).await;
        let report = result?;
        released?;
        Ok(report)
    }
}
