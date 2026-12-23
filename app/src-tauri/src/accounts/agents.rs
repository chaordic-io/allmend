// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent tokens in the desktop shell (docs/proposals/app-sync.md §3.13a, §3.17; R-3.6.78):
//! Settings → Agents lists the account's agent tokens on each server and revokes them (§Q11 (a),
//! R-3.8.7), and Connect issues a local agent its own token, kept beside the account for that
//! agent's pushes (§Q22 (b), R-3.4.36). The requests and the keeping are
//! `vault_core::sync::account`'s, as the CLI's; the certificate rules are the shell's (R-3.4.33).

use std::collections::BTreeMap;

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};
use vault_core::sync::Remote;
use vault_core::sync::account::{
    self, AccountApi, AgentToken, AgentTokenError, KeptAgent, agent_token_name_ok,
};

use super::{Accounts, AccountsError, Connection, blocking, credentials, store_error, then_sync};
use crate::core::Vaults;

/// An agent token as Settings → Agents lists it: the server's, with whether this computer keeps
/// it for a local agent's pushes and whether the server refused it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTokenView {
    /// The token's id on the server.
    pub id: String,
    /// Its name, the agent's.
    pub name: String,
    /// `viewer` or `editor`.
    pub role: String,
    /// The server vaults it reaches.
    pub vault_ids: Vec<String>,
    /// When it was created (RFC 3339); `None` for one only this computer still lists.
    pub created_at: Option<String>,
    /// When it was last used (RFC 3339), if ever.
    pub last_used_at: Option<String>,
    /// This computer pushes its agent's work with it (R-3.4.36).
    pub kept_here: bool,
    /// Kept here, and the server no longer takes it (revoked, or its role may not write): the
    /// agent's pushes wait until it is renewed in Connect or its use is stopped.
    pub refused: bool,
}

impl AgentTokenView {
    fn kept(kept: KeptAgent) -> Self {
        Self {
            id: kept.token_id,
            name: kept.name,
            role: kept.role,
            vault_ids: kept.vault_ids,
            created_at: None,
            last_used_at: None,
            kept_here: true,
            refused: kept.refused,
        }
    }
}

/// The server's tokens `listed`, with what this computer keeps (`kept`): each listed token
/// marked as kept here, with its refusal, when its id is; then each kept one the server no
/// longer lists, as refused (it was revoked elsewhere). The server's order, then the kept ones
/// by name.
fn marked(listed: Vec<AgentToken>, kept: &BTreeMap<String, KeptAgent>) -> Vec<AgentTokenView> {
    let mut gone: Vec<&KeptAgent> = kept
        .values()
        .filter(|k| !listed.iter().any(|t| t.id == k.token_id))
        .collect();
    gone.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out: Vec<AgentTokenView> = listed
        .into_iter()
        .map(|token| {
            let here = kept.values().find(|k| k.token_id == token.id);
            AgentTokenView {
                id: token.id,
                name: token.name,
                role: token.role,
                vault_ids: token.vault_ids,
                created_at: Some(token.created_at),
                last_used_at: token.last_used_at,
                kept_here: here.is_some(),
                refused: here.is_some_and(|k| k.refused),
            }
        })
        .collect();
    out.extend(gone.into_iter().map(|k| AgentTokenView {
        refused: true,
        ..AgentTokenView::kept(k.clone())
    }));
    out
}

/// Runs `call` with this computer's sign-in to the connection's server, its failures worded as
/// the other account commands' are.
fn agent_call<T>(
    connection: &Connection,
    call: impl FnOnce(&AccountApi, &str) -> Result<T, AgentTokenError>,
) -> Result<T, AccountsError> {
    let creds = credentials(&connection.store, connection.server())?;
    call(&connection.api, &creds.token).map_err(|e| match e {
        AgentTokenError::Api(failure) => connection.refusal(&creds.token, failure),
        AgentTokenError::Store(failure) => store_error(&failure),
        AgentTokenError::Name(_) => AccountsError::new("invalid", e.to_string()).on("agent"),
        AgentTokenError::Role(_) => AccountsError::new("invalid", e.to_string()).on("role"),
    })
}

/// The account's agent tokens on `server` (`GET /agent-tokens`, R-3.8.7), each marked when this
/// computer keeps it for a local agent (R-3.4.36), and the kept ones the server no longer lists.
///
/// # Errors
/// `notSignedIn`; `signedOut` when the server no longer takes this computer's sign-in;
/// `certificate`; `unavailable`; `io` when `accounts.json` cannot be read.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_agent_tokens<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
) -> Result<Vec<AgentTokenView>, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store.clone(), &server)?;
        let listed = connection.signed(AccountApi::agent_tokens)?;
        let kept = store
            .agents(connection.server())
            .map_err(|e| store_error(&e))?;
        Ok(marked(listed, &kept))
    });
    then_sync(&app, &server, false, result)
}

/// Revokes the agent token `id` on `server` (R-3.8.7, §Q11 (a)). One this computer keeps for a
/// local agent stays kept, refused, so that agent's work waits rather than going as vouched for
/// by this device (R-3.4.36).
///
/// # Errors
/// As [`accounts_agent_tokens`]; `refused` for a token the account may not revoke.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_revoke_agent_token<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    id: String,
) -> Result<(), AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store.clone(), &server)?;
        agent_call(&connection, |api, token| {
            account::revoke_agent_token(&store, api, token, &id)
        })
    });
    then_sync(&app, &server, false, result)
}

