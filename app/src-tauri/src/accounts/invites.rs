// SPDX-License-Identifier: AGPL-3.0-or-later
//! A vault's invites in the desktop shell (R-3.8.8, R-3.8.22;
//! docs/proposals/open-vaults-and-unknown-projects.md, task 06): Settings → People asks, for an
//! open vault that syncs, whether this account owns it on its server and the open invites, makes
//! an invite (the link shown once) and withdraws one. The requests are
//! `vault_core::sync::account`'s; the certificate rules are the shell's (R-3.4.33). Nothing of an
//! invite is kept on this computer.

use tauri::{AppHandle, Runtime, State};
use vault_core::sync::Remote;
use vault_core::sync::account::{CreatedInvite, VaultInvites};

use super::{Accounts, AccountsError, Connection, blocking, then_sync};
use crate::core::Vaults;

/// The server and server vault the open vault `vault` syncs with.
///
/// # Errors
/// `notFound` for a vault that is not open; `vaultIo`; `notConnected` for one that does not sync.
fn vault_remote(vaults: &Vaults, vault: &str) -> Result<Remote, AccountsError> {
    let open = vaults
        .get(vault)
        .map_err(|e| AccountsError::new("notFound", e.message.clone()))?;
    Remote::load(open.session().vault().fs().as_ref())
        .map_err(|e| AccountsError::new("vaultIo", e.to_string()))?
        .ok_or_else(|| AccountsError::new("notConnected", "this vault does not sync"))
}

/// Whether this account owns the open vault `vault` on its server (the role the server gives
/// it), and for an owner its open invites, newest first (`GET /vaults/{id}/invites`).
///
/// # Errors
/// `notFound`, `vaultIo`, `notConnected` for the vault; `notSignedIn`; `signedOut`;
/// `certificate`; `unavailable` (offline); `refused` for anything else the server refuses.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_vault_invites<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
) -> Result<VaultInvites, AccountsError> {
    let remote = vault_remote(&vaults, &vault)?;
    let store = accounts.store();
    let result = blocking(|| {
        Connection::open(store, &remote.server)?
            .signed(|api, token| api.vault_invites(token, &remote.vault_id))
    });
    then_sync(&app, &remote.server, false, result)
}

/// Invites `email` as `role` (`editor` or `viewer`) to the open vault `vault`'s server vault,
/// valid for the server's default 7 days (R-3.8.8): the invite and its link, shown once.
///
/// # Errors
/// As [`accounts_vault_invites`]; `refused` with the server's code `already_member`,
/// `invite_pending`, `forbidden` (not an owner) or `validation_failed` (field `email` or
/// `role`); `refused` with field `quota` for the vault's member quota (R-3.8.21).
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_invite<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
    email: String,
    role: String,
) -> Result<CreatedInvite, AccountsError> {
    let remote = vault_remote(&vaults, &vault)?;
    let store = accounts.store();
    let result = blocking(|| {
        Connection::open(store, &remote.server)?
            .signed(|api, token| api.create_invite(token, &remote.vault_id, &email, &role))
    });
    then_sync(&app, &remote.server, false, result)
}

/// Withdraws the open invite `invite_id` of the open vault `vault`'s server vault (R-3.8.8).
///
/// # Errors
/// As [`accounts_vault_invites`]; `refused` with the server's code `not_found` for no such open
/// invite, `forbidden` for an account that is not an owner.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_revoke_invite<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
    invite_id: String,
) -> Result<(), AccountsError> {
    let remote = vault_remote(&vaults, &vault)?;
    let store = accounts.store();
    let result = blocking(|| {
        Connection::open(store, &remote.server)?
            .signed(|api, token| api.revoke_invite(token, &remote.vault_id, &invite_id))
    });
    then_sync(&app, &remote.server, false, result)
}
