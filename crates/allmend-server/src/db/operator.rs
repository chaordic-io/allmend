// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the operator's Server page reads (R-3.8.23), and who an imported change's ids are on this
//! server (R-3.8.24).

use sqlx::{Any, AnyConnection, Transaction};

use super::users::{User, user_from_row};
use super::{Db, DbError, StoreError};
use crate::ids::{DeviceTokenId, UserId};

/// An account as the operator's Server page lists it (R-3.8.23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSummary {
    /// Whether it is one of the server's operators.
    pub operator: bool,
    /// Whether an operator disabled it.
    pub disabled: bool,
    /// The account.
    pub user: User,
    /// The vaults it owns as account owner, not deleted (R-3.8.15).
    pub vaults_owned: i64,
    /// Its active device tokens.
    pub devices: i64,
    /// When one of its devices was last used, if ever.
    pub last_used_at: Option<i64>,
}

/// An account's row as [`Db::list_accounts`] reads it: id, email, created, disabled, vaults owned,
/// devices, last used.
type AccountRow = (String, String, i64, Option<i64>, i64, i64, Option<i64>);

impl Db {
    /// Whether this account is one of the server's operators (R-3.8.23): one stored, or the
    /// first account while none is.
    ///
    /// # Errors
    /// Database failures.
    pub async fn is_operator(&self, id: &UserId) -> Result<bool, DbError> {
        let mut conn = self.pool.acquire().await?;
        Ok(operators(&mut conn).await?.iter().any(|o| o == id.as_str()))
    }

    /// Every account, oldest first, with what the Server page shows of it (R-3.8.23).
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_accounts(&self) -> Result<Vec<AccountSummary>, DbError> {
        let mut conn = self.pool.acquire().await?;
        let operators = operators(&mut conn).await?;
        let rows: Vec<AccountRow> = sqlx::query_as(
            "SELECT u.id, u.email, u.created_at, u.disabled_at, \
               (SELECT COUNT(*) FROM vaults v WHERE v.owner_id = u.id AND v.deleted_at IS NULL), \
               (SELECT COUNT(*) FROM device_tokens d WHERE d.user_id = u.id AND d.revoked_at IS NULL), \
               (SELECT MAX(d.last_used_at) FROM device_tokens d WHERE d.user_id = u.id) \
             FROM users u ORDER BY u.created_at, u.id",
        )
        .fetch_all(&mut *conn)
        .await?;
        rows.into_iter()
            .map(|(id, email, created, disabled, vaults, devices, used)| {
                Ok(AccountSummary {
                    operator: operators.contains(&id),
                    disabled: disabled.is_some(),
                    user: user_from_row(&id, &email, created)?,
                    vaults_owned: vaults,
                    devices,
                    last_used_at: used,
                })
            })
            .collect()
    }

    /// `by`, an operator, makes `user` one too (R-3.8.23); one already is stays one. While no
    /// operator is stored, the first account is stored with it, so it stays one.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when `by` is not an operator or `user` is no account here;
    /// database failures.
    pub async fn make_operator(
        &self,
        by: &UserId,
        user: &UserId,
        now: i64,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let operators = locked_operators(&mut tx, now).await?;
        if !operators.iter().any(|o| o == by.as_str()) || !exists(&mut tx, user).await? {
            return Err(StoreError::NotFound);
        }
        for id in operators.iter().map(String::as_str).chain([user.as_str()]) {
            sqlx::query(
                "INSERT INTO operators (user_id, since) VALUES ($1, $2) \
                 ON CONFLICT (user_id) DO NOTHING",
            )
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// `user` stops being an operator (R-3.8.23); the last one able to sign in can't, so a
    /// server always has one (a disabled operator counts for nothing here).
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when `user` is not an operator; [`StoreError::LastOperator`];
    /// database failures.
    pub async fn stop_being_operator(&self, user: &UserId, now: i64) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        let operators = locked_operators(&mut tx, now).await?;
        if !operators.iter().any(|o| o == user.as_str()) {
            return Err(StoreError::NotFound);
        }
        if !other_enabled_operator(&mut tx, &operators, user).await? {
            return Err(StoreError::LastOperator);
        }
        // More than one: they are all stored, the first account's fallback is not in play.
        sqlx::query("DELETE FROM operators WHERE user_id = $1")
            .bind(user.as_str())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Whether an account with this id exists on this server.
    ///
    /// # Errors
    /// Database failures.
    pub async fn user_exists(&self, id: &UserId) -> Result<bool, DbError> {
        let row: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE id = $1")
            .bind(id.as_str())
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    /// The account a device token of this server was issued to, revoked or not; `None` when no
    /// device token has this id.
    ///
    /// # Errors
    /// Database failures.
    pub async fn device_owner(&self, id: &DeviceTokenId) -> Result<Option<UserId>, DbError> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT user_id FROM device_tokens WHERE id = $1")
                .bind(id.as_str())
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(id,)| UserId::parse(&id).ok_or(DbError::Corrupt("user id")))
            .transpose()
    }
}

/// The server's operators (R-3.8.23): the ones stored, or the first account (R-3.8.2: the oldest
/// by creation, then by id) while none is; empty before any account exists.
pub(super) async fn operators(conn: &mut AnyConnection) -> Result<Vec<String>, sqlx::Error> {
    let stored: Vec<(String,)> = sqlx::query_as("SELECT user_id FROM operators ORDER BY user_id")
        .fetch_all(&mut *conn)
        .await?;
    if !stored.is_empty() {
        return Ok(stored.into_iter().map(|(id,)| id).collect());
    }
    let first: Option<(String,)> =
        sqlx::query_as("SELECT id FROM users ORDER BY created_at, id LIMIT 1")
            .fetch_optional(&mut *conn)
            .await?;
    Ok(first.into_iter().map(|(id,)| id).collect())
}

/// Locks the server's settings row for the rest of the transaction (SQLite: the write lock;
/// Postgres: the row lock), so changes of the operators are serialised and the last-operator
/// rule can't race; then the operators as they are now.
pub(super) async fn locked_operators(
    tx: &mut Transaction<'_, Any>,
    now: i64,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query("UPDATE server_settings SET operators_changed_at = $1 WHERE id = 1")
        .bind(now)
        .execute(&mut **tx)
        .await?;
    operators(tx).await
}

pub(super) async fn exists(
    tx: &mut Transaction<'_, Any>,
    user: &UserId,
) -> Result<bool, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE id = $1")
        .bind(user.as_str())
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.is_some())
}

/// Whether an operator other than `user` can still sign in (not disabled): without one, `user`
/// is the last operator (R-3.8.23).
async fn other_enabled_operator(
    tx: &mut Transaction<'_, Any>,
    operators: &[String],
    user: &UserId,
) -> Result<bool, sqlx::Error> {
    for id in operators.iter().filter(|o| o.as_str() != user.as_str()) {
        if enabled_id(tx, id).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether this account exists and an operator hasn't disabled it (R-3.8.23).
pub(super) async fn enabled(
    tx: &mut Transaction<'_, Any>,
    user: &UserId,
) -> Result<bool, sqlx::Error> {
    enabled_id(tx, user.as_str()).await
}

async fn enabled_id(tx: &mut Transaction<'_, Any>, id: &str) -> Result<bool, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT id FROM users WHERE id = $1 AND disabled_at IS NULL")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(row.is_some())
}
