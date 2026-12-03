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
use crate::clock::rfc3339;
use crate::config::SignupMode;
use crate::db::{DeviceToken, User};
use crate::db::{SignupError, SignupPolicy};
use crate::email::Email;
use crate::ids::DeviceTokenId;
use crate::password::{self, Password, PasswordError};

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
}

/// `POST /auth/signup` `{email, password}` → 201 `{user}`.
pub(super) async fn signup(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SignupRequest>,
) -> Result<impl IntoResponse, ApiError> {
    AppState::limit(
        &state.inner.signup_limit,
        &client_ip(&state, peer, &headers),
    )?;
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
    let policy = match state.inner.signup {
        SignupMode::FirstUser => SignupPolicy::FirstUserOnly,
        SignupMode::Open => SignupPolicy::Open,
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoginRequest {
    email: String,
    password: String,
    device_name: String,
}

#[derive(Debug, Serialize)]
struct LoginResponse {
    token: String,
    device: DeviceBody,
    user: UserBody,
}

/// `POST /auth/login` `{email, password, device_name}` → 200 `{token, device, user}`. A wrong
/// email and a wrong password get the same answer, after the same work (R-3.8.4).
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
    Ok(axum::Json(LoginResponse {
        token: secret.expose().to_owned(),
        device: DeviceBody::new(&device, &device.id),
        user: UserBody::from(&user),
    }))
}

/// Password sign-in, for `POST /auth/login` and the OAuth sign-in page alike: the per-IP and
/// then the per-email limit (R-3.8.10), then the password checked with the same work whether or
/// not the account exists (R-3.8.4). The user when both match, `None` otherwise (a malformed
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
    AppState::limit(&state.inner.login_limit, &format!("ip:{ip}"))?;
    let Ok(email) = Email::parse(email) else {
        return Ok(None);
    };
    AppState::limit(
        &state.inner.login_limit,
        &format!("email:{}", email.as_str()),
    )?;
    let Some(password) = Password::presented(password) else {
        return Ok(None);
    };
    let found = state.db().user_by_email(&email).await?;
    let (user, stored) = match found {
        Some((user, hash)) => (Some(user), Some(hash)),
        None => (None, None),
    };
    let verified = password::verify(password, stored).await?;
    Ok(user.filter(|_| verified))
}

/// `POST /auth/logout` → 204; revokes the device token used.
pub(super) async fn logout(
    State(state): State<AppState>,
    auth: DeviceAuth,
) -> Result<StatusCode, ApiError> {
    state
        .db()
        .revoke_device(&auth.0.user.id, &auth.0.device_id, state.now())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /me` → `{user}`.
pub(super) async fn me(auth: DeviceAuth) -> impl IntoResponse {
    axum::Json(serde_json::json!({ "user": UserBody::from(&auth.0.user) }))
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
