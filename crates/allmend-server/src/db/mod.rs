// SPDX-License-Identifier: AGPL-3.0-or-later
//! The account database (docs/spec/05-server.md "Storage", docs/SPEC.md 3.8): users, vaults,
//! memberships, device and agent tokens, invites, and what replicas share (rate limits, MCP
//! sessions; docs/proposals/app-sync.md §3.18). SQLite or Postgres, through sqlx's `Any` driver
//! and one set of portable migrations (`migrations/`).
//!
//! Isolation (R-3.8.13): every function that reads or changes vault-scoped data takes an
//! [`authz::Grant`](crate::authz::Grant) and uses only the grant's vault id in its queries, and
//! every query on a vault-scoped row filters by that vault id as well as the row's own id. The
//! only vault-scoped reads without a grant are the ones that load the caller's standing for
//! `authz` itself ([`Db::vault_role`], [`Db::agent_subject`]), which are keyed by the caller.

mod admin;
mod agents;
mod devices;
mod imports;
mod invites;
mod limits;
mod local_files;
pub(crate) use limits::full_after_ms;
mod mcp;
mod members;
mod oauth;
mod operator;
mod quotas;
mod users;
mod vaults;

use std::str::FromStr as _;

use sqlx::any::{AnyConnectOptions, AnyPoolOptions};
use sqlx::{Any, AnyPool, Transaction};

pub use agents::{AgentPrincipal, AgentToken, NewAgentToken};
pub use devices::{DeviceSession, DeviceToken, LAST_USED_GRANULARITY};
pub use invites::Invite;
pub use local_files::{LocalLock, LocalRename};
pub use mcp::MCP_SESSION_KEEP_SECS;
pub use members::Member;
pub use oauth::{Code, CodeRefusal, Consent, OAuthClient, TokenPair};
pub use operator::AccountSummary;
pub use quotas::Quota;
pub use users::{SignupError, SignupPolicy, User};
pub use vaults::{DeletedVault, Vault, VaultWithRole};

use crate::authz::{Action, Grant};
use crate::config::{AccountsConfig, ConfigError};

/// The embedded migrations (`crates/allmend-server/migrations`).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Which database engine is behind the pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// A SQLite file.
    Sqlite,
    /// Postgres.
    Postgres,
}

/// A failure of the account database (a real failure, logged at error level where handled).
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// The database refused or failed a query.
    #[error("account database: {0}")]
    Sqlx(#[from] sqlx::Error),
    /// Migrations failed.
    #[error("account database migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// A stored value that the types refuse (a broken invariant).
    #[error("account database holds an invalid {0}")]
    Corrupt(&'static str),
    /// A function was handed a grant for another action (a bug).
    #[error("grant for {got:?} used where {want:?} is required")]
    WrongGrant {
        /// The action the grant was for.
        got: Action,
        /// The action required.
        want: Action,
    },
    /// The config does not name a usable database.
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// The outcome of a write that can be refused for a reason the caller should hear.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The email belongs to another account.
    #[error("email taken")]
    EmailTaken,
    /// The handle belongs to another member of the vault.
    #[error("handle taken")]
    HandleTaken,
    /// The caller already has an active agent token with this name.
    #[error("token name taken")]
    TokenNameTaken,
    /// The row does not exist in this vault (or for this user).
    #[error("not found")]
    NotFound,
    /// The change would leave the vault without an owner (R-2.8).
    #[error("last owner")]
    LastOwner,
    /// The change would leave the server without an operator (R-3.8.23).
    #[error("last operator")]
    LastOperator,
    /// An operator disabling or removing their own account (R-3.8.23): another operator does.
    #[error("own account")]
    OwnAccount,
    /// The user is the vault's account owner, who stays an owner until the vault is
    /// transferred (R-3.8.15).
    #[error("account owner")]
    AccountOwner,
    /// The user a vault is transferred to is a member but not an owner (R-3.8.15).
    #[error("not an owner")]
    NotAnOwner,
    /// The user is already a member of the vault.
    #[error("already a member")]
    AlreadyMember,
    /// An open invite for this address exists already.
    #[error("invite pending")]
    InvitePending,
    /// The authorization code was presented again while it was being exchanged: no token is
    /// issued for it (R-3.11.3).
    #[error("code replayed")]
    CodeReplayed,
    /// A quota of `[hosted]` would be passed (R-3.8.21).
    #[error("quota {} of {limit} reached", quota.as_str())]
    QuotaExceeded {
        /// Which quota.
        quota: Quota,
        /// Its limit (bytes for the storage quota).
        limit: u64,
    },
    /// The caller's role changed since the grant was decided, and no longer allows this.
    #[error("no longer allowed: {0:?}")]
    Denied(crate::authz::Denied),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(e))
    }
}

