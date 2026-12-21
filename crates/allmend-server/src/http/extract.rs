// SPDX-License-Identifier: AGPL-3.0-or-later
//! Request extractors: JSON bodies with problem+json rejections, and the device-token caller.

use axum::extract::rejection::JsonRejection;
use std::collections::HashMap;

use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use super::{ApiError, AppState};
use crate::authz::{self, Action, Grant, Subject};
use crate::db::DeviceSession;
use crate::ids::{UserId, VaultId};
use crate::token::{self, TokenKind};

/// A JSON body; a malformed one is answered with `invalid_body`.
#[derive(Debug)]
pub struct Json<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Json<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(req, state).await {
            Ok(axum::Json(value)) => Ok(Self(value)),
            Err(rejection) if rejection.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE => {
                Err(ApiError::PayloadTooLarge)
            }
            Err(rejection) => Err(ApiError::InvalidBody(rejection_detail(&rejection))),
        }
    }
}

fn rejection_detail(rejection: &JsonRejection) -> String {
    // The body text is never echoed back (it can hold a password).
    match rejection {
        JsonRejection::JsonDataError(_) => "the JSON does not have the expected fields".to_owned(),
        JsonRejection::JsonSyntaxError(_) => "the body is not valid JSON".to_owned(),
        JsonRejection::MissingJsonContentType(_) => {
            "the content type must be application/json".to_owned()
        }
        _ => "the body could not be read".to_owned(),
    }
}

/// A query string; one that does not have the parameters this endpoint takes (an unknown one, a
/// number that is not a number) is answered with `validation_failed` on `query` (R-3.8.11).
#[derive(Debug)]
pub struct Query<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Query<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Query::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Query(value)| Self(value))
            .map_err(|_| ApiError::Validation {
                field: "query",
                detail: "the query string does not have the parameters this endpoint takes",
            })
    }
}

/// Path segments; one that does not decode (invalid UTF-8 percent-encoding) names nothing, so it
/// is answered with `not_found`, as an id that is not an id is (R-3.8.11).
#[derive(Debug)]
pub struct Path<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for Path<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(value)| Self(value))
            .map_err(|_| ApiError::NotFound)
    }
}

/// The kind and hash of the caller's token: the `Authorization: Bearer` token, or without one
/// the web app's session cookie (R-3.8.17). The cookie only ever holds a device token, and a
/// request it signs in that changes anything (any method but GET, HEAD and OPTIONS) also needs
/// `X-Allmend-Client: web`, which a cross-site form or link cannot send.
fn bearer(parts: &Parts) -> Result<(TokenKind, crate::token::TokenHash), ApiError> {
    if let Some(presented) = token::bearer(&parts.headers) {
        return token::parse(presented).map_err(|_| ApiError::Unauthenticated);
    }
    let presented = token::session_cookie(&parts.headers).ok_or(ApiError::Unauthenticated)?;
    let (kind, hash) = token::parse(presented).map_err(|_| ApiError::Unauthenticated)?;
    if kind != TokenKind::Device {
        return Err(ApiError::Unauthenticated);
    }
    let safe = matches!(
        parts.method,
        axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
    );
    if !safe && !token::is_web_client(&parts.headers) {
        return Err(ApiError::ClientHeaderRequired);
    }
    Ok((kind, hash))
}

/// The raw `{vault_id}` path segment (checked by the caller's standing lookup).
async fn path_vault_id(parts: &mut Parts, state: &AppState) -> Result<String, ApiError> {
    let Path(mut params) =
        Path::<HashMap<String, String>>::from_request_parts(parts, state).await?;
    params.remove("vault_id").ok_or(ApiError::NotFound)
}

/// The caller behind a valid device token (a signed-in user).
#[derive(Debug, Clone)]
pub struct DeviceAuth(pub DeviceSession);

impl FromRequestParts<AppState> for DeviceAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let (kind, hash) = bearer(parts)?;
        match kind {
            TokenKind::Device => {
                let session = state.db().authenticate_device(&hash, state.now()).await?;
                session.map(Self).ok_or(ApiError::Unauthenticated)
            }
            TokenKind::Agent
            | TokenKind::Invite
            | TokenKind::OAuthCode
            | TokenKind::OAuthRefresh
            | TokenKind::OAuthConsent => Err(ApiError::UserTokenRequired),
        }
    }
}

