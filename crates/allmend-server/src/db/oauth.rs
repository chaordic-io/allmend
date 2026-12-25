// SPDX-License-Identifier: AGPL-3.0-or-later
//! OAuth records (docs/SPEC.md 3.11): registered clients, consent tickets, authorization codes,
//! and the expiry and rotating refresh token of agent tokens issued through OAuth. Only hashes of
//! codes, tickets and tokens are stored.

use super::{Db, DbError, StoreError};
use crate::authz::AgentRole;
use crate::ids::{AgentTokenId, UserId, VaultId};
use crate::token::{self, Secret, TokenHash, TokenKind};

/// What `oauth_codes.token_id` holds for a code replayed before its first exchange linked a
/// token: no agent token id looks like it, so that exchange's conditional link fails.
const REPLAYED: &str = "replayed";

/// How long after it expired a code is kept at least: a code whose agent token still works is
/// kept for as long as it does, so a replay can still revoke that token (R-3.11.3).
const CODE_GRACE: i64 = 24 * 60 * 60;

/// A registered client (public: no secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthClient {
    /// The `client_id`.
    pub id: String,
    /// Its display name.
    pub name: String,
    /// Its redirect URIs, matched exactly.
    pub redirect_uris: Vec<String>,
    /// When it registered.
    pub created_at: i64,
}

/// A consent page in progress: who signed in, for which request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consent {
    /// The client.
    pub client_id: String,
    /// The signed-in user.
    pub user_id: UserId,
    /// Where the answer goes.
    pub redirect_uri: String,
    /// The client's `state`, echoed back.
    pub state: Option<String>,
    /// The PKCE challenge (S256).
    pub code_challenge: String,
    /// The requested scope.
    pub scope: String,
}

/// An authorization code, redeemed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    /// The client it was issued to.
    pub client_id: String,
    /// The user who consented.
    pub user_id: UserId,
    /// The redirect URI of the authorization request.
    pub redirect_uri: String,
    /// The PKCE challenge.
    pub code_challenge: String,
    /// The consented role.
    pub role: AgentRole,
    /// The consented vaults.
    pub vault_ids: Vec<VaultId>,
}

/// Why a code cannot be redeemed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeRefusal {
    /// Unknown or expired.
    Invalid,
    /// Used before: the token it gave (if any) has been revoked.
    Replayed,
}

/// A freshly issued or rotated OAuth token pair.
#[derive(Debug)]
pub struct TokenPair {
    /// The agent token's id.
    pub token_id: AgentTokenId,
    /// The access token (an agent token).
    pub access: Secret,
    /// The refresh token.
    pub refresh: Secret,
    /// The token's role.
    pub role: AgentRole,
}

impl Db {
    /// Registers a public client.
    ///
    /// # Errors
    /// Database failures.
    pub async fn register_client(
        &self,
        name: &str,
        redirect_uris: &[String],
        now: i64,
    ) -> Result<OAuthClient, DbError> {
        let id = format!("allmend-client-{}", crate::ids::VaultId::random());
        sqlx::query("INSERT INTO oauth_clients (id, name, redirect_uris, created_at) VALUES ($1, $2, $3, $4)")
            .bind(&id)
            .bind(name)
            .bind(redirect_uris.join("\n"))
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(OAuthClient {
            id,
            name: name.to_owned(),
            redirect_uris: redirect_uris.to_vec(),
            created_at: now,
        })
    }

