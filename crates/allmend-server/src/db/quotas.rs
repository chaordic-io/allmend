// SPDX-License-Identifier: AGPL-3.0-or-later
//! Quotas per account (R-3.8.21): counted inside the transaction that would pass them, under the
//! lock that serialises every write they count, so requests racing each other never pass one
//! together.
//!
//! **Storage** is the sum of `vault_blobs`: one row per blob the vault store keeps for a vault,
//! with its size, written (under the vault's lock, then the account's, after the check) before
//! the blob is stored and again after it, and taken out when GC deletes the blob for good or the
//! vault is purged. A row whose blob never reached the store (the store failed after the row was
//! written) counts until the vault is next counted from the store, which only ever refuses early.
//! A vault is counted from the store, by GC under its lease, when it was made before the
//! accounting or when a GC pass stopped between deleting blobs and taking out their rows
//! (`storage_uncounted`: GC marks a vault before it deletes anything and unmarks it once the
//! rows match the store), so a blob deleted for good never goes on counting.

use sqlx::{Any, Transaction};
use vault_store::BlobHash;

use super::{Db, DbError, StoreError, require};
use crate::authz::{Action, Grant};
use crate::ids::{UserId, VaultId};

/// Which quota a refusal is about (`[hosted]`, R-3.8.21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quota {
    /// The vaults an account owns.
    VaultsPerAccount,
    /// The members of a vault, its open invites counted as members.
    MembersPerVault,
    /// The bytes stored for the vaults an account owns.
    StoragePerAccount,
}

impl Quota {
    /// The config key and the API's name of the quota.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VaultsPerAccount => "vaults_per_account",
            Self::MembersPerVault => "members_per_vault",
            Self::StoragePerAccount => "storage_per_account",
        }
    }

    /// Refuses with [`StoreError::QuotaExceeded`] when `count` has reached `limit` (none: no
    /// limit).
    ///
    /// # Errors
    /// The refusal.
    pub fn check(self, limit: Option<u32>, count: i64) -> Result<(), StoreError> {
        match limit {
            Some(limit) if count >= i64::from(limit) => Err(StoreError::QuotaExceeded {
                quota: self,
                limit: u64::from(limit),
            }),
            _ => Ok(()),
        }
    }

    /// Refuses with [`StoreError::QuotaExceeded`] for [`Quota::StoragePerAccount`] when adding
    /// `adding` bytes to the `used` ones would pass `limit` (none: no limit). Reaching the limit
    /// exactly is allowed: the quota is the most bytes stored.
    ///
    /// # Errors
    /// The refusal.
    pub fn check_storage(limit: Option<u64>, used: i64, adding: i64) -> Result<(), StoreError> {
        match limit {
            Some(limit) if i128::from(used) + i128::from(adding) > i128::from(limit) => {
                Err(StoreError::QuotaExceeded {
                    quota: Self::StoragePerAccount,
                    limit,
                })
            }
            _ => Ok(()),
        }
    }
}