/// A signed-in user's standing in a vault: the one place it is worked out, for the first
/// authentication and every re-check alike (as `agent_subject` is for agents).
async fn user_subject(
    state: &AppState,
    user_id: &UserId,
    vault_id: &VaultId,
) -> Result<Subject, ApiError> {
    let role = state.db().vault_role(user_id, vault_id).await?;
    Ok(Subject::User {
        id: user_id.clone(),
        role,
    })
}

impl DeviceAuth {
    /// The caller's standing in the vault named by a path segment. An id that is not an id is
    /// "not found", like a vault the caller cannot see.
    pub async fn subject(
        &self,
        state: &AppState,
        raw_vault_id: &str,
    ) -> Result<(VaultId, Subject), ApiError> {
        let vault_id = VaultId::parse(raw_vault_id).ok_or(ApiError::NotFound)?;
        let subject = user_subject(state, &self.0.user.id, &vault_id).await?;
        Ok((vault_id, subject))
    }

    /// Loads the caller's standing in the vault and asks `authz` for a grant.
    pub async fn authorize(
        &self,
        state: &AppState,
        raw_vault_id: &str,
        action: Action,
    ) -> Result<Grant, ApiError> {
        let (vault_id, subject) = self.subject(state, raw_vault_id).await?;
        Ok(authz::authorize(&subject, &vault_id, action)?)
    }
}

/// A signed-in caller of a `/vaults/{vault_id}/…` route, with their standing in that vault
/// loaded. Handlers ask it for grants; they never see the raw vault id.
#[derive(Debug, Clone)]
pub struct VaultCaller {
    /// The signed-in user.
    pub auth: DeviceAuth,
    /// Their standing in the vault the path names.
    pub subject: Subject,
    vault_id: VaultId,
}

impl FromRequestParts<AppState> for VaultCaller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth = DeviceAuth::from_request_parts(parts, state).await?;
        let raw = &path_vault_id(parts, state).await?;
        let (vault_id, subject) = auth.subject(state, raw).await?;
        Ok(Self {
            auth,
            subject,
            vault_id,
        })
    }
}

impl VaultCaller {
    /// Asks `authz` for a grant for this action in the path's vault.
    pub fn authorize(&self, action: Action) -> Result<Grant, ApiError> {
        Ok(authz::authorize(&self.subject, &self.vault_id, action)?)
    }

    /// Whether `authz` allows this action (for filtering what a listing shows).
    pub fn allows(&self, action: &Action) -> bool {
        authz::decide(&self.subject, action) == authz::Decision::Allow
    }
}

/// The longest display name, in characters.
pub const NAME_MAX: usize = 100;

/// Whether an already trimmed name is a display name: 1 to [`NAME_MAX`] characters, no control
/// characters. The one rule for every name a caller gives (vault, device, OAuth client).
pub fn valid_display_name(trimmed: &str) -> bool {
    let count = trimmed.chars().count();
    count > 0 && count <= NAME_MAX && !trimmed.chars().any(char::is_control)
}

/// A display name (vault, device): trimmed, 1 to [`NAME_MAX`] characters, no control characters.
pub fn display_name(field: &'static str, raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if !valid_display_name(trimmed) {
        return Err(ApiError::Validation {
            field,
            detail: "must be 1 to 100 characters, without control characters",
        });
    }
    Ok(trimmed.to_owned())
}

/// A raw request body (a blob); one over the route's limit is answered with
/// `payload_too_large`.
#[derive(Debug)]
pub struct RawBody(pub axum::body::Bytes);

impl<S: Send + Sync> FromRequest<S> for RawBody {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        axum::body::Bytes::from_request(req, state)
            .await
            .map(Self)
            .map_err(|e| {
                if e.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE {
                    ApiError::PayloadTooLarge
                } else {
                    ApiError::InvalidBody("the body could not be read".to_owned())
                }
            })
    }
}

