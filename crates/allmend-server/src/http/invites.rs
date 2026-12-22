// SPDX-License-Identifier: AGPL-3.0-or-later
//! Invites (R-3.8.8).

use axum::extract::State;

use super::extract::Path;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use super::extract::{DeviceAuth, Json, VaultCaller};
use super::vaults::{MemberBody, VaultBody};
use super::{ApiError, AppState};
use crate::authz::{self, Action, Role};
use crate::clock::rfc3339;
use crate::db::Invite;
use crate::email::Email;
use crate::handle::Handle;
use crate::ids::InviteId;
use crate::token::{self, TokenKind};

/// How long an invite is valid by default, in days.
pub const DEFAULT_EXPIRY_DAYS: i64 = 7;
/// The longest validity an inviter can choose, in days.
pub const MAX_EXPIRY_DAYS: i64 = 30;
const DAY: i64 = 24 * 60 * 60;

/// The invite link (R-3.8.22): the server's public URL, where its web app opens Settings with the
/// invite to accept, and the token in the fragment, which browsers never send to a server or in
/// a `Referer`. An app given the link takes the server from it, so joining needs no address.
#[must_use]
pub fn invite_link(public_url: &str, token: &str) -> String {
    format!(
        "{}/#/settings?invite={token}",
        public_url.trim_end_matches('/')
    )
}

#[derive(Debug, Serialize)]
struct InviteBody {
    id: String,
    email: String,
    role: Role,
    created_at: String,
    expires_at: String,
}

impl From<&Invite> for InviteBody {
    fn from(i: &Invite) -> Self {
        Self {
            id: i.id.to_string(),
            email: i.email.as_str().to_owned(),
            role: i.role,
            created_at: rfc3339(i.created_at),
            expires_at: rfc3339(i.expires_at),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateRequest {
    email: String,
    role: Role,
    #[serde(default)]
    expires_in_days: Option<i64>,
}

/// `POST /vaults/{vault_id}/invites` `{email, role, expires_in_days?}` → 201 `{invite, token,
/// link}` (owner). The token is shown once; the inviter passes it, or the link that carries it
/// with the server's URL, on.
pub(super) async fn create(
    State(state): State<AppState>,
    caller: VaultCaller,
    Json(body): Json<CreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::ManageInvites)?;
    let auth = &caller.auth;
    AppState::limit(
        &state.inner.limits.token_create,
        &format!("user:{}", auth.0.user.id),
    )
    .await?;
    let email = Email::parse(&body.email).map_err(|_| ApiError::Validation {
        field: "email",
        detail: "not a valid email address",
    })?;
    if body.role == Role::Owner {
        return Err(ApiError::Validation {
            field: "role",
            detail: "invites are for editors or viewers",
        });
    }
    let days = body.expires_in_days.unwrap_or(DEFAULT_EXPIRY_DAYS);
    if !(1..=MAX_EXPIRY_DAYS).contains(&days) {
        return Err(ApiError::Validation {
            field: "expires_in_days",
            detail: "must be 1 to 30",
        });
    }
    let now = state.now();
    let (secret, invite) = state
        .db()
        .create_invite(
            &grant,
            &email,
            body.role,
            &auth.0.user.id,
            state.quotas().members_per_vault,
            now,
            now + days * DAY,
        )
        .await?;
    let link = invite_link(state.public_url(), secret.expose());
    Ok((
        StatusCode::CREATED,
        axum::Json(serde_json::json!({
            "invite": InviteBody::from(&invite),
            "token": secret.expose(),
            "link": link,
        })),
    ))
}

/// `GET /vaults/{vault_id}/invites` → `{invites: [...]}`: open, unexpired invites (owner).
pub(super) async fn list(
    State(state): State<AppState>,
    caller: VaultCaller,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::ManageInvites)?;
    let invites = state.db().list_invites(&grant, state.now()).await?;
    let body: Vec<_> = invites.iter().map(InviteBody::from).collect();
    Ok(axum::Json(serde_json::json!({ "invites": body })))
}

/// `DELETE /vaults/{vault_id}/invites/{invite_id}` → 204 (owner).
pub(super) async fn revoke(
    State(state): State<AppState>,
    caller: VaultCaller,
    Path((_, invite_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let grant = caller.authorize(Action::ManageInvites)?;
    let invite_id = InviteId::parse(&invite_id).ok_or(ApiError::NotFound)?;
    state
        .db()
        .revoke_invite(&grant, &invite_id, state.now())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AcceptRequest {
    token: String,
    #[serde(default)]
    handle: Option<String>,
}

/// `POST /invites/accept` `{token, handle?}` → `{vault, member}`. The caller must be signed in
/// with the invited email; the vault is the invite's, never one from the request.
pub(super) async fn accept(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Json(body): Json<AcceptRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let handle = body
        .handle
        .as_deref()
        .map(|h| {
            Handle::parse(h).ok_or(ApiError::Validation {
                field: "handle",
                detail: "1 to 32 of a-z, 0-9, '-' and '_', starting with a letter or digit",
            })
        })
        .transpose()?;
    let Ok((TokenKind::Invite, hash)) = token::parse(&body.token) else {
        return Err(ApiError::InviteNotFound);
    };
    let invite = state
        .db()
        .invite_by_token(&hash)
        .await?
        .ok_or(ApiError::InviteNotFound)?;
    let user = &auth.0.user;
    let role = state.db().vault_role(&user.id, &invite.vault_id).await?;
    let now = state.now();
    let facts = invite.facts();
    let grant = authz::authorize_accept(&facts, user.email.as_str(), role, now)?;
    let (vault, member) = state
        .db()
        .accept_invite(
            &grant,
            &invite,
            &user.id,
            handle.as_ref(),
            state.quotas().members_per_vault,
            now,
        )
        .await
        .map_err(|e| match e {
            // Closed or expired between the check and the write.
            crate::db::StoreError::NotFound => ApiError::InviteNotFound,
            e => e.into(),
        })?;
    tracing::info!(vault_id = %vault.id, user_id = %user.id, "invite accepted");
    Ok(axum::Json(serde_json::json!({
        "vault": VaultBody::new(&vault, member.role),
        "member": MemberBody::new(&member, false),
    })))
}

#[cfg(test)]
mod tests {
    use super::invite_link;

    // R-3.8.22: the link is the server's URL with the token in the fragment.
    #[test]
    fn an_invite_link_carries_the_server_and_the_token_in_its_fragment() {
        let token = format!("vlt_inv_{}", "a".repeat(64));
        for url in ["https://sync.example.com", "https://sync.example.com/"] {
            assert_eq!(
                invite_link(url, &token),
                format!("https://sync.example.com/#/settings?invite={token}")
            );
        }
        assert_eq!(
            invite_link("http://localhost:8080/allmend", "t"),
            "http://localhost:8080/allmend/#/settings?invite=t"
        );
    }
}
