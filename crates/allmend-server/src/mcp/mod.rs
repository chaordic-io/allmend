// SPDX-License-Identifier: AGPL-3.0-or-later
//! Remote MCP (docs/SPEC.md 3.13): server-side vault sessions over the store, and who may use
//! them.
//!
//! A caller is an agent token (made by hand, or issued through OAuth, R-3.11.6). For each vault
//! in its scope it gets a `vault_core::session::Session` over a [`fs::StoreFs`]: one session per
//! (token, vault), so every write is attributed to that token (R-3.9.8), all sharing one
//! [`fs::Mirror`] of the vault's head. A session is opened only when a call uses its vault: a
//! request checks each vault in scope only for being initialised (cached once it is), and
//! `list_vaults` reads each vault's settings from the store's head (docs/decisions/
//! 2026-11-27-mcp-opens-only-the-vault-a-call-uses.md). Before a session is handed out, the
//! mirror catches up with the store and the session re-reads the files that changed since it
//! last looked, so it sees writes from sync clients and other agents.

pub mod fs;
pub mod shared;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use vault_core::paths::VaultPath;
use vault_core::session::Session;
use vault_core::vault::{CONFIG_PATH, VaultConfig, VaultEnv};
use vault_store::Rev;

use crate::authz::{self, Action, Decision};
use crate::config::McpConfig;
use crate::db::AgentPrincipal;
use crate::http::AppState;
use crate::ids::{AgentTokenId, VaultId};
use crate::sync::Outage;

use fs::{Changes, Mirror, StoreFs};

/// One vault in a caller's scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerVault {
    /// The vault's id.
    pub id: VaultId,
    /// Its name.
    pub name: String,
    /// Whether the token may only read it (a viewer token, or a creator who is a viewer, R-2.6).
    pub read_only: bool,
}

/// Why a session cannot be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Not in the caller's scope, or no longer readable.
    #[error("no such vault")]
    NotFound,
    /// No client has synced the vault's files yet (R-3.13.4).
    #[error("the vault has no files yet; sync it from a client first")]
    NotInitialised,
    /// The store or the database failed (logged where it happened or here).
    #[error("{0}")]
    Failed(String),
}

/// A session, shared by the calls of one token on one vault.
pub type SharedSession = Arc<Mutex<Session>>;

/// The server-side sessions.
pub struct Sessions {
    state: AppState,
    mirrors: Mutex<HashMap<VaultId, Arc<Mirror>>>,
    open: Mutex<HashMap<(AgentTokenId, VaultId), Open>>,
    /// The vaults seen with a `.allmend/config.toml`: a vault stays initialised once a client has
    /// synced it, so each is looked up in the store until it is (R-3.13.4).
    initialised: Mutex<HashSet<VaultId>>,
    limits: McpConfig,
}

/// An open session, the mirror revision it has caught up with, and when it was last handed out
/// (unix seconds).
struct Open {
    session: SharedSession,
    /// The mirror the session reads through (its `StoreFs`): the one it catches up from.
    mirror: Arc<Mirror>,
    seen: Rev,
    used: i64,
    /// Whether re-reading the session from the store is failing, so a failure that persists
    /// across tool calls is an error once, when it starts (E9).
    reread: Outage,
}

impl std::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sessions").finish_non_exhaustive()
    }
}

impl Sessions {
    /// No sessions yet.
    #[must_use]
    pub fn new(state: AppState, limits: McpConfig) -> Self {
        Self {
            state,
            mirrors: Mutex::new(HashMap::new()),
            open: Mutex::new(HashMap::new()),
            initialised: Mutex::new(HashSet::new()),
            limits,
        }
    }

