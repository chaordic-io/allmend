// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent tokens (R-2.4, R-2.6, R-3.8.7): named, a role, scoped to one or more vaults.

use std::collections::BTreeMap;

use super::{Db, DbError, StoreError, commit_one, is_unique_violation, lock_and_recheck, require};
use crate::authz::{Action, AgentRole, Grant, Subject};
use crate::ids::{AgentTokenId, UserId, VaultId};
use crate::token::{self, Secret, TokenHash, TokenKind};

/// An agent token as listed (never its secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToken {
    /// The token's id.
    pub id: AgentTokenId,
    /// Its name (the actor in history: `agent:<name>`).
    pub name: String,
    /// Its role.
    pub role: AgentRole,
    /// Who created it.
    pub created_by: UserId,
    /// When.
    pub created_at: i64,
    /// When it was last used (to the nearest few minutes).
    pub last_used_at: Option<i64>,
    /// The vaults of its scope that the listing may show.
    pub vault_ids: Vec<VaultId>,
}

/// What a new agent token is.
#[derive(Debug, Clone, Copy)]
pub struct NewAgentToken<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its role.
    pub role: AgentRole,
    /// The user creating it.
    pub created_by: &'a UserId,
}

/// The caller behind a valid agent token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPrincipal {
    /// The token's id.
    pub id: AgentTokenId,
    /// Its name.
    pub name: String,
    /// Its role.
    pub role: AgentRole,
    /// Who created it.
    pub created_by: UserId,
    /// Its whole scope.
    pub vault_ids: Vec<VaultId>,
}

type TokenRow = (String, String, String, String, i64, Option<i64>);
/// A token row followed by its stored hash.
type HashedTokenRow = (String, String, String, String, i64, Option<i64>, String);

fn token_from_row(
    (id, name, role, created_by, created_at, last_used_at): TokenRow,
) -> Result<AgentToken, DbError> {
    Ok(AgentToken {
        id: AgentTokenId::parse(&id).ok_or(DbError::Corrupt("agent token id"))?,
        name,
        role: AgentRole::parse(&role).ok_or(DbError::Corrupt("agent role"))?,
        created_by: UserId::parse(&created_by).ok_or(DbError::Corrupt("user id"))?,
        created_at,
        last_used_at,
        vault_ids: Vec::new(),
    })
}

fn vault_id(s: &str) -> Result<VaultId, DbError> {
    VaultId::parse(s).ok_or(DbError::Corrupt("vault id"))
}

impl Db {
    /// Creates an agent token scoped to the grants' vaults. There must be one
    /// [`Action::CreateAgentToken`] grant per vault of the scope, each for the token's role.
    ///
    /// # Errors
    /// [`StoreError::TokenNameTaken`]; [`StoreError::NotFound`] if a vault was deleted meanwhile;
    /// database failures.
    pub async fn create_agent_token(
        &self,
        grants: &[Grant],
        new: NewAgentToken<'_>,
        now: i64,
    ) -> Result<(Secret, AgentToken), StoreError> {
        let (secret, token, _) = self.insert_agent_token(grants, new, None, now).await?;
        Ok((secret, token))
    }

    /// [`Db::create_agent_token`] for an OAuth grant, in the same transaction as everything that
    /// makes it an OAuth token: its expiry, its refresh token, its client, and the link from the
    /// code it was exchanged for (so a replayed code finds and revokes it). A failure leaves no
    /// token behind. Returns the access token, the token and the refresh token.
    ///
    /// # Errors
    /// As [`Db::create_agent_token`], and [`StoreError::CodeReplayed`] when the code was
    /// presented again meanwhile.
    pub async fn create_oauth_token(
        &self,
        grants: &[Grant],
        new: NewAgentToken<'_>,
        client_id: &str,
        code: &TokenHash,
        now: i64,
    ) -> Result<(Secret, AgentToken, Secret), StoreError> {
        let (secret, token, refresh) = self
            .insert_agent_token(grants, new, Some((client_id, code)), now)
            .await?;
        let refresh = refresh.ok_or(DbError::Corrupt("oauth refresh token"))?;
        Ok((secret, token, refresh))
    }