/// Whether an error is a unique-constraint violation (a conflict, not a failure).
fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

/// Whether an error is a foreign-key violation (a row still refers to the one written).
fn is_foreign_key_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_foreign_key_violation())
}

/// The account database.
#[derive(Clone)]
pub struct Db {
    pool: AnyPool,
    backend: Backend,
    /// The connection URL, kept for listening (Postgres `LISTEN`); it can hold a password, so
    /// `Debug` never shows it.
    url: String,
    /// Postgres only: the connections that hold the vaults' cross-replica write locks
    /// ([`Db::try_local_lock`]), apart from `pool`, so a write holding a lock never waits for a
    /// connection that other lock holders have taken (the write's own work uses `pool`).
    locks: Option<sqlx::PgPool>,
}

/// The most vault write locks one process holds at once (Postgres): a writer past it waits for
/// one to be released, never for the account database's own connections.
const LOCK_CONNECTIONS: u32 = 16;

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db")
            .field("backend", &self.backend)
            .finish_non_exhaustive()
    }
}

/// The channel replicas announce new revisions on (R-3.9.7).
pub const REVS_CHANNEL: &str = "allmend_revs";
/// The channel replicas share live co-editing's presence and relay on (R-3.9.18).
pub const LIVE_CHANNEL: &str = "allmend_live";

impl Db {
    /// Connects to the configured database (a SQLite file is created if missing).
    ///
    /// # Errors
    /// When the config is incomplete or the database cannot be reached.
    pub async fn connect(config: &AccountsConfig) -> Result<Self, DbError> {
        let (url, backend) = match config {
            AccountsConfig::Sqlite { path } => {
                let path = path.to_str().filter(|p| !p.contains(['?', '#'])).ok_or(
                    ConfigError::Invalid(
                        "storage.accounts: the sqlite path must be UTF-8 without '?' or '#'",
                    ),
                )?;
                (format!("sqlite://{path}?mode=rwc"), Backend::Sqlite)
            }
            AccountsConfig::Postgres { url } => (
                AccountsConfig::postgres_url(url.as_deref())?,
                Backend::Postgres,
            ),
        };
        Self::connect_url(&url, backend).await
    }

    /// Connects to a database URL.
    ///
    /// # Errors
    /// When the URL is invalid or the database cannot be reached.
    pub async fn connect_url(url: &str, backend: Backend) -> Result<Self, DbError> {
        sqlx::any::install_default_drivers();
        let options = AnyConnectOptions::from_str(url)?;
        let max = match backend {
            Backend::Sqlite => 4,
            Backend::Postgres => 16,
        };
        let pool = AnyPoolOptions::new()
            .max_connections(max)
            .connect_with(options)
            .await?;
        let locks = match backend {
            Backend::Sqlite => None,
            Backend::Postgres => Some(
                sqlx::postgres::PgPoolOptions::new()
                    .max_connections(LOCK_CONNECTIONS)
                    .min_connections(0)
                    .connect_lazy(url)?,
            ),
        };
        Ok(Self {
            pool,
            backend,
            url: url.to_owned(),
            locks,
        })
    }

    /// Announces a message to every process listening on [`REVS_CHANNEL`] (Postgres only; a
    /// no-op on SQLite, where one process serves).
    ///
    /// # Errors
    /// Database failures.
    pub async fn announce(&self, payload: &str) -> Result<(), DbError> {
        self.notify(REVS_CHANNEL, payload).await
    }

