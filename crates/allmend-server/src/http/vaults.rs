// SPDX-License-Identifier: AGPL-3.0-or-later
//! Vaults and their members (R-2.1, R-2.3, R-2.5, R-2.8, R-3.8.12).

use axum::extract::State;

use super::extract::Path;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};

use super::extract::{DeviceAuth, Json, VaultCaller, display_name};
use super::{ApiError, AppState};
use crate::authz::{Action, DeletedVaultFacts, Role, Subject};
use crate::clock::rfc3339;
use crate::db::{Member, Vault};
use crate::handle::Handle;
use crate::ids::{UserId, VaultId};

/// A vault as the API shows it, with the caller's role.
#[derive(Debug, Serialize)]
pub(super) struct VaultBody {
    id: String,
    name: String,
    role: Role,
    /// The user whose account the vault belongs to (R-3.8.15).
    account_owner_id: String,
    created_at: String,
}

impl VaultBody {
    pub(super) fn new(v: &Vault, role: Role) -> Self {
        Self {
            id: v.id.to_string(),
            name: v.name.clone(),
            role,
            account_owner_id: v.owner_id.to_string(),
            created_at: rfc3339(v.created_at),
        }
    }
}

/// A member as the API shows it. The email is shown to owners only.
#[derive(Debug, Serialize)]
pub(super) struct MemberBody {
    user_id: String,
    handle: String,
    role: Role,
    joined_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    email: Option<String>,
}

impl MemberBody {
    pub(super) fn new(m: &Member, show_email: bool) -> Self {
        Self {
            user_id: m.user_id.to_string(),
            handle: m.handle.as_str().to_owned(),
            role: m.role,
            joined_at: rfc3339(m.joined_at),
            email: show_email.then(|| m.email.as_str().to_owned()),
        }
    }
}

fn role_of(subject: &Subject) -> Role {
    match subject {
        Subject::User {
            role: Some(role), ..
        } => *role,
        // Only reached after a grant, which members alone get.
        _ => Role::Viewer,
    }
}

