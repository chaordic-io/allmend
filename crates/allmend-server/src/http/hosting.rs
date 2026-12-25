// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a server offers, for the apps (docs/proposals/app-sync.md §3.16): `GET /info` (R-3.8.20)
//! and the discovery document `/.well-known/allmend` (R-3.8.22). Both need no sign-in and tell
//! nothing about any account.

use axum::extract::State;
use axum::response::IntoResponse;

use super::{ApiError, AppState};
use crate::config::SignupMode;

/// Who may create an account now (R-3.8.2), as `GET /info` says it.
fn signup(mode: SignupMode, first_user_claimed: bool) -> &'static str {
    match (mode, first_user_claimed) {
        (SignupMode::Open, _) => "open",
        // The operator's own account is still to be made: anyone may make it, once.
        (SignupMode::FirstUser, false) => "first-user",
        (SignupMode::FirstUser, true) => "invite",
    }
}

/// `GET /info` → `{name, url, signup, sign_in, limits}` (R-3.8.20): the server's name, its public
/// URL, who may sign up (`open`, `first-user` or `invite`), the ways to sign in, and the limits
/// an account meets here (`vaults_per_account`, `members_per_vault` and `storage_per_account`,
/// in bytes, null for none, and `file_bytes`, the largest file a vault takes).
pub(super) async fn info(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let mode = state.signup_mode().await?;
    let claimed = match mode {
        SignupMode::Open => true,
        SignupMode::FirstUser => state.db().first_user_claimed().await?,
    };
    let quotas = state.quotas();
    Ok(axum::Json(serde_json::json!({
        "name": state.inner.name,
        "url": state.public_url().trim_end_matches('/'),
        "signup": signup(mode, claimed),
        // Local passwords only so far (SPEC 3.8); OIDC providers join this list.
        "sign_in": ["password"],
        "limits": {
            "vaults_per_account": quotas.vaults_per_account,
            "members_per_vault": quotas.members_per_vault,
            "storage_per_account": quotas.storage_per_account,
            "file_bytes": state.inner.max_blob_bytes,
        },
    })))
}

/// `GET /.well-known/allmend` → `{server}` (R-3.8.22): this server's public URL. A company
/// publishes the same document on its own domain (a copy, a redirect or a proxy to this one), so
/// an app given an email address or a domain there finds its server.
pub(super) async fn well_known(State(state): State<AppState>) -> impl IntoResponse {
    axum::Json(serde_json::json!({ "server": state.public_url().trim_end_matches('/') }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // R-3.8.20 with R-3.8.2: a first-user server is open until its first account, then by invite.
    #[test]
    fn signup_is_said_as_it_is_now() {
        assert_eq!(signup(SignupMode::Open, false), "open");
        assert_eq!(signup(SignupMode::Open, true), "open");
        assert_eq!(signup(SignupMode::FirstUser, false), "first-user");
        assert_eq!(signup(SignupMode::FirstUser, true), "invite");
    }
}
