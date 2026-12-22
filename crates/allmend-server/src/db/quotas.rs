// SPDX-License-Identifier: AGPL-3.0-or-later
//! Quotas per account (R-3.8.21): counted inside the transaction that would pass them, under the
//! lock that serialises every write they count, so requests racing each other never pass one
//! together.

use sqlx::{Any, Transaction};

use super::{Db, DbError, StoreError};
use crate::ids::UserId;

/// Which quota a refusal is about (`[hosted]`, R-3.8.21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quota {
    /// The vaults an account owns.
    VaultsPerAccount,
    /// The members of a vault, its open invites counted as members.
    MembersPerVault,
}

impl Quota {
    /// The config key and the API's name of the quota.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VaultsPerAccount => "vaults_per_account",
            Self::MembersPerVault => "members_per_vault",
        }
    }

    /// Refuses with [`StoreError::QuotaExceeded`] when `count` has reached `limit` (none: no
    /// limit).
    ///
    /// # Errors
    /// The refusal.
    pub fn check(self, limit: Option<u32>, count: i64) -> Result<(), StoreError> {
        match limit {
            Some(limit) if count >= i64::from(limit) => {
                Err(StoreError::QuotaExceeded { quota: self, limit })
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
    }
}