    /// How many sessions and mirrors are open (for tests and diagnostics).
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        let sessions = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        let mirrors = self
            .mirrors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        (sessions, mirrors)
    }

    /// Closes sessions idle longer than `idle_secs`, then the least recently used ones beyond
    /// `max_sessions`, then every mirror no session uses any more (R-3.13.6). A session in use
    /// stays alive for its caller and is simply not handed out again.
    pub fn evict(&self, now: i64) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let idle = i64::try_from(self.limits.idle_secs).unwrap_or(i64::MAX);
        open.retain(|_, o| now.saturating_sub(o.used) < idle);
        if open.len() > self.limits.max_sessions {
            let mut by_age: Vec<_> = open.iter().map(|(k, o)| (o.used, k.clone())).collect();
            by_age.sort();
            let excess = open.len() - self.limits.max_sessions;
            for (_, key) in by_age.into_iter().take(excess) {
                open.remove(&key);
            }
        }
        let in_use: std::collections::HashSet<VaultId> =
            open.keys().map(|(_, v)| v.clone()).collect();
        drop(open);
        retain_mirrors(
            &mut self.mirrors.lock().unwrap_or_else(PoisonError::into_inner),
            &in_use,
        );
    }

    /// The vaults in an agent's scope it can at least read, with whether it may write each.
    ///
    /// # Errors
    /// Database failures.
    pub async fn vaults(
        &self,
        agent: &AgentPrincipal,
    ) -> Result<Vec<CallerVault>, crate::db::DbError> {
        Ok(self
            .readable(agent)
            .await?
            .into_iter()
            .map(|(vault, _)| vault)
            .collect())
    }

    /// [`Sessions::vaults`], each with the Read grant it was decided on, so opening the
    /// sessions loads no role again ([`Sessions::session_with`]).
    async fn readable(
        &self,
        agent: &AgentPrincipal,
    ) -> Result<Vec<(CallerVault, authz::Grant)>, crate::db::DbError> {
        let db = self.state.database();
        let mut out = Vec::new();
        for id in &agent.vault_ids {
            let subject = db.agent_subject(agent, id).await?;
            let Ok(read) = authz::authorize(&subject, id, Action::Read) else {
                continue;
            };
            // A vault deleted meanwhile is left out; a failed database is the caller's to log (E9).
            let vault = match db.vault(&read).await {
                Ok(vault) => vault,
                Err(crate::db::StoreError::Db(e)) => return Err(e),
                Err(_) => continue,
            };
            out.push((
                CallerVault {
                    id: id.clone(),
                    name: vault.name,
                    read_only: authz::decide(&subject, &Action::Write) != Decision::Allow,
                },
                read,
            ));
        }
        Ok(out)
    }

    fn mirror(&self, vault: &VaultId) -> Arc<Mirror> {
        let mut mirrors = self.mirrors.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(
            mirrors
                .entry(vault.clone())
                .or_insert_with(|| Arc::new(Mirror::new(vault.clone()))),
        )
    }

    /// Whether a client has synced the grant's vault (it has a `.allmend/config.toml`, R-3.13.4),
    /// without opening a session: remembered once it is, else one read of the store's manifest.
    ///
    /// # Errors
    /// [`OpenError::Failed`] for a store failure, logged here.
    pub async fn initialised(&self, grant: &authz::Grant) -> Result<bool, OpenError> {
        let vault = grant.vault_id();
        if self
            .initialised
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(vault)
        {
            return Ok(true);
        }
        let found = self.config_hash(grant).await?.is_some();
        if found {
            self.initialised
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(vault.clone());
        }
        Ok(found)
    }

    /// The grant's vault's settings at the store's head, read without opening a session or
    /// loading the vault's copy (for `list_vaults`, R-3.3.48).
    ///
    /// # Errors
    /// [`OpenError::NotInitialised`] without a config; [`OpenError::Failed`] for a store failure
    /// or a config that cannot be read, logged here.
    pub async fn settings(&self, grant: &authz::Grant) -> Result<VaultConfig, OpenError> {
        let vault = grant.vault_id();
        let hash = self
            .config_hash(grant)
            .await?
            .ok_or(OpenError::NotInitialised)?;
        // A failed dependency is logged once, here, where it becomes the tool error (E9).
        let bytes = self.state.sync().blob(grant, &hash).await.map_err(|e| {
            tracing::error!(vault_id = %vault, error = %e, "reading the vault config for MCP failed");
            OpenError::Failed(e.to_string())
        })?;
        let text = String::from_utf8(bytes).map_err(|e| {
            tracing::error!(vault_id = %vault, error = %e, "the vault config is not UTF-8");
            OpenError::Failed(e.to_string())
        })?;
        VaultConfig::parse(&text).map_err(|e| {
            tracing::error!(vault_id = %vault, error = %e, "the vault config cannot be read");
            OpenError::Failed(e.to_string())
        })
    }

    /// The hash of the grant's vault's `.allmend/config.toml` at the store's head, if any.
    async fn config_hash(
        &self,
        grant: &authz::Grant,
    ) -> Result<Option<vault_store::BlobHash>, OpenError> {
        let vault = grant.vault_id();
        let path: vault_store::VaultPath = CONFIG_PATH.parse().map_err(|_| {
            tracing::error!(vault_id = %vault, "the vault config path is not a store path");
            OpenError::Failed("the vault config path is not a store path".to_owned())
        })?;
        let (_, manifest) = self.state.sync().manifest(grant, None).await.map_err(|e| {
            tracing::error!(vault_id = %vault, error = %e, "reading the vault manifest for MCP failed");
            OpenError::Failed(e.to_string())
        })?;
        Ok(manifest.get(&path))
    }

    /// The agent's session on `vault`, up to date with the store. Lock it for the length of one
    /// tool call.
    ///
    /// # Errors
    /// [`OpenError`].
    pub async fn session(
        &self,
        agent: &AgentPrincipal,
        vault: &VaultId,
    ) -> Result<SharedSession, OpenError> {
        let subject = self
            .state
            .database()
            .agent_subject(agent, vault)
            .await
            .map_err(|e| {
                // A failed dependency is logged once, here, where it becomes the tool error (E9).
                tracing::error!(vault_id = %vault, error = %e, "loading the MCP caller's role failed");
                OpenError::Failed(e.to_string())
            })?;
        let grant =
            authz::authorize(&subject, vault, Action::Read).map_err(|_| OpenError::NotFound)?;
        self.session_with(agent, &grant).await
    }

    /// [`Sessions::session`] for a vault the agent's Read `grant` was decided for just now.
    ///
    /// # Errors
    /// [`OpenError`].
    pub async fn session_with(
        &self,
        agent: &AgentPrincipal,
        grant: &authz::Grant,
    ) -> Result<SharedSession, OpenError> {
        let vault = grant.vault_id();
        self.evict(self.state.now_secs());
        // A failed dependency is logged once, here, where it becomes the tool error (E9).
        let failed = |what: &str, e: &dyn std::fmt::Display| {
            tracing::error!(vault_id = %vault, error = %e, "{what}");
            OpenError::Failed(e.to_string())
        };
        let key = (agent.id.clone(), vault.clone());
        // An open session catches up from the mirror it reads through, never from another one
        // (R-3.13.3); a new one gets the vault's.
        let own = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .map(|o| Arc::clone(&o.mirror));
        let mirror = own.unwrap_or_else(|| self.mirror(vault));
        mirror
            .refresh(&self.state, grant, None)
            .await
            .map_err(|e| {
                tracing::error!(vault_id = %vault, error = %e, "loading the vault for MCP failed");
                OpenError::Failed(e.to_string())
            })?;
        let now = self.state.now_secs();
        let existing = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&key)
            .filter(|o| Arc::ptr_eq(&o.mirror, &mirror))
            .map(|o| {
                o.used = now;
                (Arc::clone(&o.session), o.seen)
            });
        if let Some((entry, seen)) = existing {
            match mirror.changed_since(seen) {
                // The settings (time zone, inbox, daily notes) are read when a session opens,
                // so a changed config, or changes the mirror no longer remembers, open a fresh
                // session over the same mirror (R-3.13.3).
                Changes::Everything => {}
                Changes::Paths(paths) if paths.iter().any(|p| p.as_str() == CONFIG_PATH) => {}
                Changes::Paths(paths) => {
                    self.catch_up(&key, &entry, paths, mirror.rev()).await;
                    return Ok(entry);
                }
            }
            self.open
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&key);
        }
        let config = VaultPath::new(CONFIG_PATH)
            .map_err(|e| failed("the vault config path is not a vault path", &e))?;
        let fs: Arc<dyn vault_core::vault::Fs> = Arc::new(StoreFs::new(
            Arc::clone(&mirror),
            self.state.clone(),
            agent.id.clone(),
        ));
        if fs
            .read(&config)
            .map_err(|e| failed("reading the vault config for MCP failed", &e))?
            .is_none()
        {
            return Err(OpenError::NotInitialised);
        }
        let env = VaultEnv::system().map_err(|e| failed("the system clock or ids failed", &e))?;
        let seen = mirror.rev();
        // Opening reads the vault's local files (history) from the account database, which
        // blocks: on a thread for it, in this span, so its log lines keep the trace id (E9).
        let (id, span) = (vault.to_string(), tracing::Span::current());
        let session = tokio::task::spawn_blocking(move || {
            // A failure is logged below, once, where it becomes the open error (E9).
            span.in_scope(|| {
                fs::reported_by_caller(|| Session::open(&id, fs, env).map_err(|e| e.message))
            })
        })
        .await
        .map_err(|e| failed("opening the vault for MCP failed", &e))?
        .map_err(|e| failed("opening the vault for MCP failed", &e))?;
        warn_compaction(session.vault());
        let entry = Arc::new(Mutex::new(session));
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let session = Arc::clone(
            &open
                .entry(key)
                .or_insert(Open {
                    session: entry,
                    mirror: Arc::clone(&mirror),
                    seen,
                    used: now,
                    reread: Outage::default(),
                })
                .session,
        );
        drop(open);
        // The vault's mirror is this one again, should an eviction have dropped it meanwhile.
        self.mirrors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(vault.clone())
            .or_insert(mirror);
        self.evict(now);
        Ok(session)
    }

    /// Re-reads `paths` (changed since the session last looked) into the session under `key`,
    /// and moves what it has seen to `at` when that worked.
    async fn catch_up(
        &self,
        key: &(AgentTokenId, VaultId),
        entry: &SharedSession,
        paths: Vec<VaultPath>,
        at: Rev,
    ) {
        let vault = &key.1;
        // A tool call may hold the session, and re-reading reads the vault's local files from
        // the account database: both block, so on a thread for it, in this span (E9).
        let (session, span) = (Arc::clone(entry), tracing::Span::current());
        let reread = tokio::task::spawn_blocking(move || {
            // A failure is logged below, where it is handled (E9).
            span.in_scope(|| {
                fs::reported_by_caller(|| {
                    session
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .file_changed(&paths)
                        .map_err(|e| e.to_string())
                })
            })
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let o = open.get_mut(key);
        // A note that could not be re-read keeps its last version, the tool call goes on, and
        // the next call retries it. The failure is logged here, where it is handled: as an error
        // once when it starts, not on every call (E9).
        match reread {
            Ok(()) => {
                if let Some(o) = o {
                    o.seen = o.seen.max(at);
                    if o.reread.recovered() {
                        tracing::info!(vault_id = %vault, "re-reading the vault for MCP works again");
                    }
                }
            }
            Err(e) => {
                // `seen` stays where it was, so the next call re-reads these paths.
                let starts = o.is_none_or(|o| o.reread.failed());
                if starts {
                    tracing::error!(vault_id = %vault, error = %e, "re-reading the vault for MCP failed");
                } else {
                    tracing::debug!(vault_id = %vault, error = %e, "re-reading the vault for MCP still fails");
                }
            }
        }
    }
}

/// Drops the mirrors no session uses any more: none in `in_use` (an open session's vault) and
/// none still held elsewhere, such as by a session being opened right now, which inserts itself
/// only after its first load (R-3.13.3: it must keep catching up from the mirror it reads).
fn retain_mirrors(
    mirrors: &mut HashMap<VaultId, Arc<Mirror>>,
    in_use: &std::collections::HashSet<VaultId>,
) {
    mirrors.retain(|v, m| in_use.contains(v) || Arc::strong_count(m) > 1);
}

/// Why a request to `/mcp` is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpAuthError {
    /// No bearer token.
    Missing,
    /// A token that is not a valid agent or OAuth access token here (unknown, revoked, expired,
    /// or another kind of token).
    Invalid,
    /// The token could not be checked: the account database failed. Not the caller's fault,
    /// so not answered as an invalid token (which tells clients to drop it).
    Unavailable,
}

