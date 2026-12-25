// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent tokens kept for local agents (docs/proposals/app-sync.md §3.17, §Q22 (b); R-3.4.36):
//! Connect can give a local agent its own server token (R-3.8.7), and every sync of the vault on
//! this computer (the desktop app's rounds, `allmend sync` and `allmend watch`, the local
//! `allmend mcp`'s confirmed claims) pushes that agent's work with it, so the server records the
//! agent itself and holds it to its role, rather than the device vouching for it (R-3.9.14).
//!
//! - What is not secret (the token's id, name, role and vaults, and whether the server refused
//!   it) is in `accounts.json` under the server, by the agent's name folded (R-3.3.88).
//! - The token goes where the device token goes ([`AccountStore::store`]): the keychain, else the
//!   owner-only credentials file, under [`secret_key`], never into a vault folder.
//! - [`AgentTokens`] is the transport that does it: everything goes through the device's
//!   transport but the push of an agent that has a token kept for the vault.
//! - A refused agent token (revoked, or a role that may not write) refuses that agent's push and
//!   is marked so, for the app and the CLI to say the agent's sign-in needs renewing in Connect.
//!   It is never pushed with the device's token instead, which would hide who wrote; the sync
//!   client's round holds back only that agent's changes and pushes the rest (task app-sync/24).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::{AccountError, AccountStore, Credentials, Stored};
use crate::sync::state::MemberRole;
use crate::sync::transport::{
    ChangesPage, EventStream, ListedMember, PushOutcome, SyncTransport, TransportError,
};
use crate::sync::wire::{Actor, ActorKind, BlobHash, Manifest, Op, PushedBy, Rev};

/// The code of the refusal [`AgentTokens`] answers when the server refused an agent's own token
/// (a [`TransportError::Server`] with the server's status, 401 or 403): the agent's sign-in needs
/// renewing in Connect. A round holds back only that agent's changes on it (R-3.4.36).
pub use crate::sync::transport::AGENT_TOKEN_REFUSED;

/// The longest agent token name the server takes (R-3.8.7).
const NAME_MAX: usize = 64;

/// Whether `name` can be an agent token's name (R-3.8.7: 1 to 64 of `A-Z a-z 0-9 . - _`), so
/// the server records the agent under it: only such agents can have a token of their own.
#[must_use]
pub fn agent_token_name_ok(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.len()) && name.bytes().all(token_name_byte)
}

/// A byte a token's name may have: an ASCII letter or digit, `.`, `-` or `_`.
const fn token_name_byte(b: u8) -> bool {
    matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_')
}

/// Whether `e` is [`AgentTokens`]' refusal of an agent's push ([`AGENT_TOKEN_REFUSED`]).
#[must_use]
pub fn is_agent_token_refused(e: &TransportError) -> bool {
    e.is_agent_token_refused()
}

/// Why [`AgentTokens`] refused an agent's push ([`AGENT_TOKEN_REFUSED`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRefusal {
    /// The server refused the agent's own token (401, 403), now or in an earlier round: its
    /// sign-in needs renewing in Connect, or its use stopping.
    Server,
    /// The token kept for the agent, or `accounts.json`, could not be read here (a keychain that
    /// does not answer): nothing is known to be wrong with the token itself.
    Unreadable,
}

/// An agent token kept on this computer, as `accounts.json` lists it (nothing secret).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptAgent {
    /// The token's name, the agent's name as the server records it (`agent:<name>`).
    pub name: String,
    /// The token's id on the server, for revoking it.
    pub token_id: String,
    /// `viewer` or `editor`.
    pub role: String,
    /// The server vaults it is scoped to.
    pub vault_ids: Vec<String>,
    /// The server refused it (revoked, or its role may not write): the agent's pushes are
    /// refused until it is renewed in Connect or forgotten.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
    /// Fields a newer version wrote, kept as they are.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// The agent's name folded (R-3.3.88), the key it is kept under.