    /// A registered client.
    ///
    /// # Errors
    /// Database failures.
    pub async fn oauth_client(&self, id: &str) -> Result<Option<OAuthClient>, DbError> {
        let row: Option<(String, String, String, i64)> = sqlx::query_as(
            "SELECT id, name, redirect_uris, created_at FROM oauth_clients WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(id, name, uris, created_at)| OAuthClient {
            id,
            name,
            redirect_uris: uris.lines().map(str::to_owned).collect(),
            created_at,
        }))
    }

    /// Opens a consent page for a signed-in user and returns its ticket.
    ///
    /// # Errors
    /// Database failures.
    pub async fn create_consent(
        &self,
        consent: &Consent,
        expires_at: i64,
    ) -> Result<Secret, DbError> {
        let (ticket, hash) = token::generate(TokenKind::OAuthConsent);
        sqlx::query(
            "INSERT INTO oauth_consents (ticket_hash, client_id, user_id, redirect_uri, state, code_challenge, scope, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(hash.to_hex())
        .bind(&consent.client_id)
        .bind(consent.user_id.as_str())
        .bind(&consent.redirect_uri)
        .bind(consent.state.as_deref())
        .bind(&consent.code_challenge)
        .bind(&consent.scope)
        .bind(expires_at)
        .execute(&self.pool)
        .await?;
        Ok(ticket)
    }

    /// Takes a consent ticket (single use): `None` when it is unknown, used or expired.
    ///
    /// # Errors
    /// Database failures.
    pub async fn take_consent(
        &self,
        ticket: &TokenHash,
        now: i64,
    ) -> Result<Option<Consent>, DbError> {
        type Row = (String, String, String, Option<String>, String, String, i64);
        // One statement takes the ticket: of two requests with the same ticket (a double
        // submit), exactly one gets the row back, on either engine. Expired consents are left to
        // `prune_oauth`.
        let row: Option<Row> = sqlx::query_as(
            "DELETE FROM oauth_consents WHERE ticket_hash = $1 \
             RETURNING client_id, user_id, redirect_uri, state, code_challenge, scope, expires_at",
        )
        .bind(ticket.to_hex())
        .fetch_optional(&self.pool)
        .await?;
        let Some((client_id, user_id, redirect_uri, state, code_challenge, scope, expires_at)) =
            row
        else {
            return Ok(None);
        };
        if expires_at <= now {
            return Ok(None);
        }
        Ok(Some(Consent {
            client_id,
            user_id: UserId::parse(&user_id).ok_or(DbError::Corrupt("user id"))?,
            redirect_uri,
            state,
            code_challenge,
            scope,
        }))
    }

    /// Issues an authorization code for a consent.
    ///
    /// # Errors
    /// Database failures.
    pub async fn create_code(&self, code: &Code, expires_at: i64) -> Result<Secret, DbError> {
        let (secret, hash) = token::generate(TokenKind::OAuthCode);
        let vaults: Vec<&str> = code.vault_ids.iter().map(VaultId::as_str).collect();
        sqlx::query(
            "INSERT INTO oauth_codes (code_hash, client_id, user_id, redirect_uri, code_challenge, role, vault_ids, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(hash.to_hex())
        .bind(&code.client_id)
        .bind(code.user_id.as_str())
        .bind(&code.redirect_uri)
        .bind(&code.code_challenge)
        .bind(code.role.as_str())
        .bind(vaults.join(" "))
        .bind(expires_at)
        .execute(&self.pool)
        .await?;
        Ok(secret)
    }

    /// Redeems a code (once). A second redemption revokes the token the first one gave.
    ///
    /// # Errors
    /// The refusal; database failures.
    pub async fn redeem_code(
        &self,
        hash: &TokenHash,
        now: i64,
    ) -> Result<Result<Code, CodeRefusal>, DbError> {
        type Row = (
            String,
            String,
            String,
            String,
            String,
            String,
            i64,
            Option<i64>,
            Option<String>,
        );
        let row: Option<Row> = sqlx::query_as(
            "SELECT client_id, user_id, redirect_uri, code_challenge, role, vault_ids, expires_at, used_at, token_id \
             FROM oauth_codes WHERE code_hash = $1",
        )
        .bind(hash.to_hex())
        .fetch_optional(&self.pool)
        .await?;
        let Some((
            client_id,
            user_id,
            redirect_uri,
            code_challenge,
            role,
            vaults,
            expires_at,
            used_at,
            token_id,
        )) = row
        else {
            return Ok(Err(CodeRefusal::Invalid));
        };
        if used_at.is_some() {
            self.revoke_replayed(&hash.to_hex(), token_id, now).await?;
            return Ok(Err(CodeRefusal::Replayed));
        }
        if expires_at <= now {
            return Ok(Err(CodeRefusal::Invalid));
        }
        let claimed = sqlx::query(
            "UPDATE oauth_codes SET used_at = $1 WHERE code_hash = $2 AND used_at IS NULL",
        )
        .bind(now)
        .bind(hash.to_hex())
        .execute(&self.pool)
        .await?;
        if claimed.rows_affected() != 1 {
            // Claimed by a concurrent exchange: the code was used twice (R-3.11.3).
            self.revoke_replayed(&hash.to_hex(), None, now).await?;
            return Ok(Err(CodeRefusal::Replayed));
        }
        let vault_ids = vaults
            .split(' ')
            .filter(|v| !v.is_empty())
            .map(|v| VaultId::parse(v).ok_or(DbError::Corrupt("vault id")))
            .collect::<Result<_, _>>()?;
        Ok(Ok(Code {
            client_id,
            user_id: UserId::parse(&user_id).ok_or(DbError::Corrupt("user id"))?,
            redirect_uri,
            code_challenge,
            role: AgentRole::parse(&role).ok_or(DbError::Corrupt("agent role"))?,
            vault_ids,
        }))
    }

    /// A used code presented again (R-3.11.3): revokes the token it gave; when its first
    /// exchange is still running (no token linked yet), marks the code so that exchange can
    /// never link, and so never issue, one.
    async fn revoke_replayed(
        &self,
        code_hash: &str,
        mut token_id: Option<String>,
        now: i64,
    ) -> Result<(), DbError> {
        if token_id.is_none() {
            let marked = sqlx::query(
                "UPDATE oauth_codes SET token_id = $1 WHERE code_hash = $2 AND token_id IS NULL",
            )
            .bind(REPLAYED)
            .bind(code_hash)
            .execute(&self.pool)
            .await?;
            if marked.rows_affected() == 1 {
                return Ok(());
            }
            // The first exchange linked its token just now: revoke that.
            token_id = sqlx::query_scalar("SELECT token_id FROM oauth_codes WHERE code_hash = $1")
                .bind(code_hash)
                .fetch_optional(&self.pool)
                .await?
                .flatten();
        }
        if let Some(token_id) = token_id.filter(|t| t != REPLAYED) {
            sqlx::query(
                "UPDATE agent_tokens SET revoked_at = $1 WHERE id = $2 AND revoked_at IS NULL",
            )
            .bind(now)
            .bind(token_id)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// Rotates a refresh token: a new access token and refresh token replace the old ones on the
    /// same agent token. A refresh token used a second time revokes the agent token (reuse
    /// detection, OAuth 2.1 §4.3.1).
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when the refresh token is unknown, expired, revoked, reused or
    /// another client's, or its creator's account is disabled (R-3.8.23); database failures.
    pub async fn rotate_refresh(
        &self,
        presented: &TokenHash,
        client_id: &str,
        now: i64,
    ) -> Result<TokenPair, StoreError> {
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT id, role FROM agent_tokens WHERE refresh_hash = $1 AND oauth_client_id = $2 AND revoked_at IS NULL \
             AND refresh_expires_at > $3 \
             AND EXISTS (SELECT 1 FROM users u WHERE u.id = agent_tokens.created_by AND u.disabled_at IS NULL)",
        )
        .bind(presented.to_hex())
        .bind(client_id)
        .bind(now)
        .fetch_optional(&self.pool)
        .await?;
        let Some((id, role)) = row else {
            // Any refresh token the agent token retired, however long ago, is reuse.
            sqlx::query(
                "UPDATE agent_tokens SET revoked_at = $1 WHERE revoked_at IS NULL \
                 AND id IN (SELECT token_id FROM oauth_refresh_retired WHERE hash = $2)",
            )
            .bind(now)
            .bind(presented.to_hex())
            .execute(&self.pool)
            .await?;
            return Err(StoreError::NotFound);
        };
        let (access, access_hash) = token::generate(TokenKind::Agent);
        let (refresh, refresh_hash) = token::generate(TokenKind::OAuthRefresh);
        let mut tx = self.pool.begin().await?;
        let done = sqlx::query(
            "UPDATE agent_tokens SET token_hash = $1, refresh_hash = $2, expires_at = $4, \
             refresh_expires_at = $5 WHERE id = $6 AND refresh_hash = $3",
        )
        .bind(access_hash.to_hex())
        .bind(refresh_hash.to_hex())
        .bind(presented.to_hex())
        .bind(now + crate::oauth::ACCESS_TTL)
        .bind(now + crate::oauth::REFRESH_TTL)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() != 1 {
            // Rotated concurrently by another request with the same refresh token: it was used
            // twice, which revokes the grant (R-3.11.6).
            drop(tx);
            sqlx::query(
                "UPDATE agent_tokens SET revoked_at = $1 WHERE id = $2 AND revoked_at IS NULL",
            )
            .bind(now)
            .bind(&id)
            .execute(&self.pool)
            .await?;
            return Err(StoreError::NotFound);
        }
        sqlx::query("INSERT INTO oauth_refresh_retired (hash, token_id) VALUES ($1, $2)")
            .bind(presented.to_hex())
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(TokenPair {
            token_id: AgentTokenId::parse(&id).ok_or(DbError::Corrupt("agent token id"))?,
            access,
            refresh,
            role: AgentRole::parse(&role).ok_or(DbError::Corrupt("agent role"))?,
        })
    }

    /// Revokes the OAuth-issued agent tokens whose refresh token has expired, so they can never
    /// be used again (R-3.11.6): they leave the token listings and free their names. Only the
    /// user's own when `created_by` is given (before an exchange chooses a name), every user's
    /// otherwise (the GC pass). Returns the number of tokens revoked.
    ///
    /// # Errors
    /// Database failures.
    pub async fn revoke_ended_oauth_tokens(
        &self,
        created_by: Option<&UserId>,
        now: i64,
    ) -> Result<u64, DbError> {
        let done = sqlx::query(
            "UPDATE agent_tokens SET revoked_at = $1 WHERE revoked_at IS NULL \
             AND oauth_client_id IS NOT NULL AND refresh_expires_at <= $1 \
             AND ($2 IS NULL OR created_by = $2)",
        )
        .bind(now)
        .bind(created_by.map(UserId::as_str))
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected())
    }

    /// Deletes the OAuth rows that can no longer matter (R-3.11.6), after revoking the OAuth
    /// tokens whose refresh token has expired ([`Db::revoke_ended_oauth_tokens`]): retired refresh hashes and
    /// used or expired codes of agent tokens that are revoked or whose refresh token expired
    /// (reuse of them can revoke nothing more), codes never exchanged a day after they
    /// expired, expired consent pages, and clients with no token, code or consent a refresh
    /// lifetime after they registered. Returns the number of rows deleted.
    ///
    /// # Errors
    /// Database failures.
    pub async fn prune_oauth(&self, now: i64) -> Result<u64, DbError> {
        self.revoke_ended_oauth_tokens(None, now).await?;
        let mut tx = self.pool.begin().await?;
        let mut deleted = 0;
        deleted += sqlx::query(
            "DELETE FROM oauth_refresh_retired WHERE token_id IN \
             (SELECT id FROM agent_tokens WHERE revoked_at IS NOT NULL OR refresh_expires_at <= $1)",
        )
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        deleted += sqlx::query(
            "DELETE FROM oauth_codes WHERE expires_at <= $2 AND (token_id IS NULL OR token_id = $3 OR token_id IN \
             (SELECT id FROM agent_tokens WHERE revoked_at IS NOT NULL OR refresh_expires_at <= $1))",
        )
        .bind(now)
        .bind(now - CODE_GRACE)
        .bind(REPLAYED)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        deleted += sqlx::query("DELETE FROM oauth_consents WHERE expires_at <= $1")
            .bind(now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        deleted += sqlx::query(
            "DELETE FROM oauth_clients WHERE created_at <= $1 \
             AND NOT EXISTS (SELECT 1 FROM agent_tokens t WHERE t.oauth_client_id = oauth_clients.id) \
             AND NOT EXISTS (SELECT 1 FROM oauth_codes c WHERE c.client_id = oauth_clients.id) \
             AND NOT EXISTS (SELECT 1 FROM oauth_consents s WHERE s.client_id = oauth_clients.id)",
        )
        .bind(now - crate::oauth::REFRESH_TTL)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(deleted)
    }
}
