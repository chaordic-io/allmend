// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server's agent tokens as the desktop app asks for them (R-3.8.7; docs/proposals/app-sync.md
//! §3.17, §Q22 (b), §Q11 (a)): listing and revoking the account's tokens (Settings → Agents), and
//! issuing one for a local agent, kept on this computer for that agent's pushes (R-3.4.36).

use std::collections::BTreeMap;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::agents::{KeptAgent, agent_token_name_ok};
use super::api::{AccountApi, ApiFailure};
use super::{AccountError, AccountStore};

/// An agent token of the account, as `GET /agent-tokens` lists it (R-3.8.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct AgentToken {
    /// The token's id.
    pub id: String,
    /// Its name, the agent's (`agent:<name>` in history).
    pub name: String,
    /// `viewer` or `editor`.
    pub role: String,
    /// When it was created (RFC 3339).
    pub created_at: String,
    /// When it was last used (RFC 3339), if ever.
    pub last_used_at: Option<String>,
    /// The server vaults it is scoped to.
    pub vault_ids: Vec<String>,
}

#[derive(Deserialize)]
struct AgentTokens {
    agent_tokens: Vec<AgentToken>,
}

#[derive(Deserialize)]
struct Created {
    agent_token: AgentToken,
    token: String,
}

impl AccountApi {
    /// `GET /agent-tokens` (R-3.8.7): the account's own active agent tokens.
    ///
    /// # Errors
    /// As [`super::send_json`]; [`ApiFailure::Protocol`] when the answer is not a token list.
    pub fn agent_tokens(&self, token: &str) -> Result<Vec<AgentToken>, ApiFailure> {
        let v = self.send(Method::GET, "/agent-tokens", Some(token), None)?;
        serde_json::from_value::<AgentTokens>(v)
            .map(|t| t.agent_tokens)
            .map_err(|e| ApiFailure::Protocol(e.to_string()))
    }

    /// `POST /agent-tokens` (R-3.8.7): a new agent token named `name` with `role` in
    /// `vault_ids`, and its secret, which the server shows only now.
    ///
    /// # Errors
    /// As [`super::send_json`] (a name in use is 409 `token_name_taken`); [`ApiFailure::Protocol`]
    /// when the answer is not the token.
    pub fn create_agent_token(
        &self,
        token: &str,
        name: &str,
        role: &str,
        vault_ids: &[String],
    ) -> Result<(AgentToken, String), ApiFailure> {
        let body = json!({ "name": name, "role": role, "vault_ids": vault_ids });
        let v = self.send(Method::POST, "/agent-tokens", Some(token), Some(&body))?;
        serde_json::from_value::<Created>(v)
            .map(|c| (c.agent_token, c.token))
            .map_err(|e| ApiFailure::Protocol(e.to_string()))
    }

    /// `DELETE /agent-tokens/{id}` (R-3.8.7): revokes the agent token `id` in every vault of its
    /// scope.
    ///
    /// # Errors
    /// As [`super::send_json`]: 404 for a token that is gone or not the caller's to revoke.
    pub fn delete_agent_token(&self, token: &str, id: &str) -> Result<(), ApiFailure> {
        // Only an id the server could have made reaches the path.
        super::hosting::path_segment(id, "agent token")?;
        self.send(
            Method::DELETE,
            &format!("/agent-tokens/{id}"),
            Some(token),
            None,
        )
        .map(drop)
    }
}