fn folded(name: &str) -> String {
    crate::model::fold::fold(name)
}

/// Where the token of the agent `name` on `server` is kept: the keychain's account, or the
/// credentials file's key. Never a server's own key: those are URLs, which have no space.
#[must_use]
fn secret_key(server: &str, name: &str) -> String {
    format!("{server} agent:{}", folded(name))
}

impl AccountStore {
    /// The agent tokens kept for `server`, by the agent's name folded.
    ///
    /// # Errors
    /// As [`AccountStore::server`].
    pub fn agents(&self, server: &str) -> Result<BTreeMap<String, KeptAgent>, AccountError> {
        Ok(self.server(server)?.agents)
    }

    /// The agent token kept for the agent `name` on `server`, if there is one.
    ///
    /// # Errors
    /// As [`AccountStore::server`].
    pub fn agent(&self, server: &str, name: &str) -> Result<Option<KeptAgent>, AccountError> {
        Ok(self.agents(server)?.remove(&folded(name)))
    }

    /// The secret of the agent token kept for `name` on `server`: `None` when there is none, or
    /// the keychain does not answer. Where the keychain and the credentials file both hold one,
    /// the one of the token `accounts.json` lists for the agent comes first, so a revoked token
    /// the keychain kept while it refused the renewed one never wins over it.
    #[must_use]
    pub fn agent_secret(&self, server: &str, name: &str) -> Option<String> {
        let listed = || {
            self.agent(server, name)
                .ok()
                .flatten()
                .map(|kept| kept.token_id)
        };
        self.load_expecting(&secret_key(server, name), listed)
            .map(|(creds, _)| creds.token)
    }

    /// Keeps `kept`'s token `secret` for its agent on `server`: the secret as a device token is
    /// kept ([`AccountStore::store`]), the rest in `accounts.json`, replacing what was kept for
    /// the agent. A secret kept whose entry cannot be listed is removed again.
    ///
    /// # Errors
    /// As [`AccountStore::store`] and [`AccountStore::update_server`].
    pub fn keep_agent(
        &self,
        server: &str,
        kept: &KeptAgent,
        secret: &str,
    ) -> Result<Stored, AccountError> {
        let key = secret_key(server, &kept.name);
        // The credentials file's one shape: the token's id and the agent's name stand where a
        // device's id and name stand.
        let creds = Credentials {
            token: secret.to_owned(),
            device_id: kept.token_id.clone(),
            device_name: kept.name.clone(),
        };
        let stored = self.store(&key, &creds)?;
        let entry = kept.clone();
        if let Err(e) = self.update_server(server, |s| {
            s.agents.insert(folded(&entry.name), entry);
        }) {
            let _ = self.remove(&key); // Best effort: the update's error is the one reported.
            return Err(e);
        }
        Ok(stored)
    }

    /// Marks the agent token kept for `name` on `server` as refused by the server; whether one
    /// was kept.
    ///
    /// # Errors
    /// As [`AccountStore::update_server`].
    pub fn mark_agent_refused(&self, server: &str, name: &str) -> Result<bool, AccountError> {
        let key = folded(name);
        self.update_server(server, |s| match s.agents.get_mut(&key) {
            Some(kept) => {
                kept.refused = true;
                true
            }
            None => false,
        })
    }

    /// Forgets the agent token kept for `name` on `server`, its secret and its entry; the agent's
    /// pushes are vouched for by the device again (R-3.9.14).
    ///
    /// # Errors
    /// As [`AccountStore::remove`] and [`AccountStore::update_server`].
    pub fn forget_agent(&self, server: &str, name: &str) -> Result<(), AccountError> {
        self.remove(&secret_key(server, name))?;
        let key = folded(name);
        self.update_server(server, |s| {
            s.agents.remove(&key);
        })?;
        Ok(())
    }

