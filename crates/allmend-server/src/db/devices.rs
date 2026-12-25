// SPDX-License-Identifier: AGPL-3.0-or-later
//! Device tokens: one per signed-in client (R-3.8.4, R-3.8.6).

use super::users::{User, user_from_row};
use super::{Db, DbError};
use crate::ids::{DeviceTokenId, UserId};
use crate::token::{self, Secret, TokenHash, TokenKind};

/// How often `last_used_at` is written at most, in seconds (not on every request).
pub const LAST_USED_GRANULARITY: i64 = 300;

/// A device token as listed in settings (never its secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceToken {
    /// The token's id.
    pub id: DeviceTokenId,
    /// The device's name, as the client gave it at login.
    pub name: String,
    /// When it was issued.
    pub created_at: i64,
    /// When it was last used (to the nearest few minutes).
    pub last_used_at: Option<i64>,
}

/// The caller behind a valid device token.
#[derive(Debug, Clone)]
pub struct DeviceSession {
    /// The signed-in user.
    pub user: User,
    /// The device token used.
    pub device_id: DeviceTokenId,
}

fn device_from_row(
    id: &str,
    name: String,
    created_at: i64,
    last_used_at: Option<i64>,
) -> Result<DeviceToken, DbError> {
    Ok(DeviceToken {
        id: DeviceTokenId::parse(id).ok_or(DbError::Corrupt("device token id"))?,
        name,
        created_at,
        last_used_at,
    })
}

impl Db {
    /// Issues a device token for a user. The secret is returned once and only its hash is stored.
    ///
    /// # Errors
    /// Database failures.
    pub async fn issue_device_token(
        &self,
        user_id: &UserId,
        name: &str,
        now: i64,
    ) -> Result<(Secret, DeviceToken), DbError> {
        let (secret, hash) = token::generate(TokenKind::Device);
        let id = DeviceTokenId::random();
        sqlx::query(
            "INSERT INTO device_tokens (id, user_id, name, token_hash, created_at, last_used_at) \
             VALUES ($1, $2, $3, $4, $5, $5)",
        )
        .bind(id.as_str())
        .bind(user_id.as_str())
        .bind(name)
        .bind(hash.to_hex())
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok((
            secret,
            DeviceToken {
                id,
                name: name.to_owned(),
                created_at: now,
                last_used_at: Some(now),
            },
        ))
    }

    /// The session behind a presented device token, or `None` if it is unknown or revoked, or
    /// its account is disabled (R-3.8.23).
    ///
    /// # Errors
    /// Database failures.
    pub async fn authenticate_device(
        &self,
        hash: &TokenHash,
        now: i64,
    ) -> Result<Option<DeviceSession>, DbError> {
        let row: Option<(String, String, Option<i64>, String, String, i64)> = sqlx::query_as(
            "SELECT d.id, d.token_hash, d.last_used_at, u.id, u.email, u.created_at \
             FROM device_tokens d JOIN users u ON u.id = d.user_id \
             WHERE d.token_hash = $1 AND d.revoked_at IS NULL AND u.disabled_at IS NULL",
        )
        .bind(hash.to_hex())
        .fetch_optional(&self.pool)
        .await?;
        let Some((device_id, stored, last_used, user_id, email, created_at)) = row else {
            return Ok(None);
        };
        if !hash.matches_hex(&stored) {
            return Ok(None);
        }
        if last_used.is_none_or(|t| now - t >= LAST_USED_GRANULARITY) {
            sqlx::query("UPDATE device_tokens SET last_used_at = $1 WHERE id = $2")
                .bind(now)
                .bind(&device_id)
                .execute(&self.pool)
                .await?;
        }
        Ok(Some(DeviceSession {
            user: user_from_row(&user_id, &email, created_at)?,
            device_id: DeviceTokenId::parse(&device_id)
                .ok_or(DbError::Corrupt("device token id"))?,
        }))
    }

    /// The user's active device tokens, newest first.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_devices(&self, user_id: &UserId) -> Result<Vec<DeviceToken>, DbError> {
        let rows: Vec<(String, String, i64, Option<i64>)> = sqlx::query_as(
            "SELECT id, name, created_at, last_used_at FROM device_tokens \
             WHERE user_id = $1 AND revoked_at IS NULL ORDER BY created_at DESC, id",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(id, name, created, used)| device_from_row(&id, name, created, used))
            .collect()
    }

    /// Revokes one of the user's own device tokens. Returns `false` if the user has no such
    /// active token (another user's token is never touched).
    ///
    /// # Errors
    /// Database failures.
    pub async fn revoke_device(
        &self,
        user_id: &UserId,
        device_id: &DeviceTokenId,
        now: i64,
    ) -> Result<bool, DbError> {
        let done = sqlx::query(
            "UPDATE device_tokens SET revoked_at = $1 WHERE id = $2 AND user_id = $3 AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(device_id.as_str())
        .bind(user_id.as_str())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }
}