/// The caller of `/mcp`: the agent token in `Authorization: Bearer` (R-3.13.1).
///
/// # Errors
/// [`McpAuthError`]. A database failure is logged at error level, once, here, and is
/// [`McpAuthError::Unavailable`].
pub async fn authenticate(
    state: &AppState,
    headers: &axum::http::HeaderMap,
) -> Result<AgentPrincipal, McpAuthError> {
    let presented = crate::token::bearer(headers).ok_or(McpAuthError::Missing)?;
    let Ok((crate::token::TokenKind::Agent, hash)) = crate::token::parse(presented) else {
        return Err(McpAuthError::Invalid);
    };
    match state
        .database()
        .authenticate_agent(&hash, state.now_secs())
        .await
    {
        Ok(Some(agent)) => Ok(agent),
        Ok(None) => Err(McpAuthError::Invalid),
        Err(e) => {
            tracing::error!(error = %e, "authenticating an MCP caller failed");
            Err(McpAuthError::Unavailable)
        }
    }
}

/// The answer to a `/mcp` request that is not let in: a 503 when the token could not be
/// checked, else the 401 `WWW-Authenticate: Bearer` with the
/// protected resource metadata URL and the scopes (RFC 6750, RFC 9728; R-3.13.1).
#[must_use]
pub fn challenge(public_url: &str, error: McpAuthError) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    if error == McpAuthError::Unavailable {
        // A failed dependency is a 503 here as everywhere else in the API (R-3.13.1 keeps the
        // 401 for a caller without a valid token); the failure was logged where it happened.
        let mut response = (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(serde_json::json!({ "error": "temporarily_unavailable" })),
        )
            .into_response();
        response.headers_mut().insert(
            axum::http::header::RETRY_AFTER,
            axum::http::HeaderValue::from(1_u64),
        );
        return response;
    }
    let metadata = format!(
        "{}/.well-known/oauth-protected-resource/mcp",
        crate::oauth::issuer(public_url)
    );
    let mut value = format!(
        "Bearer resource_metadata=\"{metadata}\", scope=\"{} {}\"",
        crate::oauth::SCOPE_READ,
        crate::oauth::SCOPE_WRITE
    );
    if error == McpAuthError::Invalid {
        value.push_str(", error=\"invalid_token\"");
    }
    let mut response = (
        axum::http::StatusCode::UNAUTHORIZED,
        axum::Json(serde_json::json!({ "error": if error == McpAuthError::Invalid { "invalid_token" } else { "unauthorized" } })),
    )
        .into_response();
    if let Ok(v) = axum::http::HeaderValue::from_str(&value) {
        response
            .headers_mut()
            .insert(axum::http::header::WWW_AUTHENTICATE, v);
    }
    response
}