    async fn insert_agent_token(
        &self,
        grants: &[Grant],
        new: NewAgentToken<'_>,
        oauth: Option<(&str, &TokenHash)>,
        now: i64,
    ) -> Result<(Secret, AgentToken, Option<Secret>), StoreError> {
        let want = Action::CreateAgentToken(new.role);
        for grant in grants {
            if grant.action() != &want {
                return Err(DbError::WrongGrant {
                    got: grant.action().clone(),
                    want,
                }
                .into());
            }
        }
        let mut vault_ids: Vec<VaultId> = grants.iter().map(|g| g.vault_id().clone()).collect();
        vault_ids.sort();
        vault_ids.dedup();
        if vault_ids.is_empty() {
            return Err(StoreError::NotFound);
        }
        let (secret, hash) = token::generate(TokenKind::Agent);
        let id = AgentTokenId::random();
        let mut tx = self.pool.begin().await?;
        // In vault-id order, so two transactions never wait on each other's locks.
        let mut ordered: Vec<&Grant> = grants.iter().collect();
        ordered.sort_by(|a, b| a.vault_id().cmp(b.vault_id()));
        ordered.dedup_by(|a, b| a.vault_id() == b.vault_id());
        for grant in ordered {
            lock_and_recheck(&mut tx, grant, now).await?;
        }
        let inserted = sqlx::query(
            "INSERT INTO agent_tokens (id, name, role, token_hash, created_by, created_at) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id.as_str())
        .bind(new.name)
        .bind(new.role.as_str())
        .bind(hash.to_hex())
        .bind(new.created_by.as_str())
        .bind(now)
        .execute(&mut *tx)
        .await;
        match inserted {
            Ok(_) => {}
            Err(e) if is_unique_violation(&e) => return Err(StoreError::TokenNameTaken),
            Err(e) => return Err(e.into()),
        }
        for v in &vault_ids {
            sqlx::query("INSERT INTO agent_token_vaults (token_id, vault_id) VALUES ($1, $2)")
                .bind(id.as_str())
                .bind(v.as_str())
                .execute(&mut *tx)
                .await?;
        }
        let refresh = match oauth {
            None => None,
            Some((client_id, code)) => {
                let (refresh, refresh_hash) = token::generate(TokenKind::OAuthRefresh);
                sqlx::query(
                    "UPDATE agent_tokens SET expires_at = $1, oauth_client_id = $2, refresh_hash = $3, refresh_expires_at = $4 WHERE id = $5",
                )
                .bind(now + crate::oauth::ACCESS_TTL)
                .bind(client_id)
                .bind(refresh_hash.to_hex())
                .bind(now + crate::oauth::REFRESH_TTL)
                .bind(id.as_str())
                .execute(&mut *tx)
                .await?;
                // Linked only if no replay marked the code meanwhile; otherwise the whole token
                // is rolled back, so a replayed code never leaves a usable token (R-3.11.3).
                let linked = sqlx::query(
                    "UPDATE oauth_codes SET token_id = $1 WHERE code_hash = $2 AND token_id IS NULL",
                )
                .bind(id.as_str())
                .bind(code.to_hex())
                .execute(&mut *tx)
                .await?;
                if linked.rows_affected() != 1 {
                    tx.rollback().await?;
                    return Err(StoreError::CodeReplayed);
                }
                Some(refresh)
            }
        };
        tx.commit().await?;
        let token = AgentToken {
            id,
            name: new.name.to_owned(),
            role: new.role,
            created_by: new.created_by.clone(),
            created_at: now,
            last_used_at: None,
            vault_ids,
        };
        Ok((secret, token, refresh))
    }

    /// The user's own active agent tokens, with the vaults of their scope that still exist.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_own_agent_tokens(
        &self,
        user_id: &UserId,
    ) -> Result<Vec<AgentToken>, DbError> {
        let rows: Vec<TokenRow> = sqlx::query_as(
            "SELECT id, name, role, created_by, created_at, last_used_at FROM agent_tokens \
             WHERE created_by = $1 AND revoked_at IS NULL ORDER BY name, id",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await?;
        let scopes: Vec<(String, String)> = sqlx::query_as(
            "SELECT s.token_id, s.vault_id FROM agent_token_vaults s \
             JOIN agent_tokens t ON t.id = s.token_id JOIN vaults v ON v.id = s.vault_id \
             WHERE t.created_by = $1 AND t.revoked_at IS NULL AND v.deleted_at IS NULL ORDER BY s.vault_id",
        )
        .bind(user_id.as_str())
        .fetch_all(&self.pool)
        .await?;
        let mut by_token: BTreeMap<String, Vec<VaultId>> = BTreeMap::new();
        for (token_id, v) in scopes {
            by_token.entry(token_id).or_default().push(vault_id(&v)?);
        }
        rows.into_iter()
            .map(|row| {
                let mut token = token_from_row(row)?;
                token.vault_ids = by_token.remove(token.id.as_str()).unwrap_or_default();
                Ok(token)
            })
            .collect()
    }

    /// The active agent tokens whose scope includes the grant's vault. Each lists only that vault
    /// in `vault_ids`, so the listing never reveals other vaults.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list_vault_agent_tokens(&self, grant: &Grant) -> Result<Vec<AgentToken>, DbError> {
        require(grant, &Action::ListAgentTokens)?;
        let rows: Vec<TokenRow> = sqlx::query_as(
            "SELECT t.id, t.name, t.role, t.created_by, t.created_at, t.last_used_at \
             FROM agent_tokens t JOIN agent_token_vaults s ON s.token_id = t.id \
             WHERE s.vault_id = $1 AND t.revoked_at IS NULL ORDER BY t.name, t.id",
        )
        .bind(grant.vault_id().as_str())
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|row| {
                let mut token = token_from_row(row)?;
                token.vault_ids = vec![grant.vault_id().clone()];
                Ok(token)
            })
            .collect()
    }

    /// Who created an active agent token and its scope (the input to `authz` for revoking it).
    ///
    /// # Errors
    /// Database failures.
    pub async fn agent_token_facts(
        &self,
        id: &AgentTokenId,
    ) -> Result<Option<(UserId, Vec<VaultId>)>, DbError> {
        let creator: Option<(String,)> = sqlx::query_as(
            "SELECT created_by FROM agent_tokens WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(id.as_str())
        .fetch_optional(&self.pool)
        .await?;
        let Some((creator,)) = creator else {
            return Ok(None);
        };
        let scope: Vec<(String,)> =
            sqlx::query_as("SELECT vault_id FROM agent_token_vaults WHERE token_id = $1")
                .bind(id.as_str())
                .fetch_all(&self.pool)
                .await?;
        let scope = scope
            .iter()
            .map(|(v,)| vault_id(v))
            .collect::<Result<_, _>>()?;
        Ok(Some((
            UserId::parse(&creator).ok_or(DbError::Corrupt("user id"))?,
            scope,
        )))
    }

    /// Revokes an agent token whose scope includes the grant's vault and whose creator is the one
    /// the grant names.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] when there is no such active token; database failures.
    pub async fn revoke_agent_token(
        &self,
        grant: &Grant,
        id: &AgentTokenId,
        now: i64,
    ) -> Result<(), StoreError> {
        let Action::RevokeAgentToken { created_by } = grant.action() else {
            let want = Action::RevokeAgentToken {
                created_by: UserId::random(),
            };
            return Err(DbError::WrongGrant {
                got: grant.action().clone(),
                want,
            }
            .into());
        };
        let mut tx = self.pool.begin().await?;
        lock_and_recheck(&mut tx, grant, now).await?;
        let done = sqlx::query(
            "UPDATE agent_tokens SET revoked_at = $1 WHERE id = $2 AND created_by = $3 AND revoked_at IS NULL \
             AND EXISTS (SELECT 1 FROM agent_token_vaults s WHERE s.token_id = $2 AND s.vault_id = $4)",
        )
        .bind(now)
        .bind(id.as_str())
        .bind(created_by.as_str())
        .bind(grant.vault_id().as_str())
        .execute(&mut *tx)
        .await?;
        commit_one(tx, done.rows_affected()).await
    }

    /// The agent behind a presented agent token, or `None` if it is unknown, revoked or expired
    /// (OAuth-issued tokens expire, R-3.11.6), or its creator's account is disabled (R-3.8.23).
    ///
    /// # Errors
    /// Database failures.
    pub async fn authenticate_agent(
        &self,
        hash: &TokenHash,
        now: i64,
    ) -> Result<Option<AgentPrincipal>, DbError> {
        let row: Option<HashedTokenRow> = sqlx::query_as(
            "SELECT id, name, role, created_by, created_at, last_used_at, token_hash FROM agent_tokens \
             WHERE token_hash = $1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > $2) \
             AND EXISTS (SELECT 1 FROM users u WHERE u.id = agent_tokens.created_by AND u.disabled_at IS NULL)",
        )
        .bind(hash.to_hex())
        .bind(now)
        .fetch_optional(&self.pool)
        .await?;
        let Some((id, name, role, created_by, _created_at, last_used, stored)) = row else {
            return Ok(None);
        };
        if !hash.matches_hex(&stored) {
            return Ok(None);
        }
        if last_used.is_none_or(|t| now - t >= super::devices::LAST_USED_GRANULARITY) {
            sqlx::query("UPDATE agent_tokens SET last_used_at = $1 WHERE id = $2")
                .bind(now)
                .bind(&id)
                .execute(&self.pool)
                .await?;
        }
        self.principal(&id, name, &role, &created_by)
            .await
            .map(Some)
    }

    /// The principal of an active agent token from its row: the one place its scope is read
    /// and its fields parsed, for the first authentication and every re-check alike.
    async fn principal(
        &self,
        id: &str,
        name: String,
        role: &str,
        created_by: &str,
    ) -> Result<AgentPrincipal, DbError> {
        let scope: Vec<(String,)> = sqlx::query_as(
            "SELECT vault_id FROM agent_token_vaults WHERE token_id = $1 ORDER BY vault_id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        Ok(AgentPrincipal {
            id: AgentTokenId::parse(id).ok_or(DbError::Corrupt("agent token id"))?,
            name,
            role: AgentRole::parse(role).ok_or(DbError::Corrupt("agent role"))?,
            created_by: UserId::parse(created_by).ok_or(DbError::Corrupt("user id"))?,
            vault_ids: scope
                .iter()
                .map(|(v,)| vault_id(v))
                .collect::<Result<_, _>>()?,
        })
    }

    /// The agent token with this id, if it is still active (not revoked, not expired, its
    /// creator's account not disabled): for
    /// re-checking a long-lived caller (remote MCP) before each write.
    ///
    /// # Errors
    /// Database failures.
    pub async fn agent_by_id(
        &self,
        id: &AgentTokenId,
        now: i64,
    ) -> Result<Option<AgentPrincipal>, DbError> {
        let row: Option<(String, String, String)> = sqlx::query_as(
            "SELECT name, role, created_by FROM agent_tokens \
             WHERE id = $1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > $2) \
             AND EXISTS (SELECT 1 FROM users u WHERE u.id = agent_tokens.created_by AND u.disabled_at IS NULL)",
        )
        .bind(id.as_str())
        .bind(now)
        .fetch_optional(&self.pool)
        .await?;
        let Some((name, role, created_by)) = row else {
            return Ok(None);
        };
        self.principal(id.as_str(), name, &role, &created_by)
            .await
            .map(Some)
    }

    /// The agent's standing in one vault (the input to `authz`): whether the vault is in its
    /// scope, and its creator's current role there (R-2.6).
    ///
    /// # Errors
    /// Database failures.
    pub async fn agent_subject(
        &self,
        agent: &AgentPrincipal,
        vault_id: &VaultId,
    ) -> Result<Subject, DbError> {
        let in_scope = agent.vault_ids.contains(vault_id);
        let creator_role = if in_scope {
            self.vault_role(&agent.created_by, vault_id).await?
        } else {
            None
        };
        Ok(Subject::Agent {
            role: agent.role,
            in_scope,
            creator_role,
        })
    }
}
