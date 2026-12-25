// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sign-up, login, logout, the current user and their devices (R-3.8.1 to R-3.8.6).

use axum::extract::{ConnectInfo, State};

use super::extract::Path;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

use super::extract::{DeviceAuth, Json, display_name};
use super::{ApiError, AppState, client_ip};
use crate::authz;
use crate::clock::rfc3339;
use crate::config::SignupMode;
use crate::db::{DeviceToken, User};
use crate::db::{SignupError, SignupPolicy};
use crate::email::Email;
use crate::ids::DeviceTokenId;
use crate::password::{self, Password, PasswordError};
use crate::token::{self, TokenKind};

/// A user as the API shows it.
#[derive(Debug, Serialize)]
pub struct UserBody {
    id: String,
    email: String,
    created_at: String,
}

impl From<&User> for UserBody {
    fn from(u: &User) -> Self {
        Self {
            id: u.id.to_string(),
            email: u.email.as_str().to_owned(),
            created_at: rfc3339(u.created_at),
        }
    }
}

#[derive(Debug, Serialize)]
struct DeviceBody {
    id: String,
    name: String,
    created_at: String,
    last_used_at: Option<String>,
    current: bool,
}

impl DeviceBody {
    fn new(d: &DeviceToken, current: &DeviceTokenId) -> Self {
        Self {
            id: d.id.to_string(),
            name: d.name.clone(),
            created_at: rfc3339(d.created_at),
            last_used_at: d.last_used_at.map(rfc3339),
            current: &d.id == current,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SignupRequest {
    email: String,
    password: String,
    /// An open invite's token: lets the address it was sent to sign up where sign-up is closed
    /// (R-3.8.2, assumed 2026-12-22, not confirmed).
    #[serde(default)]
    invite: Option<String>,
}

/// `POST /auth/signup` `{email, password, invite?}` → 201 `{user}`.
pub(super) async fn signup(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SignupRequest>,
) -> Result<impl IntoResponse, ApiError> {
    AppState::limit(
        &state.inner.limits.signup,
        &client_ip(&state, peer, &headers),
    )
    .await?;
    let email = Email::parse(&body.email).map_err(|_| ApiError::Validation {
        field: "email",
        detail: "not a valid email address",
    })?;
    let password = Password::new(body.password).map_err(|e| ApiError::Validation {
        field: "password",
        detail: match e {
            PasswordError::TooShort => "must be at least 12 characters",
            PasswordError::TooLong => "must be at most 1024 bytes",
        },
    })?;
    let hash = password::hash(password).await?;
    let policy = match state.signup_mode().await? {
        SignupMode::Open => SignupPolicy::Open,
        SignupMode::FirstUser if invited(&state, body.invite.as_deref(), &email).await? => {
            SignupPolicy::Open
        }
        SignupMode::FirstUser => SignupPolicy::FirstUserOnly,
    };
    let user = state
        .db()
        .sign_up(&email, &hash, policy, state.now())
        .await
        .map_err(|e| match e {
            SignupError::Closed => ApiError::SignupClosed,
            SignupError::Store(e) => e.into(),
        })?;
    tracing::info!(user_id = %user.id, "account created");
    Ok((
        StatusCode::CREATED,
        axum::Json(serde_json::json!({ "user": UserBody::from(&user) })),
    ))
}

/// Whether `token` is an open, unexpired invite for `email` (R-3.8.2, assumed 2026-12-22, not
/// confirmed): its newcomer may sign up on a closed server. Anything else is no invite, and
/// sign-up stays as closed as it was: the refusal never says whether an invite exists.
async fn invited(state: &AppState, token: Option<&str>, email: &Email) -> Result<bool, ApiError> {
    let Some(Ok((TokenKind::Invite, hash))) = token.map(token::parse) else {
        return Ok(false);
    };
    let Some(invite) = state.db().invite_by_token(&hash).await? else {
        return Ok(false);
    };
    let facts = invite.facts();
    Ok(authz::authorize_accept(&facts, email.as_str(), None, state.now()).is_ok())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoginRequest {
    email: String,
    password: String,
    device_name: String,
    /// `"cookie"`: the web app's sign-in (R-3.8.17); `"token"` (the default) otherwise.
    #[serde(default)]
    session: SessionKind,
}

/// How a login hands over its device token.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum SessionKind {
    /// In the body, for the app to keep (the CLI, the desktop app).
    #[default]
    Token,
    /// In an `HttpOnly` cookie, never in the body: the web app's scripts never see it.
    Cookie,
}

#[derive(Debug, Serialize)]
struct LoginResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    device: DeviceBody,
    user: UserBody,
}

/// `POST /auth/login` `{email, password, device_name, session?}` → 200 `{token, device, user}`;
/// with `"session": "cookie"` the token is set as the session cookie instead and left out of the
/// body (R-3.8.17). A wrong email and a wrong password get the same answer, after the same work
/// (R-3.8.4).
pub(super) async fn login(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let ip = client_ip(&state, peer, &headers);
    let device_name = display_name("device_name", &body.device_name)?;
    let user = authenticate_password(&state, &ip, &body.email, body.password)
        .await?
        .ok_or(ApiError::InvalidCredentials)?;
    let (secret, device) = state
        .db()
        .issue_device_token(&user.id, &device_name, state.now())
        .await?;
    tracing::info!(user_id = %user.id, device_id = %device.id, "signed in");
    let cookie = (body.session == SessionKind::Cookie)
        .then(|| crate::token::session_cookie_set(secret.expose()));
    let response = LoginResponse {
        token: cookie.is_none().then(|| secret.expose().to_owned()),
        device: DeviceBody::new(&device, &device.id),
        user: UserBody::from(&user),
    };
    Ok((set_cookie(cookie), axum::Json(response)))
}

/// A `Set-Cookie` header with `value`, or no header.
fn set_cookie(value: Option<String>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Some(value) = value.and_then(|v| axum::http::HeaderValue::from_str(&v).ok()) {
        headers.insert(axum::http::header::SET_COOKIE, value);
    }
    headers
}

/// Password sign-in, for `POST /auth/login` and the OAuth sign-in page alike: the per-IP and
/// then the per-email limit (R-3.8.10), then the password checked with the same work whether or
/// not the account exists (R-3.8.4); a disabled account (R-3.8.23) is answered as none is. The user when both match, `None` otherwise (a malformed
/// email or an oversized password included, refused before any lookup).
///
/// # Errors
/// Rate limits ([`ApiError::RateLimited`]) and database failures.
pub(super) async fn authenticate_password(
    state: &AppState,
    ip: &str,
    email: &str,
    password: String,
) -> Result<Option<User>, ApiError> {
    AppState::limit(&state.inner.limits.login, &format!("ip:{ip}")).await?;
    let Ok(email) = Email::parse(email) else {
        return Ok(None);
    };
    AppState::limit(
        &state.inner.limits.login,
        &format!("email:{}", email.as_str()),
    )
    .await?;
    let Some(password) = Password::presented(password) else {
        return Ok(None);
    };
    let found = state.db().sign_in_account(&email).await?;
    let (user, stored) = match found {
        Some((user, hash)) => (Some(user), Some(hash)),
        None => (None, None),
    };
    let verified = password::verify(password, stored).await?;
    Ok(user.filter(|_| verified))
}

/// `POST /auth/logout` → 204; revokes the device token used, and removes the session cookie
/// (R-3.8.17).
pub(super) async fn logout(
    State(state): State<AppState>,
    auth: DeviceAuth,
) -> Result<impl IntoResponse, ApiError> {
    state
        .db()
        .revoke_device(&auth.0.user.id, &auth.0.device_id, state.now())
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        set_cookie(Some(crate::token::session_cookie_clear())),
    ))
}