/// The per-request caller for vault-mcp (R-3.13.7): the agent the `/mcp` middleware put in the
/// request's extensions, with each initialised vault in its scope. A vault's session is opened,
/// and caught up with the store, only when the request uses that vault (R-3.3.48).
pub struct StoreResolver {
    sessions: Arc<Sessions>,
    handle: tokio::runtime::Handle,
    /// The secret an MCP session's claim instance is derived with ([`claim_instance`]): the
    /// account database's, the same on every replica (R-3.13.9), read once.
    instance_key: tokio::sync::OnceCell<[u8; 32]>,
}

/// Where the model a request's agent stated is kept (R-3.3.112): with its MCP session, or, for
/// a request without one (protocol 2026-07-28 has none), with its agent token, so no other
/// token, and no vault outside its scope, sees it. Both in the account database, so any replica
/// records it (R-3.13.9).
enum ModelKey {
    /// The request's `Mcp-Session-Id`.
    Session(String),
    /// The request's agent token.
    Token(AgentTokenId),
}

impl std::fmt::Debug for StoreResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreResolver").finish_non_exhaustive()
    }
}

/// The tool error for a session or settings that could not be had.
fn tool_error(e: OpenError) -> vault_mcp::ToolError {
    match e {
        OpenError::NotInitialised => vault_mcp::ToolError::new(
            "vault_not_initialised",
            "the vault has no files yet: sync it from a client first",
        ),
        OpenError::NotFound => vault_mcp::ToolError::new("not_found", "no such vault"),
        OpenError::Failed(e) => vault_mcp::ToolError::new("vault_error", e),
    }
}

