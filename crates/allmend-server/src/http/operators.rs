// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operator's routes (R-3.8.23): every account on the server, who else runs it, who may sign
//! up, and disabling and removing accounts. For an operator's device token or session only; anyone else gets 404 `not_found`, as for a route that
//! isn't there: an agent token too, rather than the `user_token_required` that would say the
//! route exists.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use super::extract::{DeviceAuth, Json, Path};
use super::{ApiError, AppState};
use crate::clock::rfc3339;
use crate::config::SignupMode;
use crate::ids::UserId;

/// An account as the operator's Server page shows it.
#[derive(Debug, Serialize)]
struct AccountBody {
    id: String,
    email: String,
    created_at: String,
    operator: bool,
    disabled: bool,
    vaults_owned: i64,
    devices: i64,
    last_used_at: Option<String>,
}

/// The caller, when they are an operator; 404 for anyone else.
async fn operator(
    state: &AppState,
    auth: Result<DeviceAuth, ApiError>,
) -> Result<UserId, ApiError> {
    let auth = auth.map_err(|e| match e {
        ApiError::UserTokenRequired => ApiError::NotFound,
        e => e,
    })?;
    let id = auth.0.user.id;
    if state.db().is_operator(&id).await? {
        Ok(id)
    } else {
        Err(ApiError::NotFound)
    }
}

/// `GET /server/accounts` → `{accounts: [{id, email, created_at, operator, disabled,
/// vaults_owned, devices, last_used_at}]}`, oldest first.
pub(super) async fn accounts(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
) -> Result<impl IntoResponse, ApiError> {
    operator(&state, auth).await?;
    let accounts: Vec<AccountBody> = state
        .db()
        .list_accounts()
        .await?
        .into_iter()
        .map(|a| AccountBody {
            id: a.user.id.to_string(),
            email: a.user.email.as_str().to_owned(),
            created_at: rfc3339(a.user.created_at),
            operator: a.operator,
            disabled: a.disabled,
            vaults_owned: a.vaults_owned,
            devices: a.devices,
            last_used_at: a.last_used_at.map(rfc3339),
        })
        .collect();
    Ok(axum::Json(serde_json::json!({ "accounts": accounts })))
}

/// `PUT /server/accounts/{user_id}/operator` → 204: the account becomes an operator too (one
/// already is stays one); 404 `not_found` for no such account.
pub(super) async fn make_operator(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    on_account(&state, auth, &user_id, Change::MakeOperator).await
}

/// What an operator changes about another account.
#[derive(Debug, Clone, Copy)]
enum Change {
    MakeOperator,
    Disable,
    Enable,
    Remove,
}

/// The caller, checked to be an operator, changes the account `user_id` names → 204.
async fn on_account(
    state: &AppState,
    auth: Result<DeviceAuth, ApiError>,
    user_id: &str,
    change: Change,
) -> Result<StatusCode, ApiError> {
    let by = operator(state, auth).await?;
    let user = UserId::parse(user_id).ok_or(ApiError::NotFound)?;
    let (db, now) = (state.db(), state.now());
    let done = match change {
        Change::MakeOperator => {
            db.make_operator(&by, &user, now).await?;
            "operator added"
        }
        Change::Disable => {
            db.set_account_disabled(&by, &user, true, now).await?;
            "account disabled"
        }
        Change::Enable => {
            db.set_account_disabled(&by, &user, false, now).await?;
            "account enabled"
        }
        Change::Remove => {
            db.remove_account(&by, &user, now).await?;
            "account removed"
        }
    };
    tracing::info!(by_user_id = %by, user_id = %user, "{done}");
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /server/accounts/{user_id}/operator` → 204: the caller stops being an operator. Only
/// their own role (403 `forbidden` for another operator's); 409 `last_operator` for the last one,
/// so a server always has one.
pub(super) async fn stop_being_operator(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let me = operator(&state, auth).await?;
    if user_id != me.as_str() {
        return Err(ApiError::Forbidden);
    }
    state.db().stop_being_operator(&me, state.now()).await?;
    tracing::info!(user_id = %me, "operator stepped down");
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /server/accounts/{user_id}/disabled` → 204: the account can't sign in, and its device
/// tokens, sessions and agent tokens are refused (401) until it is enabled again; nothing of it is
/// removed. 404 `not_found` for no such account; 403 `forbidden` for the caller's own (another
/// operator does it, so the last operator who can sign in always stays one).
pub(super) async fn disable(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    on_account(&state, auth, &user_id, Change::Disable).await
}

/// `DELETE /server/accounts/{user_id}/disabled` → 204: the account is enabled again, its tokens
/// accepted as before. 404 `not_found` for no such account.
pub(super) async fn enable(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    on_account(&state, auth, &user_id, Change::Enable).await
}

/// `DELETE /server/accounts/{user_id}` → 204: the account goes, with its device tokens, sessions,
/// agent tokens, vault memberships and the invites it sent; history keeps naming it as it wrote.
/// 404 `not_found` for no such account; 403 `forbidden` for the caller's own; 409
/// `account_owner` while it is the account owner of a vault (R-3.8.15), until that vault
/// is transferred or deleted.
pub(super) async fn remove_account(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    on_account(&state, auth, &user_id, Change::Remove).await
}

/// Who may sign up, as the operator sets it: `open`, or `invite` (only with an invite, R-3.8.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SetSignup {
    Open,
    Invite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SignupBody {
    mode: SetSignup,
}

/// What to store for the mode the operator chose: nothing when it is the config file's, so the
/// config file's mode holds again (R-3.8.23).
fn to_store(chosen: SetSignup, config: SignupMode) -> Option<SignupMode> {
    let mode = match chosen {
        SetSignup::Open => SignupMode::Open,
        SetSignup::Invite => SignupMode::FirstUser,
    };
    (mode != config).then_some(mode)
}

/// `PUT /server/signup` `{mode: "open" | "invite"}` → 200 `{signup}`: who may sign up from now
/// on, as `GET /info` says it (R-3.8.20). Stored in the account database, it wins over the config
/// file's `[signup] mode` until it is set back to the config file's. The caller is checked before
/// the body is read, so anyone else gets the 404 a route that isn't there gets.
pub(super) async fn set_signup(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
    body: Result<Json<SignupBody>, ApiError>,
) -> Result<impl IntoResponse, ApiError> {
    let by = operator(&state, auth).await?;
    let Json(body) = body?;
    let stored = to_store(body.mode, state.inner.signup);
    state.db().set_signup_mode(&by, stored, state.now()).await?;
    tracing::info!(by_user_id = %by, mode = ?body.mode, "sign-up mode set");
    let signup = match body.mode {
        SetSignup::Open => "open",
        SetSignup::Invite => "invite",
    };
    Ok(axum::Json(serde_json::json!({ "signup": signup })))
}

#[cfg(test)]
mod tests {
    use super::*;

    // R-3.8.23: the config file's mode is never stored, so choosing it hands back to the file.
    #[test]
    fn the_config_file_s_mode_is_stored_as_none() {
        assert_eq!(
            to_store(SetSignup::Open, SignupMode::FirstUser),
            Some(SignupMode::Open)
        );
        assert_eq!(
            to_store(SetSignup::Invite, SignupMode::Open),
            Some(SignupMode::FirstUser)
        );
        assert_eq!(to_store(SetSignup::Open, SignupMode::Open), None);
        assert_eq!(to_store(SetSignup::Invite, SignupMode::FirstUser), None);
    }
}