/// Takes the account's row lock for the rest of the transaction (SQLite: the write lock;
/// Postgres: the row lock), so the vaults it owns are counted and changed one request at a time.
async fn lock_account(tx: &mut Transaction<'_, Any>, user: &UserId) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET created_at = created_at WHERE id = $1")
        .bind(user.as_str())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Locks the account, then refuses when it owns `limit` vaults (not deleted) already.
pub(super) async fn vaults_left(
    tx: &mut Transaction<'_, Any>,
    user: &UserId,
    limit: Option<u32>,
) -> Result<(), StoreError> {
    if limit.is_none() {
        return Ok(());
    }
    lock_account(tx, user).await?;
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM vaults WHERE owner_id = $1 AND deleted_at IS NULL")
            .bind(user.as_str())
            .fetch_one(&mut **tx)
            .await?;
    Quota::VaultsPerAccount.check(limit, count)
}

/// Refuses when the vault (locked by the caller) has `limit` members already, with its open,
/// unexpired invites when `with_invites`.
pub(super) async fn members_left(
    tx: &mut Transaction<'_, Any>,
    vault: &str,
    limit: Option<u32>,
    with_invites: bool,
    now: i64,
) -> Result<(), StoreError> {
    if limit.is_none() {
        return Ok(());
    }
    let (members,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM memberships WHERE vault_id = $1")
        .bind(vault)
        .fetch_one(&mut **tx)
        .await?;
    let invites = if with_invites {
        let (open,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM invites WHERE vault_id = $1 \
             AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > $2",
        )
        .bind(vault)
        .bind(now)
        .fetch_one(&mut **tx)
        .await?;
        open
    } else {
        0
    };
    Quota::MembersPerVault.check(limit, members + invites)
}

/// The bytes stored for the vaults `user` owns (not deleted: a deleted vault counts again when
/// it is restored, as for the vault quota).
const OWNED_BYTES: &str = "SELECT CAST(COALESCE(SUM(b.bytes), 0) AS BIGINT) FROM vault_blobs b \
     JOIN vaults v ON v.id = b.vault_id WHERE v.owner_id = $1 AND v.deleted_at IS NULL";

/// The bytes stored for one vault.
async fn vault_bytes(tx: &mut Transaction<'_, Any>, vault: &str) -> Result<i64, sqlx::Error> {
    let (bytes,): (i64,) = sqlx::query_as(
        "SELECT CAST(COALESCE(SUM(bytes), 0) AS BIGINT) FROM vault_blobs WHERE vault_id = $1",
    )
    .bind(vault)
    .fetch_one(&mut **tx)
    .await?;
    Ok(bytes)
}

/// Whether the vault is there and not deleted.
async fn vault_live(tx: &mut Transaction<'_, Any>, vault: &str) -> Result<bool, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT id FROM vaults WHERE id = $1 AND deleted_at IS NULL")
            .bind(vault)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(row.is_some())
}

/// Locks the account, then refuses when `adding` bytes would take what is stored for the vaults
/// it owns past `limit`.
pub(super) async fn storage_left(
    tx: &mut Transaction<'_, Any>,
    user: &UserId,
    limit: Option<u64>,
    adding: i64,
) -> Result<(), StoreError> {
    if limit.is_none() {
        return Ok(());
    }
    lock_account(tx, user).await?;
    let (stored,): (i64,) = sqlx::query_as(OWNED_BYTES)
        .bind(user.as_str())
        .fetch_one(&mut **tx)
        .await?;
    Quota::check_storage(limit, stored, adding)
}

/// Locks `user`'s account, then refuses when the bytes stored for `vault` (one it does not own
/// yet, or a deleted one of its own) would take it past `limit`: a restore or a transfer.
pub(super) async fn storage_left_for(
    tx: &mut Transaction<'_, Any>,
    user: &UserId,
    limit: Option<u64>,
    vault: &str,
) -> Result<(), StoreError> {
    if limit.is_none() {
        return Ok(());
    }
    // The lock is the transaction's first write, before anything is read (SQLite).
    lock_account(tx, user).await?;
    let bytes = vault_bytes(tx, vault).await?;
    storage_left(tx, user, limit, bytes).await
}

/// Records `blobs` (hash and size) as stored for `vault`; a blob recorded already stays as it is.
pub(super) async fn insert_blobs(
    tx: &mut Transaction<'_, Any>,
    vault: &str,
    blobs: &[(BlobHash, u64)],
) -> Result<(), sqlx::Error> {
    for (hash, bytes) in blobs {
        sqlx::query(
            "INSERT INTO vault_blobs (vault_id, hash, bytes) VALUES ($1, $2, $3) \
             ON CONFLICT (vault_id, hash) DO NOTHING",
        )
        .bind(vault)
        .bind(hash.to_string())
        .bind(i64::try_from(*bytes).unwrap_or(i64::MAX))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// The total of `blobs`' sizes, as the database counts them.
pub(super) fn total_bytes(blobs: &[(BlobHash, u64)]) -> i64 {
    blobs.iter().fold(0_i64, |sum, (_, bytes)| {
        sum.saturating_add(i64::try_from(*bytes).unwrap_or(i64::MAX))
    })
}

impl Db {
    /// How many vaults the user owns (as account owner, not deleted; R-3.8.15): the count a
    /// request checks before it creates anything in the vault store, which
    /// [`Db::create_vault`] then checks again under the account's lock.
    ///
    /// # Errors
    /// Database failures.
    pub async fn owned_vault_count(&self, user: &UserId) -> Result<i64, DbError> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM vaults WHERE owner_id = $1 AND deleted_at IS NULL",
        )
        .bind(user.as_str())
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    /// The bytes stored for the vaults the user owns (not deleted; R-3.8.21): what an import
    /// checks as it goes, which [`Db::finish_import`] then checks again under the account's
    /// lock.
    ///
    /// # Errors
    /// Database failures.
    pub async fn storage_used(&self, user: &UserId) -> Result<i64, DbError> {
        let (stored,): (i64,) = sqlx::query_as(OWNED_BYTES)
            .bind(user.as_str())
            .fetch_one(&self.pool)
            .await?;
        Ok(stored)
    }

    /// Records a blob of `bytes` about to be stored in the grant's vault (R-3.8.21), before it
    /// is: refused when it would take the vault's account owner past `limit`. A blob recorded
    /// for the vault already counts nothing and is never refused, so a retried upload passes.
    /// Returns whether it was new.
    ///
    /// # Errors
    /// [`StoreError::QuotaExceeded`]; [`StoreError::NotFound`] when the vault is deleted;
    /// database failures.
    pub async fn record_blob(
        &self,
        grant: &Grant,
        hash: &BlobHash,
        bytes: u64,
        limit: Option<u64>,
    ) -> Result<bool, StoreError> {
        require(grant, &Action::Write)?;
        let vault = grant.vault_id().as_str();
        let size = i64::try_from(bytes).unwrap_or(i64::MAX);
        let mut tx = self.pool.begin().await?;
        let Some(limit) = limit else {
            // No quota: the row alone, written in the transaction's first statement (SQLite
            // refuses to make a read transaction a write one while another writes).
            let added = sqlx::query(
                "INSERT INTO vault_blobs (vault_id, hash, bytes) \
                 SELECT id, $2, $3 FROM vaults WHERE id = $1 AND deleted_at IS NULL \
                 ON CONFLICT (vault_id, hash) DO NOTHING",
            )
            .bind(vault)
            .bind(hash.to_string())
            .bind(size)
            .execute(&mut *tx)
            .await?;
            if added.rows_affected() == 0 && !vault_live(&mut tx, vault).await? {
                return Err(StoreError::NotFound);
            }
            tx.commit().await?;
            return Ok(added.rows_affected() == 1);
        };
        // The vault's lock first (a write, for SQLite as above), as a transfer takes it, so the
        // owner read next cannot change before this commits: an upload racing a transfer counts
        // towards the account that ends up owning the vault, never the one it leaves.
        let locked = sqlx::query(
            "UPDATE vaults SET updated_at = updated_at WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(vault)
        .execute(&mut *tx)
        .await?;
        if locked.rows_affected() == 0 {
            return Err(StoreError::NotFound);
        }
        let (owner,): (String,) = sqlx::query_as("SELECT owner_id FROM vaults WHERE id = $1")
            .bind(vault)
            .fetch_one(&mut *tx)
            .await?;
        let owner = UserId::parse(&owner).ok_or(DbError::Corrupt("user id"))?;
        // Then the owner's (vault, then user, the order of a transfer), before the row is looked
        // at, so two uploads of one blob count it once and racing uploads never pass the quota.
        sqlx::query("UPDATE users SET created_at = created_at WHERE id = $1")
            .bind(owner.as_str())
            .execute(&mut *tx)
            .await?;
        let known: Option<(i64,)> =
            sqlx::query_as("SELECT bytes FROM vault_blobs WHERE vault_id = $1 AND hash = $2")
                .bind(vault)
                .bind(hash.to_string())
                .fetch_optional(&mut *tx)
                .await?;
        if known.is_some() {
            return Ok(false);
        }
        let (stored,): (i64,) = sqlx::query_as(OWNED_BYTES)
            .bind(owner.as_str())
            .fetch_one(&mut *tx)
            .await?;
        Quota::check_storage(Some(limit), stored, size)?;
        insert_blobs(&mut tx, vault, &[(*hash, bytes)]).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Records a blob stored in the grant's vault again, without a check: it was recorded, and
    /// counted, when it was first uploaded ([`Db::record_blob`]).
    ///
    /// # Errors
    /// Database failures.
    pub async fn keep_blob(
        &self,
        grant: &Grant,
        hash: &BlobHash,
        bytes: u64,
    ) -> Result<(), DbError> {
        require(grant, &Action::Write)?;
        let mut tx = self.pool.begin().await?;
        insert_blobs(&mut tx, grant.vault_id().as_str(), &[(*hash, bytes)]).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Records blobs GC found still stored in a vault after it deleted a trashed copy of them
    /// (for the GC job, never for a request).
    ///
    /// # Errors
    /// Database failures.
    pub async fn keep_blobs(
        &self,
        vault: &VaultId,
        blobs: &[(BlobHash, u64)],
    ) -> Result<(), DbError> {
        if blobs.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        insert_blobs(&mut tx, vault.as_str(), blobs).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Takes out the rows of blobs GC deleted for good from a vault (for the GC job, never for a
    /// request).
    ///
    /// # Errors
    /// Database failures.
    pub async fn forget_blobs(&self, vault: &VaultId, hashes: &[BlobHash]) -> Result<(), DbError> {
        if hashes.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await?;
        for hash in hashes {
            sqlx::query("DELETE FROM vault_blobs WHERE vault_id = $1 AND hash = $2")
                .bind(vault.as_str())
                .bind(hash.to_string())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Whether a vault's storage waits to be counted from the store (for the GC job): it was
    /// made before the storage accounting, or a GC pass stopped before its rows matched the store
    /// again ([`Db::mark_uncounted`]).
    ///
    /// # Errors
    /// Database failures.
    pub async fn storage_uncounted(&self, vault: &VaultId) -> Result<bool, DbError> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT vault_id FROM storage_uncounted WHERE vault_id = $1")
                .bind(vault.as_str())
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }

    /// Marks a vault's storage as waiting to be counted from the store (for the GC job, under
    /// its lease, before it deletes anything): until [`Db::counted`], a pass that stops leaves
    /// the vault to be counted again by the next.
    ///
    /// # Errors
    /// Database failures.
    pub async fn mark_uncounted(&self, vault: &VaultId) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO storage_uncounted (vault_id) VALUES ($1) \
             ON CONFLICT (vault_id) DO NOTHING",
        )
        .bind(vault.as_str())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Takes out the mark of [`Db::mark_uncounted`] (for the GC job): the vault's rows match the
    /// store again.
    ///
    /// # Errors
    /// Database failures.
    pub async fn counted(&self, vault: &VaultId) -> Result<(), DbError> {
        sqlx::query("DELETE FROM storage_uncounted WHERE vault_id = $1")
            .bind(vault.as_str())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The blobs recorded for a vault (for the GC job, as it counts the vault from the store).
    ///
    /// # Errors
    /// Database failures; a row that is not a blob hash is corrupt.
    pub async fn recorded_blobs(&self, vault: &VaultId) -> Result<Vec<BlobHash>, DbError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT hash FROM vault_blobs WHERE vault_id = $1")
                .bind(vault.as_str())
                .fetch_all(&self.pool)
                .await?;
        rows.iter()
            .map(|(hash,)| hash.parse().map_err(|_| DbError::Corrupt("blob hash")))
            .collect()
    }

    /// Whether the first account was made (R-3.8.2): after it, sign-up is closed unless open.
    ///
    /// # Errors
    /// Database failures.
    pub async fn first_user_claimed(&self) -> Result<bool, DbError> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT name FROM instance_claims WHERE name = 'first-user'")
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // R-3.8.21: a quota refuses at its limit, never below it, and no quota never refuses.
    #[test]
    fn a_quota_refuses_from_its_limit_on() {
        assert!(Quota::VaultsPerAccount.check(None, i64::MAX).is_ok());
        assert!(Quota::VaultsPerAccount.check(Some(3), 2).is_ok());
        assert!(matches!(
            Quota::MembersPerVault.check(Some(3), 3),
            Err(StoreError::QuotaExceeded {
                quota: Quota::MembersPerVault,
                limit: 3
            })
        ));
        assert!(Quota::MembersPerVault.check(Some(3), 4).is_err());
        assert_eq!(Quota::VaultsPerAccount.as_str(), "vaults_per_account");
        assert_eq!(Quota::MembersPerVault.as_str(), "members_per_vault");
        assert_eq!(Quota::StoragePerAccount.as_str(), "storage_per_account");
    }

    // R-3.8.21: the storage quota is the most bytes stored: filling it exactly passes, a byte
    // more is refused, and its limit goes past what a u32 holds.
    #[test]
    fn the_storage_quota_is_the_most_bytes_stored() {
        let ten_gib: u64 = 10 * 1024 * 1024 * 1024;
        let file: i64 = 10 * 1024 * 1024 * 1024;
        assert!(Quota::check_storage(Some(ten_gib), 0, file).is_ok());
        assert!(matches!(
            Quota::check_storage(Some(ten_gib), 1, file),
            Err(StoreError::QuotaExceeded {
                quota: Quota::StoragePerAccount,
                limit
            }) if limit == ten_gib
        ));
        assert!(Quota::check_storage(None, i64::MAX, i64::MAX).is_ok());
        // An empty file adds nothing, so it passes even at the limit.
        assert!(Quota::check_storage(Some(5), 5, 0).is_ok());
    }

    proptest! {
        // R-3.8.21: refused exactly when the sum passes the limit, with no overflow at the
        // edges of the counts.
        #[test]
        fn storage_is_refused_exactly_past_the_limit(
            limit in 1_u64..=u64::MAX,
            used in 0_i64..=i64::MAX,
            adding in 0_i64..=i64::MAX,
        ) {
            let past = u128::from(used.unsigned_abs()) + u128::from(adding.unsigned_abs())
                > u128::from(limit);
            prop_assert_eq!(Quota::check_storage(Some(limit), used, adding).is_err(), past);
        }

        // The total of a set of sizes never wraps: it saturates.
        #[test]
        fn a_total_never_wraps(sizes in proptest::collection::vec(any::<u64>(), 0..8)) {
            let blobs: Vec<(BlobHash, u64)> =
                sizes.iter().map(|s| (BlobHash::of(&s.to_le_bytes()), *s)).collect();
            let exact: u128 = sizes.iter().map(|s| u128::from(*s)).sum();
            let total = total_bytes(&blobs);
            prop_assert!(total >= 0);
            prop_assert_eq!(u128::from(total.unsigned_abs()), exact.min(i64::MAX.unsigned_abs().into()));
        }
    }
}