/// Whether rmcp serves a request without an MCP session: the way its streamable HTTP service
/// routes it (`is_legacy_request` in rmcp 3.11), never by the `Mcp-Session-Id` header, which a
/// stateless request may carry and rmcp then ignores. A request whose `_meta` carries what
/// protocol 2026-07-28 requires, or whose protocol version (its `_meta`, else the
/// `MCP-Protocol-Version` header, else 2025-03-26) has no `initialize`, is stateless; an
/// `initialize` never reaches a tool.
fn is_stateless(meta: &rmcp::model::RequestMetaObject, headers: &axum::http::HeaderMap) -> bool {
    use rmcp::model::ProtocolVersion;
    if meta
        .missing_required_keys(&ProtocolVersion::V_2026_07_28)
        .is_empty()
    {
        return true;
    }
    let version = meta
        .protocol_version()
        .or_else(|| {
            headers
                .get("mcp-protocol-version")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| serde_json::from_value(serde_json::Value::String(s.to_owned())).ok())
        })
        .unwrap_or(ProtocolVersion::V_2025_03_26);
    !version.has_initialize()
}

impl StoreResolver {
    /// A resolver over `sessions`. Must be created inside the runtime.
    #[must_use]
    pub fn new(sessions: Arc<Sessions>) -> Self {
        Self {
            sessions,
            handle: tokio::runtime::Handle::current(),
            instance_key: tokio::sync::OnceCell::new(),
        }
    }

