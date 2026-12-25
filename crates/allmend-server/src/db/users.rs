// SPDX-License-Identifier: AGPL-3.0-or-later
//! Users and sign-up (R-3.8.1, R-3.8.2).

use super::{Db, DbError, StoreError, is_unique_violation};
use crate::email::Email;
use crate::ids::UserId;

/// An account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// The account's id.
    pub id: UserId,
    /// Its normalised email address.
    pub email: Email,
    /// When it was created (unix seconds).
    pub created_at: i64,
}

pub(super) fn user_from_row(id: &str, email: &str, created_at: i64) -> Result<User, DbError> {
    Ok(User {
        id: UserId::parse(id).ok_or(DbError::Corrupt("user id"))?,
        email: Email::parse(email).map_err(|_| DbError::Corrupt("email"))?,
        created_at,
    })
}

/// Whether sign-up is open to anyone, or only to the first account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignupPolicy {
    /// Only while the server has no account yet.
    FirstUserOnly,
    /// Anyone.
    Open,
}

/// Why a sign-up was refused.
#[derive(Debug, thiserror::Error)]
pub enum SignupError {
    /// Sign-up is closed (the first account exists and sign-up is not open).
    #[error("sign-up closed")]
    Closed,
    /// The email or the database refused it.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<sqlx::Error> for SignupError {
    fn from(e: sqlx::Error) -> Self {
        Self::Store(e.into())
    }
}

impl Db {
    /// Creates an account. The first account claims the instance in the same transaction, so two
    /// simultaneous first sign-ups cannot both succeed under [`SignupPolicy::FirstUserOnly`], and
    /// is stored as the server's operator.
    ///
    /// # Errors
    /// [`SignupError::Closed`]; [`StoreError::EmailTaken`]; database failures.
    pub async fn sign_up(
        &self,
        email: &Email,
        password_hash: &str,
        policy: SignupPolicy,
        now: i64,
    ) -> Result<User, SignupError> {
        let mut tx = self.pool.begin().await?;
        let claimed = sqlx::query(
            "INSERT INTO instance_claims (name, claimed_at) VALUES ('first-user', $1) ON CONFLICT (name) DO NOTHING",
        )
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if !claimed && policy == SignupPolicy::FirstUserOnly {
            return Err(SignupError::Closed);
        }
        let id = UserId::random();
        let inserted = sqlx::query(
            "INSERT INTO users (id, email, password_hash, created_at) VALUES ($1, $2, $3, $4)",
        )
        .bind(id.as_str())
        .bind(email.as_str())
        .bind(password_hash)
        .bind(now)
        .execute(&mut *tx)
        .await;
        match inserted {
            Ok(_) => {}
            Err(e) if is_unique_violation(&e) => return Err(StoreError::EmailTaken.into()),
            Err(e) => return Err(e.into()),
        }
        // The first account is stored as the server's operator with its sign-up (R-3.8.23), so
        // the role never moves to an account made in the same second whose id sorts lower.
        if claimed {
            sqlx::query("INSERT INTO operators (user_id, since) VALUES ($1, $2)")
                .bind(id.as_str())
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(User {
            id,
            email: email.clone(),
            created_at: now,
        })
    }

    /// The account with this email and its password hash.
    ///
    /// # Errors
    /// Database failures.
    pub async fn user_by_email(&self, email: &Email) -> Result<Option<(User, String)>, DbError> {
        self.user_with_hash(
            email,
            "SELECT id, email, password_hash, created_at FROM users WHERE email = $1",
        )
        .await
    }

    /// The account with this email and its password hash, for signing in: `None` for one an
    /// operator disabled (R-3.8.23), as for no account.
    ///
    /// # Errors
    /// Database failures.
    pub async fn sign_in_account(&self, email: &Email) -> Result<Option<(User, String)>, DbError> {
        self.user_with_hash(
            email,
            "SELECT id, email, password_hash, created_at FROM users \
             WHERE email = $1 AND disabled_at IS NULL",
        )
        .await
    }

    async fn user_with_hash(
        &self,
        email: &Email,
        query: &'static str,
    ) -> Result<Option<(User, String)>, DbError> {
        let row: Option<(String, String, String, i64)> = sqlx::query_as(query)
            .bind(email.as_str())
            .fetch_optional(&self.pool)
            .await?;
        row.map(|(id, email, hash, created_at)| Ok((user_from_row(&id, &email, created_at)?, hash)))
            .transpose()
    }
}
