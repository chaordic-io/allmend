// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent tokens (R-2.4, R-3.8.7).

use axum::{extract::State, http::StatusCode, response::IntoResponse};
use serde::{Deserialize, Serialize};

use super::{
    ApiError, AppState,
    extract::{DeviceAuth, Json, Path, VaultCaller},
};
use crate::authz::{self, Action, AgentRole};
use crate::clock::rfc3339;
use crate::db::{AgentToken, NewAgentToken};
use crate::ids::AgentTokenId;

/// The longest agent token name.
pub const NAME_MAX: usize = 64;
/// The most vaults one token can be scoped to.
pub const MAX_VAULTS: usize = 50;

#[derive(Debug, Serialize)]
struct AgentTokenBody {
    id: String,
    name: String,
    role: AgentRole,
    created_by: String,
    created_at: String,
    last_used_at: Option<String>,
    vault_ids: Vec<String>,
}

impl From<&AgentToken> for AgentTokenBody {
    fn from(t: &AgentToken) -> Self {
        Self {
            id: t.id.to_string(),
            name: t.name.clone(),
            role: t.role,
            created_by: t.created_by.to_string(),
            created_at: rfc3339(t.created_at),
            last_used_at: t.last_used_at.map(rfc3339),
            vault_ids: t.vault_ids.iter().map(ToString::to_string).collect(),
        }
    }
}

/// Whether a token name is acceptable: 1 to 64 of ASCII letters, digits, `.`, `-` and `_` (it is
/// the actor in history, `agent:<name>`).
#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateRequest {
    name: String,
    role: AgentRole,
    vault_ids: Vec<String>,
}

/// `POST /agent-tokens` `{name, role, vault_ids}` → 201 `{agent_token, token}`. The caller needs
/// permission to create a token with this role in every vault of the scope.
pub(super) async fn create(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Json(body): Json<CreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    AppState::limit(
        &state.inner.limits.token_create,
        &format!("user:{}", auth.0.user.id),
    )
    .await?;
    if !valid_name(&body.name) {
        return Err(ApiError::Validation {
            field: "name",
            detail: "1 to 64 of A-Z, a-z, 0-9, '.', '-' and '_'",
        });
    }
    if body.vault_ids.is_empty() || body.vault_ids.len() > MAX_VAULTS {
        return Err(ApiError::Validation {
            field: "vault_ids",
            detail: "1 to 50 vaults",
        });
    }
    let mut grants = Vec::with_capacity(body.vault_ids.len());
    for raw in &body.vault_ids {
        grants.push(
            auth.authorize(&state, raw, Action::CreateAgentToken(body.role))
                .await?,
        );
    }
    let new = NewAgentToken {
        name: &body.name,
        role: body.role,
        created_by: &auth.0.user.id,
    };
    let (secret, token) = state
        .db()
        .create_agent_token(&grants, new, state.now())
        .await?;
    tracing::info!(agent_token_id = %token.id, "agent token created");
    Ok((
        StatusCode::CREATED,
        axum::Json(
            serde_json::json!({ "agent_token": AgentTokenBody::from(&token), "token": secret.expose() }),
        ),
    ))
}

/// `GET /agent-tokens` → `{agent_tokens: [...]}`: the caller's own active tokens.
pub(super) async fn list_own(
    State(state): State<AppState>,
    auth: DeviceAuth,
) -> Result<impl IntoResponse, ApiError> {
    let tokens = state.db().list_own_agent_tokens(&auth.0.user.id).await?;
    let body: Vec<_> = tokens.iter().map(AgentTokenBody::from).collect();
    Ok(axum::Json(serde_json::json!({ "agent_tokens": body })))
}

/// `GET /vaults/{vault_id}/agent-tokens` → `{agent_tokens: [...]}`: the vault's tokens the caller
/// may see (owner: all; editor: their own).
pub(super) async fn list_for_vault(
    State(state): State<AppState>,
    caller: VaultCaller,
) -> Result<impl IntoResponse, ApiError> {
    let tokens = state
        .db()
        .list_vault_agent_tokens(&caller.authorize(Action::ListAgentTokens)?)
        .await?;
    let body: Vec<_> = tokens
        .iter()
        .filter(|t| {
            caller.allows(&Action::ViewAgentToken {
                created_by: t.created_by.clone(),
            })
        })
        .map(AgentTokenBody::from)
        .collect();
    Ok(axum::Json(serde_json::json!({ "agent_tokens": body })))
}

/// `DELETE /agent-tokens/{token_id}` → 204. Allowed when the caller may revoke it in at least one
/// vault of its scope (owner there, or its creator as editor); otherwise "not found".
pub(super) async fn revoke(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Path(token_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = AgentTokenId::parse(&token_id).ok_or(ApiError::NotFound)?;
    let (created_by, scope) = state
        .db()
        .agent_token_facts(&id)
        .await?
        .ok_or(ApiError::NotFound)?;
    for vault_id in &scope {
        let (vault_id, subject) = auth.subject(&state, vault_id.as_str()).await?;
        let action = Action::RevokeAgentToken {
            created_by: created_by.clone(),
        };
        if let Ok(grant) = authz::authorize(&subject, &vault_id, action) {
            state
                .db()
                .revoke_agent_token(&grant, &id, state.now())
                .await?;
            tracing::info!(agent_token_id = %id, "agent token revoked");
            return Ok(StatusCode::NO_CONTENT);
        }
    }
    Err(ApiError::NotFound)
}