    /// The key claim instances are derived with, from the account database (made there by the
    /// first replica that asks).
    ///
    /// # Errors
    /// `vault_error` for a failed database, logged here, where it becomes the tool error (E9).
    async fn instance_key(&self) -> Result<[u8; 32], vault_mcp::ToolError> {
        self.instance_key
            .get_or_try_init(|| async {
                let mut fresh = [0_u8; 32];
                rand::Rng::fill_bytes(&mut rand::rng(), &mut fresh);
                self.sessions
                    .state
                    .database()
                    .instance_key(fresh)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "reading the MCP instance key failed");
                        vault_mcp::ToolError::new("vault_error", e.to_string())
                    })
            })
            .await
            .copied()
    }

    /// Where the model this request's agent states is kept (R-3.3.112): its MCP session, else
    /// (a request without one) its agent token.
    fn model_key(ctx: &rmcp::service::RequestContext<rmcp::RoleServer>) -> Option<ModelKey> {
        let parts = ctx.extensions.get::<axum::http::request::Parts>()?;
        if is_stateless(&ctx.meta, &parts.headers) {
            return parts
                .extensions
                .get::<AgentPrincipal>()
                .map(|agent| ModelKey::Token(agent.id.clone()));
        }
        parts
            .headers
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(|id| ModelKey::Session(id.to_owned()))
    }

    /// The caller for `agent`: its actor and the initialised vaults in its scope, none of them
    /// opened yet. The sessions and settings block on the runtime, so use the caller on a
    /// blocking thread (vault-mcp does).
    ///
    /// # Errors
    /// `vault_not_initialised` when no vault in scope is initialised but some is; `vault_error`
    /// for a failed dependency (logged where it failed).
    pub async fn caller_for(
        &self,
        agent: &AgentPrincipal,
    ) -> Result<vault_mcp::Caller, vault_mcp::ToolError> {
        let failed =
            |e: &dyn std::fmt::Display| vault_mcp::ToolError::new("vault_error", e.to_string());
        let mut vaults = Vec::new();
        let mut unsynced = 0;
        // A failed dependency is logged once, where it becomes the tool error (E9); a failed
        // check was logged where it failed, in `Sessions::initialised`.
        let listed = self.sessions.readable(agent).await.map_err(|e| {
            tracing::error!(error = %e, "listing the MCP caller's vaults failed");
            failed(&e)
        })?;
        for (v, grant) in listed {
            if !self
                .sessions
                .initialised(&grant)
                .await
                .map_err(tool_error)?
            {
                unsynced += 1;
                continue;
            }
            let grant = Arc::new(grant);
            let (sessions, handle, agent, opening) = (
                Arc::clone(&self.sessions),
                self.handle.clone(),
                agent.clone(),
                Arc::clone(&grant),
            );
            let open = move || {
                handle
                    .block_on(sessions.session_with(&agent, &opening))
                    .map_err(tool_error)
            };
            let (sessions, handle) = (Arc::clone(&self.sessions), self.handle.clone());
            let settings = move || {
                handle
                    .block_on(sessions.settings(&grant))
                    .map_err(tool_error)
            };
            vaults.push(vault_mcp::CallerVault::lazy(
                v.id.to_string(),
                v.name,
                v.read_only,
                open,
                settings,
            ));
        }
        if vaults.is_empty() && unsynced > 0 {
            return Err(tool_error(OpenError::NotInitialised));
        }
        let actor = vault_core::history::Actor::agent(&agent.name).map_err(|e| {
            tracing::error!(error = %e, "an agent token's name is not an actor");
            failed(&e)
        })?;
        Ok(vault_mcp::Caller {
            actor,
            instance: None,
            vaults,
        })
    }
}

/// The span of the HTTP request to `/mcp` that carried an MCP message, put in the request's
/// extensions by the auth middleware: tool calls run in rmcp's and vault-mcp's own tasks and
/// threads, outside the request, and enter it so their logs carry its trace id (E9).
#[derive(Debug, Clone)]
pub struct RequestSpan(pub tracing::Span);