/// Connect's option for a local agent on a vault that syncs (§3.17, §Q22 (b); R-3.4.36): issues
/// `agent` its own token on the vault's server, for its server vault, `viewer` when
/// `read_only`, else `editor`, and keeps it beside the account; the vault's sync then pushes
/// that agent's work with it. Also renews a refused one. The vault's rounds start again, so
/// work that waited for the agent's sign-in goes now.
///
/// # Errors
/// `notFound` for a vault that is not open; `notConnected` for one that does not sync;
/// `invalid` (field `agent`) for a name a token cannot have; as [`accounts_agent_tokens`] for the
/// server; `refused` (server code `token_name_taken`) when the account has another token with
/// the name.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_issue_agent_token<R: Runtime>(
    app: AppHandle<R>,
    vaults: State<'_, Vaults>,
    accounts: State<'_, Accounts>,
    vault: String,
    agent: String,
    read_only: bool,
) -> Result<AgentTokenView, AccountsError> {
    let open = vaults
        .get(&vault)
        .map_err(|e| AccountsError::new("notFound", e.message.clone()))?;
    let remote = Remote::load(open.session().vault().fs().as_ref())
        .map_err(|e| AccountsError::new("vaultIo", e.to_string()))?
        .ok_or_else(|| AccountsError::new("notConnected", "this vault does not sync"))?;
    if !agent_token_name_ok(&agent) {
        return Err(AccountsError::new(
            "invalid",
            "an agent token's name is 1 to 64 of A-Z, a-z, 0-9, '.', '-' and '_'",
        )
        .on("agent"));
    }
    let role = if read_only { "viewer" } else { "editor" };
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store.clone(), &remote.server)?;
        agent_call(&connection, |api, token| {
            account::issue_agent_token(&store, api, token, &remote.vault_id, &agent, role)
        })
    });
    then_sync(&app, &remote.server, true, result).map(AgentTokenView::kept)
}

/// Stops using the token kept for `agent` on `server` (R-3.4.36): the server revokes it (a token
/// already gone counts), this computer forgets it, and this device vouches for the agent's
/// pushes again (R-3.9.14); work that waited goes now. Returns whether the server was told.
///
/// # Errors
/// `notSignedIn`; `io` when it cannot be forgotten; as [`accounts_agent_tokens`] for the server
/// address.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_forget_agent_token<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    agent: String,
) -> Result<bool, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store.clone(), &server)?;
        let creds = credentials(&store, connection.server())?;
        account::forget_agent_token(&store, &connection.api, &creds.token, &agent)
            .map_err(|e| store_error(&e))
    });
    then_sync(&app, &server, true, result)
}

/// Connect cancelled, or its own sign-in unticked, after it replaced the token `agent` had
/// (R-3.6.78; assumed 2026-12-23, not confirmed): gives the agent back a token with the `role`
/// and the server vaults `vault_ids` it had before, so the dialog never leaves it with more
/// access; one that already has them is kept as it is. The vault's rounds start again.
///
/// # Errors
/// `invalid` (field `agent` or `role`); as [`accounts_agent_tokens`] for the server; `refused`
/// (403 `forbidden`) when the account may give an agent a token in none of the vaults any more.
#[tauri::command(async)]
#[allow(clippy::needless_pass_by_value)] // Tauri passes its arguments by value.
pub fn accounts_restore_agent_token<R: Runtime>(
    app: AppHandle<R>,
    accounts: State<'_, Accounts>,
    server: String,
    agent: String,
    role: String,
    vault_ids: Vec<String>,
) -> Result<AgentTokenView, AccountsError> {
    let store = accounts.store();
    let result = blocking(|| {
        let connection = Connection::open(store.clone(), &server)?;
        agent_call(&connection, |api, token| {
            account::restore_agent_token(&store, api, token, &agent, &role, &vault_ids)
        })
    });
    then_sync(&app, &server, true, result).map(AgentTokenView::kept)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn token(id: &str, name: &str) -> AgentToken {
        AgentToken {
            id: id.to_owned(),
            name: name.to_owned(),
            role: "editor".to_owned(),
            created_at: "2026-12-23T00:00:00Z".to_owned(),
            last_used_at: None,
            vault_ids: vec!["v1".to_owned()],
        }
    }

    fn kept(id: &str, name: &str, refused: bool) -> (String, KeptAgent) {
        (
            name.to_lowercase(),
            KeptAgent {
                name: name.to_owned(),
                token_id: id.to_owned(),
                role: "editor".to_owned(),
                vault_ids: vec!["v1".to_owned()],
                refused,
                other: BTreeMap::new(),
            },
        )
    }

    /// R-3.4.36, §Q11 (a): the server's tokens in its order, those kept here marked (with their
    /// refusal), then the kept ones the server no longer lists, as refused, by name.
    #[test]
    fn r_3_4_36_settings_lists_the_server_s_tokens_and_the_ones_kept_here() {
        let listed = vec![
            token("t1", "ci"),
            token("t2", "claude"),
            token("t3", "codex"),
        ];
        let here: BTreeMap<String, KeptAgent> = [
            kept("t2", "claude", false),
            kept("t3", "codex", true),
            kept("t9", "zed", false),
            kept("t8", "aider", false),
        ]
        .into_iter()
        .collect();
        let shown = marked(listed, &here);
        let summary: Vec<(&str, bool, bool, bool)> = shown
            .iter()
            .map(|v| {
                (
                    v.name.as_str(),
                    v.kept_here,
                    v.refused,
                    v.created_at.is_some(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("ci", false, false, true),
                ("claude", true, false, true),
                ("codex", true, true, true),
                ("aider", true, true, false),
                ("zed", true, true, false),
            ]
        );
        let json = serde_json::to_value(&shown[1]).unwrap();
        assert_eq!(json["keptHere"], true);
        assert_eq!(json["vaultIds"], serde_json::json!(["v1"]));
    }
}