/// `GET /vaults` → `{vaults: [{id, name, role, account_owner_id, created_at}]}`: the caller's vaults.
pub(super) async fn list(
    State(state): State<AppState>,
    auth: DeviceAuth,
) -> Result<impl IntoResponse, ApiError> {
    let vaults = state.db().list_vaults(&auth.0.user.id).await?;
    let body: Vec<_> = vaults
        .iter()
        .map(|v| VaultBody::new(&v.vault, v.role))
        .collect();
    Ok(axum::Json(serde_json::json!({ "vaults": body })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NameRequest {
    name: String,
}

/// `POST /vaults` `{name}` → 201 `{vault}`; the caller becomes its owner.
pub(super) async fn create(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Json(body): Json<NameRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let name = display_name("name", &body.name)?;
    let user = &auth.0.user;
    // A full account is refused before the store is touched (R-3.8.21); the account record
    // below counts again under the account's lock, so racing creations never pass the quota.
    let max_vaults = state.quotas().vaults_per_account;
    crate::db::Quota::VaultsPerAccount
        .check(max_vaults, state.db().owned_vault_count(&user.id).await?)?;
    // The store first: if it fails there is no account record, so no half-made vault (R-3.9.1).
    let id = VaultId::random();
    state.sync().create_vault(&id, state.now()).await?;
    let created = state
        .db()
        .create_vault(
            &id,
            &user.id,
            &name,
            &Handle::from_email(&user.email),
            max_vaults,
            state.now(),
        )
        .await;
    let vault = match created {
        Ok(vault) => vault,
        Err(e) => {
            // No account record (a creation that lost the race for the quota, or a failed
            // database): the store vault goes too, as nothing would ever point to or purge it.
            if let Err(purge) = state.sync().purge_vault(&id).await {
                tracing::error!(vault_id = %id, error = %purge, "a refused vault creation left its store vault");
            }
            return Err(e.into());
        }
    };
    tracing::info!(vault_id = %vault.id, "vault created");
    Ok((
        StatusCode::CREATED,
        axum::Json(serde_json::json!({ "vault": VaultBody::new(&vault, Role::Owner) })),
    ))
}

/// `GET /vaults/{vault_id}` → `{vault}`.
pub(super) async fn show(
    State(state): State<AppState>,
    caller: VaultCaller,
) -> Result<impl IntoResponse, ApiError> {
    vault_response(&state, &caller).await
}

/// `{vault}` as the caller sees it.
async fn vault_response(
    state: &AppState,
    caller: &VaultCaller,
) -> Result<axum::Json<serde_json::Value>, ApiError> {
    let vault = state.db().vault(&caller.authorize(Action::Read)?).await?;
    Ok(axum::Json(
        serde_json::json!({ "vault": VaultBody::new(&vault, role_of(&caller.subject)) }),
    ))
}

/// `PATCH /vaults/{vault_id}` `{name}` → `{vault}` (owner).
pub(super) async fn rename(
    State(state): State<AppState>,
    caller: VaultCaller,
    Json(body): Json<NameRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let name = display_name("name", &body.name)?;
    let grant = caller.authorize(Action::Rename)?;
    state.db().rename_vault(&grant, &name, state.now()).await?;
    vault_response(&state, &caller).await
}

/// `DELETE /vaults/{vault_id}` → 204 (owner).
pub(super) async fn delete(
    State(state): State<AppState>,
    caller: VaultCaller,
) -> Result<StatusCode, ApiError> {
    let grant = caller.authorize(Action::Delete)?;
    state.db().delete_vault(&grant, state.now()).await?;
    tracing::info!(vault_id = %grant.vault_id(), "vault deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /vaults/{vault_id}/restore` → `{vault}`: brings a deleted vault back (R-3.8.12), for
/// its account owner only and only until its purge, `[gc] deleted_vault_days` after the
/// deletion. Anyone else, a vault that is not deleted and one past that answer 404 `not_found`,
/// as a vault that does not exist does (R-2.7).
pub(super) async fn restore(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Path(vault_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let vault_id = VaultId::parse(&vault_id).ok_or(ApiError::NotFound)?;
    let deleted = state
        .db()
        .deleted_vault(&vault_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let keep = state.deleted_vault_keep_secs();
    let facts = DeletedVaultFacts {
        vault_id: &deleted.vault.id,
        account_owner: &deleted.vault.owner_id,
        deleted_at: deleted.deleted_at,
        purge_started: deleted.purge_started,
    };
    let grant = crate::authz::authorize_restore(&facts, &auth.0.user.id, state.now(), keep)?;
    let max_vaults = state.quotas().vaults_per_account;
    let vault = state
        .db()
        .restore_vault(&grant, keep, max_vaults, state.now())
        .await?;
    tracing::info!(vault_id = %vault.id, "vault restored");
    // The account owner is always an owner of the vault (R-3.8.15).
    Ok(axum::Json(
        serde_json::json!({ "vault": VaultBody::new(&vault, Role::Owner) }),
    ))
}

/// `GET /vaults/{vault_id}/members` → `{members: [{user_id, handle, role, joined_at, email?}]}`.
pub(super) async fn list_members(
    State(state): State<AppState>,
    caller: VaultCaller,
) -> Result<impl IntoResponse, ApiError> {
    let members = state
        .db()
        .list_members(&caller.authorize(Action::Read)?)
        .await?;
    let show_email = caller.allows(&Action::SeeMemberEmails);
    let body: Vec<_> = members
        .iter()
        .map(|m| MemberBody::new(m, show_email))
        .collect();
    Ok(axum::Json(serde_json::json!({ "members": body })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RoleRequest {
    role: Role,
}

/// `PATCH /vaults/{vault_id}/members/{user_id}` `{role}` → `{member}` (owner; the last owner
/// cannot be demoted).
pub(super) async fn change_role(
    State(state): State<AppState>,
    caller: VaultCaller,
    Path((_, user_id)): Path<(String, String)>,
    Json(body): Json<RoleRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::ChangeRole)?;
    let user_id = UserId::parse(&user_id).ok_or(ApiError::NotFound)?;
    let member = state
        .db()
        .change_role(&grant, &user_id, body.role, state.now())
        .await?;
    Ok(axum::Json(
        serde_json::json!({ "member": MemberBody::new(&member, true) }),
    ))
}

/// `DELETE /vaults/{vault_id}/members/{user_id}` → 204 (owner; the last owner cannot be removed).
pub(super) async fn remove_member(
    State(state): State<AppState>,
    caller: VaultCaller,
    Path((_, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let grant = caller.authorize(Action::RemoveMember)?;
    let user_id = UserId::parse(&user_id).ok_or(ApiError::NotFound)?;
    state
        .db()
        .remove_member(&grant, &user_id, state.now())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TransferRequest {
    user_id: String,
}

/// `POST /vaults/{vault_id}/transfer` `{user_id}` → `{vault}`: moves the vault's account to
/// another owner (R-3.8.15; the current account owner only).
pub(super) async fn transfer(
    State(state): State<AppState>,
    caller: VaultCaller,
    Json(body): Json<TransferRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let grant = caller.authorize(Action::ChangeRole)?;
    let to = UserId::parse(&body.user_id).ok_or(ApiError::NotFound)?;
    let max_vaults = state.quotas().vaults_per_account;
    let vault = state
        .db()
        .transfer_vault(&grant, &to, max_vaults, state.now())
        .await?;
    tracing::info!(vault_id = %vault.id, "vault transferred");
    Ok(axum::Json(
        serde_json::json!({ "vault": VaultBody::new(&vault, role_of(&caller.subject)) }),
    ))
}