    /// Forgets every agent token kept for `server` (at sign-out, R-3.4.36), each as
    /// [`AccountStore::forget_agent`] does. One that cannot be forgotten (a keychain that does
    /// not answer) does not keep the others: they are all tried, then the first error is
    /// reported, and the one left is forgotten at the next sign-out.
    ///
    /// # Errors
    /// The first of [`AccountStore::forget_agent`]'s; [`AccountStore::agents`]'.
    pub fn forget_agents(&self, server: &str) -> Result<(), AccountError> {
        let mut first = None;
        for kept in self.agents(server)?.into_values() {
            if let Err(e) = self.forget_agent(server, &kept.name) {
                first.get_or_insert(e);
            }
        }
        first.map_or(Ok(()), Err)
    }
}

/// Makes the transport of an agent's own token: the same server and vault as the device's, with
/// `token` as its bearer (the CLI's `HttpTransport::new`, the app's over its own TLS).
pub type ConnectAgent =
    Arc<dyn Fn(&str) -> Result<Arc<dyn SyncTransport>, TransportError> + Send + Sync>;

/// The sync transport of one vault on this computer with its local agents' own tokens
/// (R-3.4.36): every call goes through the device's transport, but a push stated as
/// `agent:<name>` (R-3.9.14) of an agent that has a token kept for this server vault goes with
/// that token, stating its own name. An agent with none is vouched for by the device, as before.
/// A token the server refuses (401, 403) refuses the push with [`AGENT_TOKEN_REFUSED`] and is
/// marked refused; so is the push of an agent whose kept token cannot be read.
pub struct AgentTokens {
    device: Arc<dyn SyncTransport>,
    store: AccountStore,
    server: String,
    vault_id: String,
    connect: ConnectAgent,
    /// The agents whose push this round refused, and why, in the order of their refusals (each
    /// agent once, with its latest reason).
    refusals: Mutex<Vec<(String, AgentRefusal)>>,
}

impl std::fmt::Debug for AgentTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentTokens")
            .field("server", &self.server)
            .field("vault_id", &self.vault_id)
            .finish_non_exhaustive()
    }
}

impl AgentTokens {
    /// `device`, the transport of the server vault `vault_id` on `server` with this computer's
    /// sign-in, with the agent tokens `store` keeps for it, each reached through `connect`.
    #[must_use]
    pub fn new(
        device: Arc<dyn SyncTransport>,
        store: AccountStore,
        server: &str,
        vault_id: &str,
        connect: ConnectAgent,
    ) -> Self {
        Self {
            device,
            store,
            server: server.to_owned(),
            vault_id: vault_id.to_owned(),
            connect,
            refusals: Mutex::new(Vec::new()),
        }
    }

    /// The agent (its name, without `agent:`) whose push the current round refused for its own
    /// token, and why: what the CLI names when the round fails with [`AGENT_TOKEN_REFUSED`].
    /// `None` before any refusal in the round.
    #[must_use]
    pub fn last_refusal(&self) -> Option<(String, AgentRefusal)> {
        self.refusals().pop()
    }

