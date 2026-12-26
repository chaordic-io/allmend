// SPDX-License-Identifier: AGPL-3.0-or-later
//! A vault's own name as its server vault's (R-3.12.12, R-3.4.34; the product owner,
//! 2026-12-26): the name the app shows is the config's `name`, so an Upload under a name typed
//! names the vault so at once, and a vault opened from the server is named as the server lists
//! it. One implementation for the desktop shell and the web build.

use crate::history::Actor;
use crate::vault::{Vault, VaultError};

use super::SyncState;

/// Sets the vault's own name (its config's `name`) to `name` when it differs: a minimal edit of
/// that one key as the app, synced as every edit is. Nothing for an empty name or the same one.
///
/// # Errors
/// The config could not be read or written.
pub fn name_vault(vault: &Vault, name: &str) -> Result<(), VaultError> {
    if name.is_empty() || vault.config().name == name {
        return Ok(());
    }
    vault.edit_config_key("name", Some(name), &Actor::App)?;
    Ok(())
}

/// Names a vault opened from the server as the server lists it: a config written under another
/// name (the browser's own "Vault", a folder's, an Upload before this rule) showed that one
/// instead of the server's. Nothing for a member the server would refuse the edit to (a viewer,
/// as the server last told).
///
/// # Errors
/// The config could not be read or written.
pub fn name_as_listed(vault: &Vault, name: &str) -> Result<(), VaultError> {
    let viewer = SyncState::load(vault.fs().as_ref())
        .ok()
        .and_then(|state| state.role)
        .is_some_and(|role| !role.can_write());
    if viewer {
        return Ok(());
    }
    name_vault(vault, name)
}
