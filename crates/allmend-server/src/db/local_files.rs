// SPDX-License-Identifier: AGPL-3.0-or-later
//! The files under `.allmend/local/` of the server's copy of each vault (R-3.13.2, R-3.13.9):
//! the history of remote MCP writes and the sessions' caches, in the account database so every
//! replica reads and writes the same ones, as the processes of one computer share a folder.
//! Every change is one statement, or a conditional one (compare-and-swap), so replicas racing on
//! a file never lose an append or a swap.

use super::{Backend, Db, DbError, is_unique_violation};
use crate::ids::VaultId;

/// How a local rename ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalRename {
    /// Moved.
    Done,
    /// No file at the source.
    NotFound,
    /// A file at the target already.
    Exists,
}

/// The system's clock in unix milliseconds: the order history versions were written in.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

impl Db {
    /// A local file's bytes.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_read(
        &self,
        vault: &VaultId,
        path: &str,
    ) -> Result<Option<Vec<u8>>, DbError> {
        let row: Option<(Vec<u8>,)> =
            sqlx::query_as("SELECT data FROM vault_local_files WHERE vault_id = $1 AND path = $2")
                .bind(vault.as_str())
                .bind(path)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(d,)| d))
    }

    /// A local file's bytes from `offset` on (none past its end), without reading the rest:
    /// history reads only what was appended since it last looked.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_read_from(
        &self,
        vault: &VaultId,
        path: &str,
        offset: u64,
    ) -> Result<Option<Vec<u8>>, DbError> {
        let Ok(start) = i32::try_from(offset.saturating_add(1)) else {
            // Past what a local file grows to; read it whole and cut.
            return Ok(self.local_read(vault, path).await?.map(|d| {
                d.get(usize::try_from(offset).unwrap_or(usize::MAX)..)
                    .unwrap_or_default()
                    .to_vec()
            }));
        };
        let row: Option<(Vec<u8>,)> = sqlx::query_as(
            "SELECT SUBSTR(data, CAST($3 AS INTEGER)) FROM vault_local_files \
             WHERE vault_id = $1 AND path = $2",
        )
        .bind(vault.as_str())
        .bind(path)
        .bind(start)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(d,)| d))
    }

    /// A local file's length.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_len(&self, vault: &VaultId, path: &str) -> Result<Option<u64>, DbError> {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT CAST(LENGTH(data) AS BIGINT) FROM vault_local_files \
             WHERE vault_id = $1 AND path = $2",
        )
        .bind(vault.as_str())
        .bind(path)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(n,)| u64::try_from(n).unwrap_or(0)))
    }

    /// Writes a local file whole.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_write(
        &self,
        vault: &VaultId,
        path: &str,
        data: &[u8],
    ) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO vault_local_files (vault_id, path, data, written_ms) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (vault_id, path) \
             DO UPDATE SET data = excluded.data, written_ms = excluded.written_ms",
        )
        .bind(vault.as_str())
        .bind(path)
        .bind(data)
        .bind(now_ms())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Appends to a local file (made if missing), in one statement: appends racing from other
    /// replicas all land, one after another.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_append(
        &self,
        vault: &VaultId,
        path: &str,
        data: &[u8],
    ) -> Result<(), DbError> {
        // SQLite's `||` makes text of its operands, byte for byte; the cast takes the bytes back.
        let sql = match self.backend {
            Backend::Postgres => {
                "INSERT INTO vault_local_files (vault_id, path, data, written_ms) \
                 VALUES ($1, $2, $3, $4) ON CONFLICT (vault_id, path) \
                 DO UPDATE SET data = vault_local_files.data || excluded.data, \
                 written_ms = excluded.written_ms"
            }
            Backend::Sqlite => {
                "INSERT INTO vault_local_files (vault_id, path, data, written_ms) \
                 VALUES ($1, $2, $3, $4) ON CONFLICT (vault_id, path) \
                 DO UPDATE SET data = CAST(vault_local_files.data || excluded.data AS BLOB), \
                 written_ms = excluded.written_ms"
            }
        };
        sqlx::query(sql)
            .bind(vault.as_str())
            .bind(path)
            .bind(data)
            .bind(now_ms())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Moves a local file, never over another.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_rename(
        &self,
        vault: &VaultId,
        from: &str,
        to: &str,
    ) -> Result<LocalRename, DbError> {
        let moved =
            sqlx::query("UPDATE vault_local_files SET path = $3 WHERE vault_id = $1 AND path = $2")
                .bind(vault.as_str())
                .bind(from)
                .bind(to)
                .execute(&self.pool)
                .await;
        match moved {
            Ok(done) if done.rows_affected() == 1 => Ok(LocalRename::Done),
            Ok(_) => Ok(LocalRename::NotFound),
            Err(e) if is_unique_violation(&e) => Ok(LocalRename::Exists),
            Err(e) => Err(e.into()),
        }
    }

    /// Removes a local file; whether there was one.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_remove(&self, vault: &VaultId, path: &str) -> Result<bool, DbError> {
        Ok(
            sqlx::query("DELETE FROM vault_local_files WHERE vault_id = $1 AND path = $2")
                .bind(vault.as_str())
                .bind(path)
                .execute(&self.pool)
                .await?
                .rows_affected()
                == 1,
        )
    }

    /// Replaces a local file's `current` content (`None`: no file) with `new` (`None`: removes
    /// it), only if it still is `current`; whether it was.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_swap(
        &self,
        vault: &VaultId,
        path: &str,
        current: Option<&[u8]>,
        new: Option<&[u8]>,
    ) -> Result<bool, DbError> {
        let (v, now) = (vault.as_str(), now_ms());
        let done =
            match (current, new) {
                (None, None) => return Ok(self.local_len(vault, path).await?.is_none()),
                (None, Some(new)) => {
                    sqlx::query(
                        "INSERT INTO vault_local_files (vault_id, path, data, written_ms) \
                     VALUES ($1, $2, $3, $4) ON CONFLICT (vault_id, path) DO NOTHING",
                    )
                    .bind(v)
                    .bind(path)
                    .bind(new)
                    .bind(now)
                    .execute(&self.pool)
                    .await?
                }
                (Some(current), Some(new)) => {
                    sqlx::query(
                        "UPDATE vault_local_files SET data = $3, written_ms = $4 \
                     WHERE vault_id = $1 AND path = $2 AND data = $5",
                    )
                    .bind(v)
                    .bind(path)
                    .bind(new)
                    .bind(now)
                    .bind(current)
                    .execute(&self.pool)
                    .await?
                }
                (Some(current), None) => sqlx::query(
                    "DELETE FROM vault_local_files WHERE vault_id = $1 AND path = $2 AND data = $3",
                )
                .bind(v)
                .bind(path)
                .bind(current)
                .execute(&self.pool)
                .await?,
            };
        Ok(done.rows_affected() == 1)
    }

    /// Drops the oldest local files under the folder `prefix` (ending in `/`) of `vault` until
    /// they hold at most `max` bytes, the newest always kept. Returns how many were dropped.
    ///
    /// # Errors
    /// Database failures.
    pub async fn local_bound(
        &self,
        vault: &VaultId,
        prefix: &str,
        max: u64,
    ) -> Result<u64, DbError> {
        let prefix_len = i32::try_from(prefix.len()).unwrap_or(i32::MAX);
        let (total,): (Option<i64>,) = sqlx::query_as(
            "SELECT CAST(SUM(LENGTH(data)) AS BIGINT) FROM vault_local_files \
             WHERE vault_id = $1 AND SUBSTR(path, 1, CAST($3 AS INTEGER)) = $2",
        )
        .bind(vault.as_str())
        .bind(prefix)
        .bind(prefix_len)
        .fetch_one(&self.pool)
        .await?;
        let mut total = u64::try_from(total.unwrap_or(0)).unwrap_or(0);
        if total <= max {
            return Ok(0);
        }
        let files: Vec<(String, i64)> = sqlx::query_as(
            "SELECT path, CAST(LENGTH(data) AS BIGINT) FROM vault_local_files \
             WHERE vault_id = $1 AND SUBSTR(path, 1, CAST($3 AS INTEGER)) = $2 \
             ORDER BY written_ms, path",
        )
        .bind(vault.as_str())
        .bind(prefix)
        .bind(prefix_len)
        .fetch_all(&self.pool)
        .await?;
        let mut dropped = 0;
        let keep_newest = files.len().saturating_sub(1);
        for (path, len) in files.into_iter().take(keep_newest) {
            if total <= max {
                break;
            }
            if self.local_remove(vault, &path).await? {
                dropped += 1;
            }
            total = total.saturating_sub(u64::try_from(len).unwrap_or(0));
        }
        Ok(dropped)
    }

    /// Takes the cross-replica write lock `key` of a vault's local files if it is free
    /// (Postgres: a session advisory lock on a connection of the lock pool, apart from the
    /// account database's own; `None` while another holds it). SQLite, which one process
    /// serves, has none: `Ok(None)` always.
    ///
    /// # Errors
    /// Database failures.
    pub async fn try_local_lock(&self, key: i64) -> Result<Option<LocalLock>, DbError> {
        let Some(locks) = &self.locks else {
            return Ok(None);
        };
        let mut conn = locks.acquire().await?;
        let (taken,): (bool,) = sqlx::query_as("SELECT pg_try_advisory_lock($1)")
            .bind(key)
            .fetch_one(&mut *conn)
            .await?;
        Ok(taken.then_some(LocalLock {
            conn: Some(conn),
            key,
        }))
    }
}

/// A vault's cross-replica write lock, held by its connection ([`Db::try_local_lock`]).
/// [`LocalLock::release`] releases it; dropped without that (a panic in the write it guards),
/// its connection is closed, never returned to the pool still holding the lock: Postgres
/// releases a session's locks when the session ends.
#[derive(Debug)]
pub struct LocalLock {
    conn: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    key: i64,
}

impl LocalLock {
    /// Releases the lock. A connection whose release failed is closed, never returned to the
    /// pool still holding the lock.
    pub async fn release(mut self) {
        let Some(mut conn) = self.conn.take() else {
            return;
        };
        let released = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(self.key)
            .execute(&mut *conn)
            .await;
        if let Err(e) = released {
            tracing::warn!(error = %e, "releasing a vault's local lock failed; closing its connection");
            let _ = conn.close().await;
        }
    }
}

impl Drop for LocalLock {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            // Out of the pool, then dropped: its socket closes and the session's locks go
            // with it.
            drop(conn.detach());
        }
    }
}