/// Why an agent token could not be issued, revoked or kept.
#[derive(Debug, thiserror::Error)]
pub enum AgentTokenError {
    /// The agent's name cannot be a token's (R-3.8.7: 1 to 64 of `A-Z a-z 0-9 . - _`).
    #[error("`{0}` cannot name an agent token: 1 to 64 of A-Z, a-z, 0-9, '.', '-' and '_'")]
    Name(String),
    /// The role is not `viewer` or `editor`.
    #[error("the role must be viewer or editor, not `{0}`")]
    Role(String),
    /// The server refused or could not be reached.
    #[error(transparent)]
    Api(#[from] ApiFailure),
    /// The token could not be kept, or `accounts.json` read.
    #[error(transparent)]
    Store(#[from] AccountError),
}

/// Whether the server's answer says the token is gone already (404): revoked, or never there.
fn gone(e: &ApiFailure) -> bool {
    matches!(e, ApiFailure::Refused { status: 404, .. })
}

/// The most vaults one agent token reaches (the server's limit, R-3.8.7).
const MAX_SCOPE: usize = 50;

/// The scope of the token that replaces `old`'s for `vault_id`: `vault_id`, then the vaults of
/// `old`'s scope the account may still give an agent a token for (it is an owner or editor
/// there, R-2.4), up to the server's limit. A vault the account left, or one deleted, or one
/// where it is now a viewer, drops out, so it never makes the server refuse the whole scope.
///
/// # Errors
/// The vaults cannot be listed; the account may not give an agent a token in `vault_id` itself
/// (403 `forbidden`, as the server would answer), so the old token is not revoked for nothing.
fn renewed_scope(
    api: &AccountApi,
    device_token: &str,
    vault_id: &str,
    old: &KeptAgent,
) -> Result<Vec<String>, ApiFailure> {
    let may: Vec<String> = api
        .vaults(device_token)?
        .into_iter()
        .filter(|v| v.role == "owner" || v.role == "editor")
        .map(|v| v.id)
        .collect();
    if !may.iter().any(|v| v == vault_id) {
        return Err(ApiFailure::Refused {
            status: 403,
            code: "forbidden".to_owned(),
            message: "this account may not give an agent a token in this vault".to_owned(),
            field: None,
            paths: Vec::new(),
        });
    }
    Ok(merged_scope(vault_id, &old.vault_ids, &may))
}

/// `vault_id`, then the vaults of `old` that are in `may`, each once, up to [`MAX_SCOPE`].
fn merged_scope(vault_id: &str, old: &[String], may: &[String]) -> Vec<String> {
    let mut scope = vec![vault_id.to_owned()];
    for v in old {
        if scope.len() < MAX_SCOPE && may.contains(v) && !scope.contains(v) {
            scope.push(v.clone());
        }
    }
    scope
}

/// Refuses a name a token cannot have and a role other than `viewer` or `editor` (R-3.8.7),
/// before anything is asked of the server.
fn token_name_and_role(agent: &str, role: &str) -> Result<(), AgentTokenError> {
    if !agent_token_name_ok(agent) {
        return Err(AgentTokenError::Name(agent.to_owned()));
    }
    if role != "viewer" && role != "editor" {
        return Err(AgentTokenError::Role(role.to_owned()));
    }
    Ok(())
}

/// Issues the local agent `agent` its own token on `api`'s server for the server vault
/// `vault_id` with `role`, and keeps it on this computer for that agent's pushes (R-3.4.36;
/// docs/proposals/app-sync.md §3.17, §Q22 (b)). `device_token` is this computer's sign-in.
///
/// One token per agent and server: a token kept for the agent that already reaches the vault
/// with the role, and is not refused, is kept as it is; any other is revoked first (a name is
/// unique among the account's active tokens, R-3.8.7) and the new one reaches its vaults and this
/// one, as far as the account may still give an agent a token there (`renewed_scope`); a vault
/// where it may not is refused before the old token is revoked. When the new one then cannot be
/// made, the old one stays kept but refused, so the agent's pushes are refused rather than
/// vouched for until it is renewed or forgotten. A new token that cannot be kept is revoked again
/// (best effort).
///
/// # Errors
/// [`AgentTokenError::Name`], [`AgentTokenError::Role`]; the server's refusal (a name the account
/// uses for another token is 409 `token_name_taken`); a store that cannot keep it.
pub fn issue_agent_token(
    store: &AccountStore,
    api: &AccountApi,
    device_token: &str,
    vault_id: &str,
    agent: &str,
    role: &str,
) -> Result<KeptAgent, AgentTokenError> {
    token_name_and_role(agent, role)?;
    let server = api.server();
    let before = store.agent(server, agent)?;
    let mut vault_ids = vec![vault_id.to_owned()];
    if let Some(old) = &before {
        let usable = store.agent_secret(server, agent).is_some();
        if !old.refused && old.role == role && old.vault_ids.iter().any(|v| v == vault_id) && usable
        {
            return Ok(old.clone());
        }
        vault_ids = renewed_scope(api, device_token, vault_id, old)?;
    }
    replace_agent_token(store, api, device_token, agent, role, &vault_ids, before)
}

/// Issues an agent in the cloud its own token (R-3.6.78, connect by URL; product owner
/// 2026-12-25): named `agent`, with `role` in the server vault `vault_id`, for a hosted agent
/// that cannot sign in through OAuth. The secret is returned to be shown once and is never kept on
/// this computer; nothing pushes with it here. A name the account uses for another token is the
/// server's 409 `token_name_taken`; no token is revoked or replaced.
///
/// # Errors
/// [`AgentTokenError::Name`], [`AgentTokenError::Role`] before the server is asked; the server's
/// refusal.
pub fn issue_cloud_agent_token(
    api: &AccountApi,
    device_token: &str,
    vault_id: &str,
    agent: &str,
    role: &str,
) -> Result<(AgentToken, String), AgentTokenError> {
    token_name_and_role(agent, role)?;
    Ok(api.create_agent_token(device_token, agent, role, &[vault_id.to_owned()])?)
}

/// Gives the local agent `agent` back the token it had before Connect replaced it (R-3.6.78;
/// assumed 2026-12-23, not confirmed): a token with `role` reaching `vault_ids`, as far as the
/// account may still give an agent a token there (an owner or editor, R-2.4), so a Connect that
/// was cancelled never leaves the agent with more access than it had. The token kept for it now
/// is kept as it is when it already has that role and exactly those vaults and is not refused;
/// otherwise it is revoked and replaced as [`issue_agent_token`] replaces one.
///
/// # Errors
/// As [`issue_agent_token`]; 403 `forbidden` when the account may give an agent a token in none
/// of `vault_ids` any more (nothing is revoked then).
pub fn restore_agent_token(
    store: &AccountStore,
    api: &AccountApi,
    device_token: &str,
    agent: &str,
    role: &str,
    vault_ids: &[String],
) -> Result<KeptAgent, AgentTokenError> {
    token_name_and_role(agent, role)?;
    let before = store.agent(api.server(), agent)?;
    let mut wanted: Vec<String> = vault_ids.to_vec();
    wanted.sort();
    wanted.dedup();
    if let Some(old) = &before {
        let mut has = old.vault_ids.clone();
        has.sort();
        let usable = store.agent_secret(api.server(), agent).is_some();
        if !old.refused && old.role == role && has == wanted && usable {
            return Ok(old.clone());
        }
    }
    let may: Vec<String> = api
        .vaults(device_token)?
        .into_iter()
        .filter(|v| v.role == "owner" || v.role == "editor")
        .map(|v| v.id)
        .collect();
    wanted.retain(|v| may.contains(v));
    wanted.truncate(MAX_SCOPE);
    if wanted.is_empty() {
        return Err(AgentTokenError::Api(ApiFailure::Refused {
            status: 403,
            code: "forbidden".to_owned(),
            message: "this account may not give an agent a token in these vaults".to_owned(),
            field: None,
            paths: Vec::new(),
        }));
    }
    replace_agent_token(store, api, device_token, agent, role, &wanted, before)
}

/// Revokes `before`, the token kept for `agent` (if any; one already gone counts as revoked),
/// then makes and keeps a new one with `role` reaching `vault_ids`. When the new one cannot be
/// made, the old one stays kept but refused; a new one that cannot be kept is revoked again
/// (best effort).
fn replace_agent_token(
    store: &AccountStore,
    api: &AccountApi,
    device_token: &str,
    agent: &str,
    role: &str,
    vault_ids: &[String],
    before: Option<KeptAgent>,
) -> Result<KeptAgent, AgentTokenError> {
    let server = api.server();
    if let Some(old) = &before {
        match api.delete_agent_token(device_token, &old.token_id) {
            Ok(()) => {}
            Err(e) if gone(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let created = api.create_agent_token(device_token, agent, role, vault_ids);
    let (token, secret) = match created {
        Ok(made) => made,
        Err(e) => {
            if before.is_some() {
                // The old token is revoked: its agent's pushes are refused, not vouched for.
                store.mark_agent_refused(server, agent)?;
            }
            return Err(e.into());
        }
    };
    let kept = KeptAgent {
        name: token.name,
        token_id: token.id,
        role: token.role,
        vault_ids: token.vault_ids,
        refused: false,
        other: before.map_or_else(BTreeMap::new, |b| b.other),
    };
    if let Err(e) = store.keep_agent(server, &kept, &secret) {
        let _ = api.delete_agent_token(device_token, &kept.token_id); // Best effort, as above.
        return Err(e.into());
    }
    Ok(kept)
}

/// Revokes the account's agent token `id` on `api`'s server (Settings → Agents, §Q11 (a)). A
/// token kept here for an agent stays kept, marked refused, so that agent's pushes are refused
/// as for a token revoked elsewhere, not vouched for by the device, until it is renewed or its
/// use stopped ([`forget_agent_token`]). A token already gone counts as revoked.
///
/// # Errors
/// The server's refusal; a store that cannot forget it.
pub fn revoke_agent_token(
    store: &AccountStore,
    api: &AccountApi,
    device_token: &str,
    id: &str,
) -> Result<(), AgentTokenError> {
    match api.delete_agent_token(device_token, id) {
        Ok(()) => {}
        Err(e) if gone(&e) => {}
        Err(e) => return Err(e.into()),
    }
    let kept: Vec<String> = store
        .agents(api.server())?
        .into_values()
        .filter(|k| k.token_id == id)
        .map(|k| k.name)
        .collect();
    for name in kept {
        store.mark_agent_refused(api.server(), &name)?;
    }
    Ok(())
}

/// Stops using the agent token kept for `agent` on `api`'s server: the server revokes it, then
/// this computer forgets it, and the device vouches for the agent's pushes again (R-3.9.14).
/// Returns whether the server was told; a server that cannot be reached leaves the token listed
/// in Settings → Agents, to revoke later, and it is forgotten here all the same.
///
/// # Errors
/// A store that cannot forget it.
pub fn forget_agent_token(
    store: &AccountStore,
    api: &AccountApi,
    device_token: &str,
    agent: &str,
) -> Result<bool, AccountError> {
    let Some(kept) = store.agent(api.server(), agent)? else {
        return Ok(true);
    };
    let told = match api.delete_agent_token(device_token, &kept.token_id) {
        Ok(()) => true,
        Err(e) => gone(&e),
    };
    store.forget_agent(api.server(), agent)?;
    Ok(told)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use proptest::prelude::*;

    use super::{AccountApi, AgentTokenError, MAX_SCOPE, issue_cloud_agent_token, merged_scope};

    /// R-3.6.78, R-3.8.7: a cloud agent's token is refused for a name a token cannot have or a
    /// role other than viewer or editor before the server is asked (nothing listens there).
    #[test]
    fn r_3_6_78_a_cloud_agent_token_checks_its_name_and_role_first() {
        let api = AccountApi::new("http://127.0.0.1:9", AccountApi::default_client().unwrap());
        let name = issue_cloud_agent_token(&api, "device", "v1", "agent:claude", "editor");
        assert!(matches!(name, Err(AgentTokenError::Name(n)) if n == "agent:claude"));
        let role = issue_cloud_agent_token(&api, "device", "v1", "claude", "owner");
        assert!(matches!(role, Err(AgentTokenError::Role(r)) if r == "owner"));
        let asked = issue_cloud_agent_token(&api, "device", "v1", "claude", "viewer");
        assert!(matches!(asked, Err(AgentTokenError::Api(_))));
    }

    proptest! {
        /// R-3.4.36: a renewed token reaches the vault being connected first, then the old
        /// scope's vaults the account may still give an agent a token in, each once, never more
        /// than the server takes (R-3.8.7).
        #[test]
        fn r_3_4_36_a_renewed_scope_is_this_vault_and_the_reachable_old_ones(
            vault in "[a-e]",
            old in proptest::collection::vec("[a-z]{1,2}", 0..80),
            may in proptest::collection::vec("[a-z]{1,2}", 0..80),
        ) {
            let scope = merged_scope(&vault, &old, &may);
            prop_assert_eq!(&scope[0], &vault);
            prop_assert!(scope.len() <= MAX_SCOPE);
            for (i, v) in scope.iter().enumerate().skip(1) {
                prop_assert!(may.contains(v) && old.contains(v));
                prop_assert!(!scope[..i].contains(v));
            }
            let reachable = old
                .iter()
                .filter(|v| may.contains(v) && **v != vault)
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            prop_assert_eq!(scope.len(), (reachable + 1).min(MAX_SCOPE));
        }
    }
}