/// The caller of a sync route (`/vaults/{vault_id}/blobs|changes|head|manifest|events`): a
/// device token (a signed-in user on a device) or an agent token, with their standing in the
/// path's vault and the actor their writes are recorded under (R-3.9.8).
#[derive(Debug, Clone)]
pub struct SyncCaller {
    /// Their standing in the vault.
    pub subject: Subject,
    /// Who writes: `user:<id>` for a device token, `agent:<token name>` for an agent token.
    pub actor: vault_store::Actor,
    /// The device token a user's write came through.
    pub device: Option<vault_store::DeviceId>,
    vault_id: VaultId,
    /// What re-checks the caller's access later ([`SyncCaller::still_allowed`]).
    credential: Credential,
}

/// How a long-lived sync caller is authenticated again.
#[derive(Debug, Clone)]
enum Credential {
    /// The device token's hash (device tokens do not change).
    Device(crate::token::TokenHash),
    /// The agent token's id: a refresh replaces an OAuth token's secret but keeps its id.
    Agent(crate::ids::AgentTokenId),
}

impl FromRequestParts<AppState> for SyncCaller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let (kind, hash) = bearer(parts)?;
        let raw = &path_vault_id(parts, state).await?;
        let corrupt = |_| ApiError::Internal("an id is not a valid actor".to_owned());
        match kind {
            TokenKind::Device => {
                let session = state.db().authenticate_device(&hash, state.now()).await?;
                let auth = DeviceAuth(session.ok_or(ApiError::Unauthenticated)?);
                let (vault_id, subject) = auth.subject(state, raw).await?;
                let user = auth.0.user.id.as_str();
                Ok(Self {
                    subject,
                    actor: vault_store::Actor::new(vault_store::ActorKind::User, user)
                        .map_err(corrupt)?,
                    device: Some(auth.0.device_id.as_str().parse().map_err(corrupt)?),
                    vault_id,
                    credential: Credential::Device(hash),
                })
            }
            TokenKind::Agent => {
                let agent = state.db().authenticate_agent(&hash, state.now()).await?;
                let agent = agent.ok_or(ApiError::Unauthenticated)?;
                let vault_id = VaultId::parse(raw).ok_or(ApiError::NotFound)?;
                let subject = state.db().agent_subject(&agent, &vault_id).await?;
                Ok(Self {
                    subject,
                    actor: vault_store::Actor::new(vault_store::ActorKind::Agent, &agent.name)
                        .map_err(corrupt)?,
                    device: None,
                    vault_id,
                    credential: Credential::Agent(agent.id),
                })
            }
            TokenKind::Invite
            | TokenKind::OAuthCode
            | TokenKind::OAuthRefresh
            | TokenKind::OAuthConsent => Err(ApiError::Unauthenticated),
        }
    }
}

impl SyncCaller {
    /// Asks `authz` for a grant for this action in the path's vault.
    pub fn authorize(&self, action: Action) -> Result<Grant, ApiError> {
        Ok(authz::authorize(&self.subject, &self.vault_id, action)?)
    }

    /// Whether the caller may still do `action` in the vault, decided again from the database:
    /// its token is still active (not revoked, not expired) and its standing in the vault still
    /// allows it (R-2.6, R-2.7). For callers that stay connected, such as event streams.
    ///
    /// # Errors
    /// Database failures.
    pub async fn still_allowed(&self, state: &AppState, action: Action) -> Result<bool, ApiError> {
        let subject = match &self.credential {
            Credential::Device(hash) => {
                let Some(session) = state.db().authenticate_device(hash, state.now()).await? else {
                    return Ok(false);
                };
                user_subject(state, &session.user.id, &self.vault_id).await?
            }
            Credential::Agent(id) => {
                let Some(agent) = state.db().agent_by_id(id, state.now()).await? else {
                    return Ok(false);
                };
                state.db().agent_subject(&agent, &self.vault_id).await?
            }
        };
        Ok(authz::authorize(&subject, &self.vault_id, action).is_ok())
    }
}