    /// Every agent (its name, without `agent:`) whose push the current round refused for its
    /// own token, and why, in the order they were refused: a round holds back each of them and
    /// goes on (R-3.4.36), so the CLI names all of them, each with its own remedy. Empty before
    /// any refusal in the round.
    #[must_use]
    pub fn refusals(&self) -> Vec<(String, AgentRefusal)> {
        self.refusals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The refusal of `agent`'s push with `status`, marked in `accounts.json` when `mark`; `why`
    /// is kept for [`AgentTokens::refusals`].
    fn refused(&self, agent: &str, status: u16, mark: bool, why: AgentRefusal) -> TransportError {
        {
            let mut refusals = self.refusals.lock().unwrap_or_else(PoisonError::into_inner);
            refusals.retain(|(name, _)| name != agent);
            refusals.push((agent.to_owned(), why));
        }
        if mark && let Err(e) = self.store.mark_agent_refused(&self.server, agent) {
            // The push is refused all the same; only the mark that says why is missing.
            tracing::warn!(error = %e, "the agent token's refusal could not be noted");
        }
        TransportError::Server {
            status,
            code: AGENT_TOKEN_REFUSED.to_owned(),
        }
    }

    /// The agent's own token for this vault, if one is kept: `Ok(None)` when none is, so the
    /// device vouches; a refusal when one is kept but refused or unreadable.
    fn token_of(&self, agent: &str) -> Result<Option<String>, TransportError> {
        if !agent_token_name_ok(agent) {
            return Ok(None);
        }
        let kept = match self.store.agent(&self.server, agent) {
            Ok(kept) => kept,
            // `accounts.json` cannot be read: whether the agent has a token is unknown, so its
            // work is not pushed as vouched for either.
            Err(e) => {
                tracing::warn!(error = %e, "the kept agent tokens cannot be read");
                return Err(self.refused(agent, 401, false, AgentRefusal::Unreadable));
            }
        };
        let Some(kept) = kept.filter(|k| k.vault_ids.contains(&self.vault_id)) else {
            return Ok(None);
        };
        if kept.refused {
            return Err(self.refused(agent, 401, false, AgentRefusal::Server));
        }
        match self.store.agent_secret(&self.server, agent) {
            Some(secret) => Ok(Some(secret)),
            // Kept, but its secret is gone or the keychain does not answer: refused, not marked,
            // so an unlocked keychain lets it through again.
            None => Err(self.refused(agent, 401, false, AgentRefusal::Unreadable)),
        }
    }
}

impl SyncTransport for AgentTokens {
    fn head(&self) -> Result<Rev, TransportError> {
        self.device.head()
    }

    fn changes(&self, since: Rev, limit: usize) -> Result<ChangesPage, TransportError> {
        self.device.changes(since, limit)
    }

    fn manifest(&self, rev: Option<Rev>) -> Result<(Rev, Manifest), TransportError> {
        self.device.manifest(rev)
    }

    fn get_blob(&self, hash: &BlobHash) -> Result<Vec<u8>, TransportError> {
        self.device.get_blob(hash)
    }

    fn missing_blobs(&self, hashes: &[BlobHash]) -> Result<Vec<BlobHash>, TransportError> {
        self.device.missing_blobs(hashes)
    }

    fn put_blob(&self, hash: &BlobHash, content: &[u8]) -> Result<(), TransportError> {
        self.device.put_blob(hash, content)
    }

    fn push_by(
        &self,
        ops: &[Op],
        change_id: &str,
        by: &PushedBy,
    ) -> Result<PushOutcome, TransportError> {
        let Some(agent) = by.actor.as_ref().filter(|a| a.kind() == ActorKind::Agent) else {
            return self.device.push_by(ops, change_id, by);
        };
        let Some(secret) = self.token_of(agent.id())? else {
            return self.device.push_by(ops, change_id, by);
        };
        let own = (self.connect)(&secret)?;
        match own.push_by(ops, change_id, by) {
            Err(TransportError::Unauthorized) => {
                Err(self.refused(agent.id(), 401, true, AgentRefusal::Server))
            }
            Err(TransportError::Forbidden) => {
                Err(self.refused(agent.id(), 403, true, AgentRefusal::Server))
            }
            outcome => outcome,
        }
    }

    fn events(&self) -> Result<EventStream, TransportError> {
        self.device.events()
    }

    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        self.device.role()
    }

    fn members(&self) -> Result<Option<Vec<ListedMember>>, TransportError> {
        self.device.members()
    }

    fn member_people(&self) -> Result<Option<Vec<Actor>>, TransportError> {
        self.device.member_people()
    }

    fn round_starts(&self) {
        self.refusals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.device.round_starts();
    }
}

#[cfg(test)]
mod tests;