    /// Sends a notification on `channel` (Postgres only; a no-op on SQLite).
    ///
    /// # Errors
    /// Database failures.
    pub async fn notify(&self, channel: &str, payload: &str) -> Result<(), DbError> {
        if self.backend == Backend::Postgres {
            sqlx::query("SELECT pg_notify($1, $2)")
                .bind(channel)
                .bind(payload)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    /// A listener on [`REVS_CHANNEL`] and [`LIVE_CHANNEL`] (Postgres only: `None` on SQLite).
    ///
    /// # Errors
    /// When the listener cannot connect.
    pub async fn listen(&self) -> Result<Option<sqlx::postgres::PgListener>, DbError> {
        if self.backend != Backend::Postgres {
            return Ok(None);
        }
        let mut listener = sqlx::postgres::PgListener::connect(&self.url).await?;
        listener.listen_all([REVS_CHANNEL, LIVE_CHANNEL]).await?;
        Ok(Some(listener))
    }

    /// Applies pending migrations (Postgres: under sqlx's advisory lock, so replicas can start
    /// together).
    ///
    /// # Errors
    /// When a migration fails.
    pub async fn migrate(&self) -> Result<(), DbError> {
        MIGRATOR.run(&self.pool).await?;
        Ok(())
    }

    /// Checks that the database answers (`/readyz`).
    ///
    /// # Errors
    /// When it does not.
    pub async fn ping(&self) -> Result<(), DbError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// The engine behind this pool.
    #[must_use]
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Closes the pool (on shutdown).
    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// The pool, for tests that inspect stored rows.
    #[must_use]
    pub fn pool(&self) -> &AnyPool {
        &self.pool
    }
}

/// Checks that a grant is for the action a function performs.
fn require(grant: &Grant, want: &Action) -> Result<(), DbError> {
    if grant.permits(want) {
        Ok(())
    } else {
        Err(DbError::WrongGrant {
            got: grant.action().clone(),
            want: want.clone(),
        })
    }
}

/// Takes the vault's row lock for the rest of the transaction (SQLite: the write lock; Postgres:
/// the row lock), so membership changes in one vault are serialised and checks such as the
/// last-owner rule cannot race. Returns whether the vault exists and is not deleted.
async fn lock_vault(
    tx: &mut Transaction<'_, Any>,
    vault_id: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    let done =
        sqlx::query("UPDATE vaults SET updated_at = $1 WHERE id = $2 AND deleted_at IS NULL")
            .bind(now)
            .bind(vault_id)
            .execute(&mut **tx)
            .await?;
    Ok(done.rows_affected() == 1)
}

/// Commits a transaction whose one write had to change exactly one row; otherwise the row was not
/// there (in the grant's vault) and nothing is committed.
async fn commit_one(tx: Transaction<'_, Any>, rows_affected: u64) -> Result<(), StoreError> {
    if rows_affected != 1 {
        return Err(StoreError::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

/// Locks the grant's vault, then decides again on the caller's role as it is now
/// ([`Grant::recheck`]).
async fn lock_and_recheck(
    tx: &mut Transaction<'_, Any>,
    grant: &Grant,
    now: i64,
) -> Result<(), StoreError> {
    if !lock_vault(tx, grant.vault_id().as_str(), now).await? {
        return Err(StoreError::NotFound);
    }
    if let Some(user) = grant.user() {
        let role: Option<(String,)> =
            sqlx::query_as("SELECT role FROM memberships WHERE vault_id = $1 AND user_id = $2")
                .bind(grant.vault_id().as_str())
                .bind(user.as_str())
                .fetch_optional(&mut **tx)
                .await?;
        let role = role.map(|(r,)| vaults::role_from_str(&r)).transpose()?;
        grant.recheck(role).map_err(StoreError::Denied)?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    /// Migrations are numbered 0001, 0002, … with no gap or duplicate (sequence-numbered files
    /// are taken at the moment they are created; this catches two branches taking one number).
    #[test]
    fn migrations_are_numbered_contiguously() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
        let mut numbers: Vec<u32> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .map(|name| {
                assert!(
                    std::path::Path::new(&name)
                        .extension()
                        .is_some_and(|e| e == "sql"),
                    "{name}"
                );
                let (n, rest) = name.split_once('_').expect("NNNN_name.sql");
                assert_eq!(n.len(), 4, "{name}");
                assert!(!rest.is_empty(), "{name}");
                n.parse().unwrap()
            })
            .collect();
        numbers.sort_unstable();
        let expected: Vec<u32> = (1..=u32::try_from(numbers.len()).unwrap()).collect();
        assert_eq!(numbers, expected);
        assert_eq!(super::MIGRATOR.iter().count(), numbers.len());
    }
}
