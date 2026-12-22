// SPDX-License-Identifier: AGPL-3.0-or-later
//! What remote MCP keeps beyond one replica (R-3.13.9, R-3.3.112, docs/proposals/app-sync.md
//! §3.18): each MCP session's `initialize` parameters and stated model, by the SHA-256 of its
//! id, so any replica takes the session over; the model each agent token stated without a
//! session; and the key claim instances are derived with (R-3.13.8).

use super::{Db, DbError};
use crate::ids::AgentTokenId;

/// How long an MCP session is kept after it was last taken over or created, in seconds: past
/// this it is unknown, and its client starts a new one (MCP answers an unknown session with 404).
pub const MCP_SESSION_KEEP_SECS: i64 = 7 * 24 * 60 * 60;

/// The name of the claim instance key in `server_secrets`.
const INSTANCE_KEY: &str = "mcp_instance_key";

/// The SHA-256 (hex) an MCP session id is stored as: the id lets its holder use the session, so
/// it is never kept as it is.
fn session_hash(id: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(id.as_bytes()))
}

impl Db {
    /// Keeps a new MCP session's `initialize` parameters (JSON) for any replica, at `now`.
    ///
    /// # Errors
    /// Database failures.
    pub async fn put_mcp_session(&self, id: &str, init: &str, now: i64) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO mcp_sessions (id_hash, init, model, created_at, used_at) \
             VALUES ($1, $2, NULL, $3, $3) \
             ON CONFLICT (id_hash) DO UPDATE SET init = excluded.init, used_at = excluded.used_at",
        )
        .bind(session_hash(id))
        .bind(init)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// An MCP session's `initialize` parameters, when it is known and not past
    /// [`MCP_SESSION_KEEP_SECS`]; marks it used at `now`.
    ///
    /// # Errors
    /// Database failures.
    pub async fn take_mcp_session(&self, id: &str, now: i64) -> Result<Option<String>, DbError> {
        let row: Option<(String,)> = sqlx::query_as(
            "UPDATE mcp_sessions SET used_at = $2 WHERE id_hash = $1 AND used_at > $3 \
             RETURNING init",
        )
        .bind(session_hash(id))
        .bind(now)
        .bind(now - MCP_SESSION_KEEP_SECS)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(init,)| init))
    }

    /// Forgets an MCP session (its client ended it).
    ///
    /// # Errors
    /// Database failures.
    pub async fn delete_mcp_session(&self, id: &str) -> Result<(), DbError> {
        sqlx::query("DELETE FROM mcp_sessions WHERE id_hash = $1")
            .bind(session_hash(id))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Keeps the model stated with `set_model` in an MCP session (R-3.3.112).
    ///
    /// # Errors
    /// Database failures.
    pub async fn set_session_model(&self, id: &str, model: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE mcp_sessions SET model = $2 WHERE id_hash = $1")
            .bind(session_hash(id))
            .bind(model)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The model stated in an MCP session, if any.
    ///
    /// # Errors
    /// Database failures.
    pub async fn session_model(&self, id: &str) -> Result<Option<String>, DbError> {
        let row: Option<(Option<String>,)> =
            sqlx::query_as("SELECT model FROM mcp_sessions WHERE id_hash = $1")
                .bind(session_hash(id))
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.and_then(|(m,)| m))
    }

    /// Keeps the model an agent token stated without an MCP session (R-3.3.112).
    ///
    /// # Errors
    /// Database failures.
    pub async fn set_token_model(&self, token: &AgentTokenId, model: &str) -> Result<(), DbError> {
        sqlx::query(
            "INSERT INTO mcp_models (token_id, model) VALUES ($1, $2) \
             ON CONFLICT (token_id) DO UPDATE SET model = excluded.model",
        )
        .bind(token.as_str())
        .bind(model)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The model an agent token stated without an MCP session, if any.
    ///
    /// # Errors
    /// Database failures.
    pub async fn token_model(&self, token: &AgentTokenId) -> Result<Option<String>, DbError> {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT model FROM mcp_models WHERE token_id = $1")
                .bind(token.as_str())
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(m,)| m))
    }

    /// The key MCP claim instances are derived with (R-3.13.8), the same for every replica and
    /// across restarts: made by whichever replica asks first (`fresh` is that one's offer).
    ///
    /// # Errors
    /// Database failures, and a stored key that is not 32 bytes of hex.
    pub async fn instance_key(&self, fresh: [u8; 32]) -> Result<[u8; 32], DbError> {
        sqlx::query(
            "INSERT INTO server_secrets (name, value) VALUES ($1, $2) \
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(INSTANCE_KEY)
        .bind(hex::encode(fresh))
        .execute(&self.pool)
        .await?;
        let (value,): (String,) =
            sqlx::query_as("SELECT value FROM server_secrets WHERE name = $1")
                .bind(INSTANCE_KEY)
                .fetch_one(&self.pool)
                .await?;
        hex::decode(value)
            .ok()
            .and_then(|v| <[u8; 32]>::try_from(v).ok())
            .ok_or(DbError::Corrupt("MCP instance key"))
    }

    /// Deletes the MCP sessions past [`MCP_SESSION_KEEP_SECS`] at `now`, and the models of
    /// revoked agent tokens. Returns how many rows.
    ///
    /// # Errors
    /// Database failures.
    pub async fn prune_mcp(&self, now: i64) -> Result<u64, DbError> {
        let sessions = sqlx::query("DELETE FROM mcp_sessions WHERE used_at <= $1")
            .bind(now - MCP_SESSION_KEEP_SECS)
            .execute(&self.pool)
            .await?
            .rows_affected();
        let models = sqlx::query(
            "DELETE FROM mcp_models WHERE token_id IN \
             (SELECT id FROM agent_tokens WHERE revoked_at IS NOT NULL)",
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(sessions + models)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn session_ids_are_stored_only_as_hashes() {
        let id = "0b3c6f2e-5d0a-4a8e-9e44-1c1f9a7d2b10";
        let h = super::session_hash(id);
        assert_eq!(h.len(), 64);
        assert!(!h.contains(id));
        assert_ne!(h, super::session_hash("another"));
    }
}