/// `GET /me` → `{user, operator}`: `operator` is whether the user is one of this server's
/// operators (R-3.8.23).
pub(super) async fn me(
    State(state): State<AppState>,
    auth: DeviceAuth,
) -> Result<impl IntoResponse, ApiError> {
    let operator = state.db().is_operator(&auth.0.user.id).await?;
    Ok(axum::Json(serde_json::json!({
        "user": UserBody::from(&auth.0.user),
        "operator": operator,
    })))
}

/// `GET /me/devices` → `{devices: [{id, name, created_at, last_used_at, current}]}`.
pub(super) async fn list_devices(
    State(state): State<AppState>,
    auth: DeviceAuth,
) -> Result<impl IntoResponse, ApiError> {
    let devices = state.db().list_devices(&auth.0.user.id).await?;
    let body: Vec<_> = devices
        .iter()
        .map(|d| DeviceBody::new(d, &auth.0.device_id))
        .collect();
    Ok(axum::Json(serde_json::json!({ "devices": body })))
}

/// `DELETE /me/devices/{device_id}` → 204; only the caller's own devices.
pub(super) async fn revoke_device(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Path(device_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = DeviceTokenId::parse(&device_id).ok_or(ApiError::NotFound)?;
    if state
        .db()
        .revoke_device(&auth.0.user.id, &id, state.now())
        .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::NotFound)
    }
}