impl vault_mcp::Resolver for StoreResolver {
    fn span(&self, ctx: &rmcp::service::RequestContext<rmcp::RoleServer>) -> tracing::Span {
        ctx.extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<RequestSpan>())
            .map_or_else(tracing::Span::none, |s| s.0.clone())
    }

    fn caller(
        &self,
        ctx: &rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<vault_mcp::Caller, vault_mcp::ToolError> {
        let agent = ctx
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<AgentPrincipal>())
            .cloned()
            .ok_or_else(|| vault_mcp::ToolError::new("unauthorized", "no authenticated caller"))?;
        // Each MCP session is its own instance for claims (R-3.3.79, R-3.13.8): two
        // connections with one token are two instances.
        let session = ctx
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.headers.get("mcp-session-id"));
        // vault-mcp calls this on a blocking thread.
        let instance = match session {
            Some(id) => Some(claim_instance(
                &self.handle.block_on(self.instance_key())?,
                id.as_bytes(),
            )),
            None => None,
        };
        let mut caller = self.handle.block_on(self.caller_for(&agent))?;
        caller.instance = instance;
        Ok(caller)
    }

    fn kept_model(&self, ctx: &rmcp::service::RequestContext<rmcp::RoleServer>) -> Option<String> {
        let db = self.sessions.state.database();
        // vault-mcp calls this on a blocking thread. A failed read records no model on this
        // write, which goes on; the failure is logged here, where it is handled (E9).
        let kept = match Self::model_key(ctx)? {
            ModelKey::Session(id) => self.handle.block_on(db.session_model(&id)),
            ModelKey::Token(token) => self.handle.block_on(db.token_model(&token)),
        };
        kept.inspect_err(|e| tracing::error!(error = %e, "reading an agent's stated model failed"))
            .ok()
            .flatten()
    }

    fn keep_model(&self, ctx: &rmcp::service::RequestContext<rmcp::RoleServer>, model: &str) {
        let Some(key) = Self::model_key(ctx) else {
            return;
        };
        let db = self.sessions.state.database();
        // The model holds in this replica's handler of the session regardless; a failure only
        // keeps it from the other replicas and, without a session, from later requests.
        let kept = match key {
            ModelKey::Session(id) => self.handle.block_on(db.set_session_model(&id, model)),
            ModelKey::Token(token) => self.handle.block_on(db.set_token_model(&token, model)),
        };
        if let Err(e) = kept {
            tracing::error!(error = %e, "keeping an agent's stated model failed");
        }
    }
}

/// The claim instance of the MCP session `session` (R-3.3.79, R-3.13.8): `mcp-` and 16 hex
/// digits of SHA-256 over `key` and the session id. Stable for the session, different for
/// each one, and never the session id itself: the instance is shown to other agents and kept
/// in history, and the id would let anyone with a token end or take over the session.
fn claim_instance(key: &[u8; 32], session: &[u8]) -> String {
    use sha2::Digest as _;
    let mut hash = sha2::Sha256::new();
    hash.update(key);
    hash.update(session);
    format!("mcp-{}", hex::encode(&hash.finalize()[..8]))
}

