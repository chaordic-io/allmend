// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the operator's Server page reads (R-3.8.23), and who an imported change's ids are on this
//! server (R-3.8.24).

use super::users::{User, user_from_row};
use super::{Db, DbError};
use crate::ids::{DeviceTokenId, UserId};

/// An account as the operator's Server page lists it (R-3.8.23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSummary {
    /// The account.
    pub user: User,
    /// The vaults it owns as account owner, not deleted (R-3.8.15).
    pub vaults_owned: i64,
    /// Its active device tokens.
    pub devices: i64,
    /// When one of its devices was last used, if ever.
    pub last_used_at: Option<i64>,
}

impl Db {
    /// The operator: the server's first account (R-3.8.2, R-3.8.23), the oldest by creation
    /// time, then by id; `None` before any account exists.
    ///
    /// # Errors
    /// Database failures.
    pub async fn operator_id(&self) -> Result<Option<UserId>, DbError> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT id FROM users ORDER BY created_at, id LIMIT 1")
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(id,)| UserId::parse(&id).ok_or(DbError::Corrupt("user id")))
            .transpose()
    }

    /// Every account, oldest first, with what the Server page shows of it (R-3.8.23).
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_accounts(&self) -> Result<Vec<AccountSummary>, DbError> {
        let rows: Vec<(String, String, i64, i64, i64, Option<i64>)> = sqlx::query_as(
            "SELECT u.id, u.email, u.created_at, \
               (SELECT COUNT(*) FROM vaults v WHERE v.owner_id = u.id AND v.deleted_at IS NULL), \
               (SELECT COUNT(*) FROM device_tokens d WHERE d.user_id = u.id AND d.revoked_at IS NULL), \
               (SELECT MAX(d.last_used_at) FROM device_tokens d WHERE d.user_id = u.id) \
             FROM users u ORDER BY u.created_at, u.id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(id, email, created, vaults, devices, used)| {
                Ok(AccountSummary {
                    user: user_from_row(&id, &email, created)?,
                    vaults_owned: vaults,
                    devices,
                    last_used_at: used,
                })
            })
            .collect()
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
