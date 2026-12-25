// SPDX-License-Identifier: AGPL-3.0-or-later
//! Imports under way (R-3.8.24): an import makes its store vault before its account record, so
//! this row stands for the store vault until the record exists. It is touched while the import
//! makes progress; one left untouched (an import stopped by a restart or a dropped request) lets
//! GC purge the store vault it stood for. GC claims the row first ([`CLAIMED`]) and deletes it
//! only once the store vault is purged, so a purge that fails is tried again on the next pass.

use super::vaults::{Vault, insert_vault};
use super::{Db, DbError, StoreError};
use crate::handle::Handle;
use crate::ids::{UserId, VaultId};

/// The `touched_at` of a row GC has claimed: its store vault is being purged, and the import it
/// stood for must not go on. Older than any cutoff, so a claim whose purge failed is listed again.
const CLAIMED: i64 = i64::MIN;

impl Db {
    /// Records an import into the store vault `id`, before the store vault is made.
    ///
    /// # Errors
    /// Database failures.
    pub async fn begin_import(&self, id: &VaultId, now: i64) -> Result<(), DbError> {
        sqlx::query("INSERT INTO imports (vault_id, touched_at) VALUES ($1, $2)")
            .bind(id.as_str())
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Marks the import as still making progress; `false` when GC has claimed its row (as
    /// stopped, and purges or purged its store vault), so the import must not go on.
    ///
    /// # Errors
    /// Database failures.
    pub async fn touch_import(&self, id: &VaultId, now: i64) -> Result<bool, DbError> {
        let done = sqlx::query(
            "UPDATE imports SET touched_at = $1 WHERE vault_id = $2 AND touched_at <> $3",
        )
        .bind(now)
        .bind(id.as_str())
        .bind(CLAIMED)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Ends a refused import's row once the import has purged its store vault itself: `true`
    /// when it was there.
    ///
    /// # Errors
    /// Database failures.
    pub async fn end_import(&self, id: &VaultId) -> Result<bool, DbError> {
        let done = sqlx::query("DELETE FROM imports WHERE vault_id = $1")
            .bind(id.as_str())
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Ends a finished import: deletes its row, creates the vault's account record
    /// ([`Db::create_vault`]) and records the `blobs` it stored (hash and size, R-3.8.21) in one
    /// transaction, refused when the vault or its bytes would pass the owner's `quotas`. `None`,
    /// with nothing changed, when GC has claimed the row first (its store vault is being
    /// purged); a failure leaves the row, so GC purges the store vault once it is stale.
    ///
    /// # Errors
    /// [`StoreError::QuotaExceeded`]; database failures.
    #[allow(clippy::too_many_arguments)] // one transaction's inputs; a struct would only rename them
    pub async fn finish_import(
        &self,
        id: &VaultId,
        owner: &UserId,
        name: &str,
        handle: &Handle,
        blobs: &[(vault_store::BlobHash, u64)],
        quotas: crate::config::HostedConfig,
        now: i64,
    ) -> Result<Option<Vault>, StoreError> {
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query("DELETE FROM imports WHERE vault_id = $1 AND touched_at <> $2")
            .bind(id.as_str())
            .bind(CLAIMED)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() != 1 {
            return Ok(None);
        }
        let vault = insert_vault(
            &mut tx,
            id,
            owner,
            name,
            handle,
            quotas.vaults_per_account,
            now,
        )
        .await?;
        let bytes = super::quotas::total_bytes(blobs);
        super::quotas::storage_left(&mut tx, owner, quotas.storage_per_account, bytes).await?;
        super::quotas::insert_blobs(&mut tx, id.as_str(), blobs).await?;
        tx.commit().await?;
        Ok(Some(vault))
    }

    /// The imports last touched before `cutoff`: stopped part-way.
    ///
    /// # Errors
    /// Database failures.
    pub async fn stale_imports(&self, cutoff: i64) -> Result<Vec<VaultId>, DbError> {
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT vault_id FROM imports WHERE touched_at < $1 ORDER BY vault_id")
                .bind(cutoff)
                .fetch_all(&self.pool)
                .await?;
        rows.iter()
            .map(|(id,)| VaultId::parse(id).ok_or(DbError::Corrupt("vault id")))
            .collect()
    }

    /// Claims a stopped import's row, if it is still untouched since `cutoff` or claimed by an
    /// earlier pass whose purge failed: `true` when the caller is to purge its store vault (the
    /// import itself, coming back to life, then finds it claimed and stops). The row stays until
    /// [`Db::finish_stale_import`], so a purge that fails is tried again on the next pass.
    ///
    /// # Errors
    /// Database failures.
    pub async fn take_stale_import(&self, id: &VaultId, cutoff: i64) -> Result<bool, DbError> {
        let done = sqlx::query(
            "UPDATE imports SET touched_at = $1 WHERE vault_id = $2 AND touched_at < $3",
        )
        .bind(CLAIMED)
        .bind(id.as_str())
        .bind(cutoff)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Deletes a claimed import's row once its store vault is purged.
    ///
    /// # Errors
    /// Database failures.
    pub async fn finish_stale_import(&self, id: &VaultId) -> Result<(), DbError> {
        sqlx::query("DELETE FROM imports WHERE vault_id = $1 AND touched_at = $2")
            .bind(id.as_str())
            .bind(CLAIMED)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Whether the account database has a record of vault `id`, deleted or not.
    ///
    /// # Errors
    /// Database failures.
    pub async fn vault_recorded(&self, id: &VaultId) -> Result<bool, DbError> {
        let row: Option<(String,)> = sqlx::query_as("SELECT id FROM vaults WHERE id = $1")
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }
}
