// SPDX-License-Identifier: AGPL-3.0-or-later
//! Imports under way (R-3.8.24): an import makes its store vault before its account record, so
//! this row stands for the store vault until the record exists. It is touched while the import
//! makes progress; one left untouched (an import stopped by a restart or a dropped request) lets
//! GC purge the store vault it stood for.

use super::{Db, DbError};
use crate::ids::VaultId;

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

    /// Marks the import as still making progress; `false` when its row is gone (GC took it as
    /// stopped, and purges or purged its store vault), so the import must not go on.
    ///
    /// # Errors
    /// Database failures.
    pub async fn touch_import(&self, id: &VaultId, now: i64) -> Result<bool, DbError> {
        let done = sqlx::query("UPDATE imports SET touched_at = $1 WHERE vault_id = $2")
            .bind(now)
            .bind(id.as_str())
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Ends the import's row: `true` when it was there, so the store vault is the import's to
    /// keep; `false` when GC took it first.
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

    /// Takes a stopped import's row, if it is still untouched since `cutoff`: `true` when this
    /// caller took it and so purges its store vault (another replica's GC, or the import itself
    /// coming back to life, then finds it gone).
    ///
    /// # Errors
    /// Database failures.
    pub async fn take_stale_import(&self, id: &VaultId, cutoff: i64) -> Result<bool, DbError> {
        let done = sqlx::query("DELETE FROM imports WHERE vault_id = $1 AND touched_at < $2")
            .bind(id.as_str())
            .bind(cutoff)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected() == 1)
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
