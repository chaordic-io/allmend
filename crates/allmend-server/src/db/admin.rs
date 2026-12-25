// SPDX-License-Identifier: AGPL-3.0-or-later
//! What an operator manages on the Server page besides the operators (R-3.8.23): who may sign
//! up, and disabling and removing accounts. Every change takes the server's settings row first
//! ([`locked_operators`]), so it is serialised with the changes of the operators and the
//! last-operator rule can't race.

use sqlx::{Any, Transaction};

use super::operator::{enabled, exists, locked_operators};
use super::{Db, DbError, StoreError, is_foreign_key_violation};
use crate::config::SignupMode;
use crate::ids::UserId;

/// The sign-up mode as stored (`server_settings.signup_mode`).
fn stored_mode(mode: SignupMode) -> &'static str {
    match mode {
        SignupMode::Open => "open",
        SignupMode::FirstUser => "first-user",
    }
}

/// Under the settings lock: `by` is checked to be an operator who can sign in, and `user` to be
/// another account here. An operator disables or removes others, never their own
/// ([`StoreError::OwnAccount`]), so the operator acting stays one who can sign in: the last such
/// operator is never disabled or removed, and a server always has one.
async fn checked_other(
    tx: &mut Transaction<'_, Any>,
    by: &UserId,
    user: &UserId,
    now: i64,
) -> Result<(), StoreError> {
    checked(tx, by, user, now).await?;
    if by == user {
        return Err(StoreError::OwnAccount);
    }
    Ok(())
}

/// Under the settings lock: `by` is checked to be an operator who can sign in (not disabled
/// meanwhile), and `user` to be an account here.
async fn checked(
    tx: &mut Transaction<'_, Any>,
    by: &UserId,
    user: &UserId,
    now: i64,
) -> Result<(), StoreError> {
    let operators = locked_operators(tx, now).await?;
    if !operators.iter().any(|o| o == by.as_str())
        || !enabled(tx, by).await?
        || !exists(tx, user).await?
    {
        return Err(StoreError::NotFound);
    }
    Ok(())
}

impl Db {
    /// The sign-up mode an operator set (R-3.8.23), which wins over the config file's; `None`
    /// when none is set.
    ///
    /// # Errors
    /// Database failures; [`DbError::Corrupt`] for a mode this server doesn't know.
    pub async fn stored_signup_mode(&self) -> Result<Option<SignupMode>, DbError> {
        let row: Option<(Option<String>,)> =
            sqlx::query_as("SELECT signup_mode FROM server_settings WHERE id = 1")
                .fetch_optional(&self.pool)
                .await?;
        match row.and_then(|(mode,)| mode).as_deref() {
            None => Ok(None),
            Some("open") => Ok(Some(SignupMode::Open)),
            Some("first-user") => Ok(Some(SignupMode::FirstUser)),
            Some(_) => Err(DbError::Corrupt("signup mode")),
        }
    }

    /// `by`, an operator, sets who may sign up (R-3.8.23); `None` goes back to the config
    /// file's mode.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when `by` is not an operator; database failures.
    pub async fn set_signup_mode(
        &self,
        by: &UserId,
        mode: Option<SignupMode>,
        now: i64,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        checked(&mut tx, by, by, now).await?;
        sqlx::query("UPDATE server_settings SET signup_mode = $1 WHERE id = 1")
            .bind(mode.map(stored_mode))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// `by`, an operator, disables `user` (R-3.8.23), or enables it again: while disabled it
    /// can't sign in and its device tokens, sessions and agent tokens are refused; nothing of it
    /// is removed. Disabling one that is disabled, or enabling one that isn't, changes nothing.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when `by` is not an operator or `user` is no account here;
    /// [`StoreError::OwnAccount`] for `by`'s own; database failures.
    pub async fn set_account_disabled(
        &self,
        by: &UserId,
        user: &UserId,
        disabled: bool,
        now: i64,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        checked_other(&mut tx, by, user, now).await?;
        if disabled {
            sqlx::query("UPDATE users SET disabled_at = $1 WHERE id = $2 AND disabled_at IS NULL")
                .bind(now)
                .bind(user.as_str())
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("UPDATE users SET disabled_at = NULL WHERE id = $1")
                .bind(user.as_str())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// `by`, an operator, removes `user` (R-3.8.23): its device tokens and sessions, its agent
    /// tokens, its vault memberships, the invites it sent and its operator role go; history keeps
    /// naming it as it wrote. Its deleted vaults waiting for their purge can no longer be
    /// restored: they are purged by the next GC pass, held by `by` until then.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when `by` is not an operator or `user` is no account here;
    /// [`StoreError::OwnAccount`] for `by`'s own; [`StoreError::AccountOwner`] while it is the account owner of a vault (R-3.8.15);
    /// database failures.
    pub async fn remove_account(
        &self,
        by: &UserId,
        user: &UserId,
        now: i64,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        checked_other(&mut tx, by, user, now).await?;
        // The vaults it is a member of are written first, as every membership change does, so
        // this one is serialised with theirs: a transfer to it or a restore of its own vault (both
        // lock the vault's row) has committed before the account-owner count below reads.
        sqlx::query(
            "UPDATE vaults SET updated_at = $1 \
             WHERE id IN (SELECT vault_id FROM memberships WHERE user_id = $2)",
        )
        .bind(now)
        .bind(user.as_str())
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE vaults SET owner_id = $1, purge_started_at = COALESCE(purge_started_at, $2) \
             WHERE owner_id = $3 AND deleted_at IS NOT NULL",
        )
        .bind(by.as_str())
        .bind(now)
        .bind(user.as_str())
        .execute(&mut *tx)
        .await?;
        let (owned,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM vaults WHERE owner_id = $1 AND deleted_at IS NULL",
        )
        .bind(user.as_str())
        .fetch_one(&mut *tx)
        .await?;
        if owned > 0 {
            return Err(StoreError::AccountOwner);
        }
        // The rows that refer to it go first, also where the database does not cascade.
        for delete in [
            "DELETE FROM oauth_refresh_retired \
             WHERE token_id IN (SELECT id FROM agent_tokens WHERE created_by = $1)",
            "DELETE FROM mcp_models \
             WHERE token_id IN (SELECT id FROM agent_tokens WHERE created_by = $1)",
            "DELETE FROM agent_token_vaults \
             WHERE token_id IN (SELECT id FROM agent_tokens WHERE created_by = $1)",
            "DELETE FROM agent_tokens WHERE created_by = $1",
            "DELETE FROM device_tokens WHERE user_id = $1",
            "DELETE FROM oauth_consents WHERE user_id = $1",
            "DELETE FROM oauth_codes WHERE user_id = $1",
            "DELETE FROM memberships WHERE user_id = $1",
            "DELETE FROM invites WHERE created_by = $1",
            "UPDATE invites SET accepted_by = NULL WHERE accepted_by = $1",
            "DELETE FROM operators WHERE user_id = $1",
        ] {
            sqlx::query(delete)
                .bind(user.as_str())
                .execute(&mut *tx)
                .await?;
        }
        // A vault it created meanwhile (creating one takes no lock the count above waits on)
        // still names it as its account owner: the account stays, as for any vault it owns.
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user.as_str())
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                if is_foreign_key_violation(&e) {
                    StoreError::AccountOwner
                } else {
                    e.into()
                }
            })?;
        tx.commit().await?;
        Ok(())
    }
}