/// Reports a history compaction or a case-rename recovery that failed while a session opened,
/// which never stops the open (R-3.3.12, R-3.3.5, E9).
fn warn_compaction(vault: &vault_core::vault::Vault) {
    for warning in vault.open_warnings() {
        tracing::warn!("{warning}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    proptest::proptest! {
        #[test]
        fn r_3_13_8_a_claim_instance_never_shows_its_session_id(
            session in "[0-9a-f-]{17,64}",
            other in "[0-9a-f-]{17,64}",
            key in proptest::array::uniform32(proptest::num::u8::ANY),
        ) {
            // R-3.13.8, R-3.3.79: the instance is stable for a session, its own per session,
            // and never the session id, which would let another token end or join it.
            let instance = claim_instance(&key, session.as_bytes());
            proptest::prop_assert_eq!(&instance, &claim_instance(&key, session.as_bytes()));
            proptest::prop_assert!(instance.starts_with("mcp-") && instance.len() == 20);
            proptest::prop_assert!(!instance.contains(&session));
            if other != session {
                proptest::prop_assert_ne!(&instance, &claim_instance(&key, other.as_bytes()));
            }
            let mut another = key;
            another[0] ^= 1;
            proptest::prop_assert_ne!(&instance, &claim_instance(&another, session.as_bytes()));
        }
    }

    /// R-3.3.112: a request is stateless exactly when rmcp serves it without a session, by
    /// its protocol version, whatever `Mcp-Session-Id` it carries (review finding vaultd-mcp#1).
    #[test]
    fn r_3_3_112_statelessness_follows_the_protocol_version_not_the_session_header() {
        use rmcp::model::{ClientCapabilities, ProtocolVersion, RequestMetaObject};
        let headers = |pairs: &[(&'static str, &'static str)]| {
            let mut h = axum::http::HeaderMap::new();
            for (k, v) in pairs {
                h.insert(*k, axum::http::HeaderValue::from_static(v));
            }
            h
        };
        let none = RequestMetaObject::default();
        let mut discover = RequestMetaObject::default();
        discover.set_protocol_version(ProtocolVersion::V_2026_07_28);
        discover.set_client_capabilities(ClientCapabilities::default());
        let mut legacy = RequestMetaObject::default();
        legacy.set_protocol_version(ProtocolVersion::V_2025_11_25);
        let stray = ("mcp-session-id", "stray");
        for extra in [&[][..], &[stray][..]] {
            let with = |pairs: &[(&'static str, &'static str)]| headers(&[pairs, extra].concat());
            assert!(is_stateless(&discover, &with(&[])));
            assert!(is_stateless(
                &none,
                &with(&[("mcp-protocol-version", "2026-07-28")])
            ));
            assert!(!is_stateless(&none, &with(&[])));
            assert!(!is_stateless(&legacy, &with(&[])));
            assert!(!is_stateless(
                &none,
                &with(&[("mcp-protocol-version", "2025-11-25")])
            ));
        }
    }

    /// A new vault in a folder on disk ([`vault_core::vault::NativeFs`]), where the tests below
    /// can make storage fail: `StoreFs` keeps local files in memory, where nothing fails.
    fn disk_vault() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let fs = Arc::new(vault_core::vault::NativeFs::new(dir.path()));
        let config = VaultConfig::new("Test".to_owned(), "UTC");
        let actor = vault_core::history::Actor::Cli;
        vault_core::vault::Vault::init(fs, config, &actor, VaultEnv::system().unwrap()).unwrap();
        dir
    }

    /// What [`warn_compaction`] logs for the vault in `dir`, opened afresh.
    fn logged_open(dir: &std::path::Path) -> String {
        let fs = Arc::new(vault_core::vault::NativeFs::new(dir));
        let vault = vault_core::vault::Vault::open(fs, VaultEnv::system().unwrap()).unwrap();
        let buffer = test_support::LogBuffer::default();
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || warn_compaction(&vault));
        buffer.text()
    }

    // R-3.3.12, E9: a compaction that failed at open is one warning in the log, and no error.
    // A compaction marker that is a directory stands in for failing storage.
    #[test]
    fn r_3_3_12_a_failed_compaction_is_logged_as_one_warning() {
        let dir = disk_vault();
        let marker = dir.path().join(vault_core::history::COMPACTED_PATH);
        let _ = std::fs::remove_file(&marker);
        std::fs::create_dir_all(&marker).unwrap();
        test_support::assert_one_warning(
            &logged_open(dir.path()),
            "history compaction failed, history was left as it was: ",
        );
        // A vault whose compaction ran logs nothing.
        std::fs::remove_dir(&marker).unwrap();
        assert_eq!(logged_open(dir.path()), "");
    }

    // R-3.3.5, E9: a case-only rename recovery that failed at open is one warning in the log,
    // and no error. The recovery record under `.allmend/local/` is in the shared per-vault
    // mirror, so a record one session's interrupted rename left is recovered by the next open.
    // A file where the put-back's folder should be stands in for storage that refuses it.
    #[test]
    fn r_3_3_5_a_failed_case_rename_recovery_is_logged_as_one_warning() {
        use vault_core::vault::{CASE_RENAME_RECORD, TEMP_MARKER};
        let dir = disk_vault();
        let temp = format!("{TEMP_MARKER}rename-plan.md");
        std::fs::write(dir.path().join(&temp), "# Plan\n").unwrap();
        std::fs::write(dir.path().join("Work"), "a file, not a folder").unwrap();
        let record = format!(r#"[{{"from":"Work/plan.md","temp":"{temp}"}}]"#);
        std::fs::write(dir.path().join(CASE_RENAME_RECORD), &record).unwrap();
        test_support::assert_one_warning(
            &logged_open(dir.path()),
            "case-only rename recovery failed; files keep temporary names until the next open: ",
        );
        // A vault whose recovery succeeds logs nothing, and the file is back.
        std::fs::remove_file(dir.path().join("Work")).unwrap();
        assert_eq!(logged_open(dir.path()), "");
        assert!(dir.path().join("Work/plan.md").is_file());
    }

    // R-3.13.3: an eviction while a session is being opened (it holds the vault's mirror but is
    // not in `open` yet) keeps that mirror, so the session and later calls share it.
    #[test]
    fn a_mirror_held_by_a_session_being_opened_survives_eviction() {
        let (held, idle, open) = (VaultId::random(), VaultId::random(), VaultId::random());
        let mut mirrors: HashMap<VaultId, Arc<Mirror>> = [&held, &idle, &open]
            .into_iter()
            .map(|v| (v.clone(), Arc::new(Mirror::new(v.clone()))))
            .collect();
        let opening = Arc::clone(&mirrors[&held]);
        let in_use = std::collections::HashSet::from([open.clone()]);
        retain_mirrors(&mut mirrors, &in_use);
        assert!(Arc::ptr_eq(&mirrors[&held], &opening));
        assert!(mirrors.contains_key(&open));
        assert!(!mirrors.contains_key(&idle));
        // Once nothing holds it, it goes too.
        drop(opening);
        retain_mirrors(&mut mirrors, &std::collections::HashSet::new());
        assert!(mirrors.is_empty());
    }
}
