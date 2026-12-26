// SPDX-License-Identifier: AGPL-3.0-or-later
//! The MCP server: tools, resources and prompts over [`VaultService`] (R-3.3.40 to R-3.3.47).

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, GetPromptRequestParams,
    GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, Prompt, PromptArgument, PromptMessage,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, Role, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::{NotificationContext, RequestContext};
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Value, json};
use vault_core::history::actor::sanitised_name;
use vault_core::history::{Actor, AgentDetails};
use vault_core::paths::VaultPath;
use vault_core::session::Session;
use vault_core::vault::reads;
use vault_core::vault::{VaultConfig, presence, work_on_task_prompt};

use crate::guide::{GUIDE_URI, full_guide};
use crate::service::{TOOLS, VaultService, read_target, vault_json};
use crate::{ToolError, args};

/// The prompts the server offers: name, description and the text it returns.
pub const PROMPTS: [(&str, &str, &str); 3] = [
    (
        "daily-review",
        "Review today: overdue and due tasks, today's agenda, and what changed recently.",
        "Review my day in this vault. 1) Call `query_tasks` with `due:<=today is:open` sorted by `p, due` and list them. 2) Call `agenda` for today. 3) Call `recent_changes` since yesterday and summarise what changed and who changed it. 4) Suggest what to do first and what to reschedule; ask me before changing anything. Never remove `@id` tokens.",
    ),
    (
        "weekly-review",
        "Review the week: done, overdue, upcoming and stale tasks per project.",
        "Run a weekly review of this vault. 1) `query_tasks` with `done:last7d` grouped by project: what got done. 2) `query_tasks` with `due:overdue is:open`: what slipped. 3) `agenda` for the next 7 days. 4) `query_tasks` with `project:none is:open`: the inbox. Summarise per project and propose changes as a list; ask before writing. Never remove `@id` tokens.",
    ),
    (
        "triage-inbox",
        "Assign a project to each inbox task.",
        "Triage my inbox. Call `query_tasks` with `project:none is:open`. For each task, propose one of the existing projects (see the projects in `query_tasks` results and the notes with `type: project`) by its key and, once I agree, call `update_task` with `fields: {\"project\": \"<key>\"}` or `move_task`. A project that doesn't exist is refused (`not_found`): if none fits, ask me whether to make one, and only once I agree create it first (`write_note` of `<Name>/index.md` with `type: project` in its frontmatter). Keep every other token as it is and never remove `@id` tokens.",
    ),
];

/// The prompt that hands an agent one task (R-3.3.91): its name and description. Its text is
/// "Give this to an agent"'s ready prompt ([`work_on_task_prompt`]), for the task its `id`
/// argument names.
pub const WORK_ON_TASK: (&str, &str) = (
    "work-on-task",
    "Work on one task: read its context with get_task_context, claim it, ask for decisions through a blocker task, and complete it.",
);

/// The actor for a client (R-3.3.41): `agent:<clientInfo.name>` with whitespace and control
/// characters replaced by `-`, cut at 128 bytes on a character boundary, or `agent:unknown`.
#[must_use]
pub fn actor_for(client_name: Option<&str>) -> Actor {
    Actor::Agent(sanitised_name(client_name.unwrap_or("")))
}

/// What a vault id keeps unencoded in a resource URI (R-3.3.46): letters, digits and `-._~`.
const ID_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// What a note path keeps unencoded (R-3.3.46): the same, plus `/` between its segments.
const PATH_SET: &AsciiSet = &ID_SET.remove(b'/');

fn unpercent(s: &str) -> Option<String> {
    percent_decode_str(s)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}

/// A vault's session, shared by the calls on it.
pub type SharedSession = Arc<Mutex<Session>>;

/// Opens a vault's session for one request, up to date with its files.
type Opener = dyn Fn() -> Result<SharedSession, ToolError> + Send + Sync;

/// Reads a vault's settings without opening its session.
type Settings = dyn Fn() -> Result<VaultConfig, ToolError> + Send + Sync;

/// A session opened on first use, at most once per request (R-3.3.48).
struct Lazy {
    open: Box<Opener>,
    settings: Option<Box<Settings>>,
    opened: OnceLock<Result<SharedSession, ToolError>>,
}

/// One vault a caller may use (R-3.3.48). Its session is opened (and caught up with the files)
/// only when a tool, resource or prompt of the request uses the vault, so a call on one vault
/// never opens or refreshes the others in scope.
#[derive(Clone)]
pub struct CallerVault {
    /// How tools and resource URIs name the vault (`vault` argument, `vault://<id>/…`).
    pub id: String,
    /// Its display name.
    pub name: String,
    /// Whether the caller may only read it (a viewer).
    pub read_only: bool,
    lazy: Arc<Lazy>,
    /// How its claims are confirmed (R-3.4.30) and whether its `config.toml` sets agents'
    /// claim modes (R-3.3.79): stdio's service says; a server-side vault has no sync client to
    /// confirm with and takes no mode from a file any editor could change.
    claims: (crate::service::Confirm, bool),
}

impl CallerVault {
    /// A vault whose session is already open (stdio).
    #[must_use]
    pub fn open(id: String, name: String, read_only: bool, session: SharedSession) -> Self {
        Self::with(
            id,
            name,
            read_only,
            Box::new(move || Ok(Arc::clone(&session))),
            None,
        )
    }

    /// A vault whose session `open` opens on first use in the request, and whose settings
    /// (for `list_vaults`) `settings` reads without opening the session (`allmend-server`).
    #[must_use]
    pub fn lazy(
        id: String,
        name: String,
        read_only: bool,
        open: impl Fn() -> Result<SharedSession, ToolError> + Send + Sync + 'static,
        settings: impl Fn() -> Result<VaultConfig, ToolError> + Send + Sync + 'static,
    ) -> Self {
        Self::with(
            id,
            name,
            read_only,
            Box::new(open),
            Some(Box::new(settings)),
        )
    }

    fn with(
        id: String,
        name: String,
        read_only: bool,
        open: Box<Opener>,
        settings: Option<Box<Settings>>,
    ) -> Self {
        Self {
            id,
            name,
            read_only,
            lazy: Arc::new(Lazy {
                open,
                settings,
                opened: OnceLock::new(),
            }),
            claims: (crate::service::Confirm::None, false),
        }
    }

    /// The same vault, its claims confirmed by `confirm` and agents' claim modes read from its
    /// `config.toml` when `config_modes` (a local vault, R-3.3.79, R-3.4.30).
    #[must_use]
    pub fn with_claims(mut self, confirm: crate::service::Confirm, config_modes: bool) -> Self {
        self.claims = (confirm, config_modes);
        self
    }

    /// The vault's session, opened on the first call in this request; later calls (and clones)
    /// get the same one, or the same error.
    ///
    /// # Errors
    /// Whatever opening it returned (for example `vault_not_initialised`).
    pub fn session(&self) -> Result<SharedSession, ToolError> {
        self.lazy.opened.get_or_init(|| (self.lazy.open)()).clone()
    }

    /// Whether this request has opened the vault's session (for tests and diagnostics).
    #[must_use]
    pub fn is_opened(&self) -> bool {
        self.lazy.opened.get().is_some()
    }

    /// The vault's settings: from its session when it is open (or has no other source), else
    /// read without opening it.
    ///
    /// # Errors
    /// As [`CallerVault::session`], or reading the settings failed.
    pub fn config(&self) -> Result<VaultConfig, ToolError> {
        match (&self.lazy.settings, self.lazy.opened.get()) {
            (Some(settings), None) => settings(),
            _ => Ok(self
                .session()?
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .config()
                .as_ref()
                .clone()),
        }
    }
}

impl std::fmt::Debug for CallerVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallerVault")
            .field("id", &self.id)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

/// Who is calling and which vaults they may use, for one request (R-3.3.48).
#[derive(Debug, Clone)]
pub struct Caller {
    /// The actor their writes are attributed to.
    pub actor: Actor,
    /// Their instance, for claims (R-3.3.79): a remote MCP session's id; stdio's from the
    /// service (`allmend mcp --instance`, else one per process).
    pub instance: Option<String>,
    /// The vaults in scope.
    pub vaults: Vec<CallerVault>,
}

/// Works out the caller of each request: stdio has one vault and the client's name; `allmend-server`
/// authenticates the request's HTTP parts (in `RequestContext::extensions`) per request.
pub trait Resolver: Send + Sync + 'static {
    /// The caller of this request.
    ///
    /// # Errors
    /// A [`ToolError`] (for example `vault_not_initialised`, or an authentication failure)
    /// returned to the client as the tool's error.
    fn caller(&self, ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError>;

    /// The caller for `tools/list` and the guide resource, which need only the vaults' access,
    /// not their content:
    /// [`Resolver::caller`] by default; stdio skips re-reading the vault.
    ///
    /// # Errors
    /// As [`Resolver::caller`].
    fn listing_caller(&self, ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        self.caller(ctx)
    }

    /// The span to work under for this request, so the logs of resolving the caller and of the
    /// tool itself carry the request's trace id (`allmend-server`: the HTTP request's span). Tools run
    /// on blocking threads outside the transport's tasks, so the span is entered there. None by
    /// default.
    fn span(&self, _ctx: &RequestContext<RoleServer>) -> tracing::Span {
        tracing::Span::none()
    }

    /// The client (named `client`, its `clientInfo.name`) sent `initialized` or a request (a
    /// tool or resource call or listing): stdio
    /// notes its presence (R-3.3.83). Nothing by default. Blocking.
    fn seen(&self, _client: Option<&str>) {}

    /// A read tool (`get_task`, `get_task_context`, `read_note`, `get_backlinks`) answered
    /// `caller` with `result` for `args`: stdio notes it in this device's read log (R-3.3.97).
    /// Nothing by default (`allmend-server` keeps no read log). Blocking.
    fn read(&self, _caller: &Caller, _tool: &str, _args: &Value, _result: &Value) {}

    /// The model kept for this request (R-3.3.112), ahead of the one this server's own memory
    /// holds: `allmend-server` keeps the model a session stated per MCP session, so every
    /// replica serving the session records the latest one, and the model a request without a
    /// session stated per agent token, for that token's later requests without a session
    /// (protocol 2026-07-28 is served statelessly). None by default: stdio's session is the
    /// process. Blocking.
    fn kept_model(&self, _ctx: &RequestContext<RoleServer>) -> Option<String> {
        None
    }

    /// The caller of this request stated `model` with `set_model` (R-3.3.112): `allmend-server`
    /// keeps it per MCP session, or per agent token when the request has none. Nothing by
    /// default.
    /// Blocking.
    fn keep_model(&self, _ctx: &RequestContext<RoleServer>, _model: &str) {}
}

/// The request `_meta` key whose string value is the model for that request only (R-3.3.112).
pub const MODEL_META_KEY: &str = "app.allmend/model";

/// The tools whose successful calls the read log notes (R-3.3.97).
const READ_TOOLS: [&str; 4] = ["get_task", "get_task_context", "read_note", "get_backlinks"];

/// Stdio: one vault, reloaded before each request, the actor from `allmend mcp --as` or else
/// `clientInfo` (R-3.3.41, R-3.3.82), its presence noted on this device (R-3.3.83), and its
/// reads in the read log (R-3.3.97).
struct StdioResolver {
    service: VaultService,
    read_only: bool,
    actor: Option<Actor>,
    /// When this server last wrote its presence, and whether a failed write was logged.
    presence: Mutex<(Option<jiff::Timestamp>, bool)>,
    /// Whether a failed read-log write was logged (once per run, R-3.3.97).
    read_log_failed: AtomicBool,
}

impl StdioResolver {
    fn actor(&self, client: Option<&str>) -> Actor {
        self.actor.clone().unwrap_or_else(|| actor_for(client))
    }

    fn caller_with(&self, ctx: &RequestContext<RoleServer>, name: String) -> Caller {
        let client = ctx.peer.peer_info().map(|i| i.client_info.name.clone());
        Caller {
            actor: self.actor(client.as_deref()),
            instance: self.service.instance().map(str::to_owned),
            vaults: vec![
                CallerVault::open(name.clone(), name, self.read_only, self.service.handle())
                    .with_claims(self.service.confirm().clone(), self.service.config_modes()),
            ],
        }
    }
}

impl Resolver for StdioResolver {
    fn caller(&self, ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        let name = self.service.refreshed().config().name.clone();
        Ok(self.caller_with(ctx, name))
    }

    fn listing_caller(&self, ctx: &RequestContext<RoleServer>) -> Result<Caller, ToolError> {
        Ok(self.caller_with(ctx, self.service.vault_name()))
    }

    fn seen(&self, client: Option<&str>) {
        let Actor::Agent(name) = self.actor(client) else {
            return;
        };
        let (fs, now) = {
            let handle = self.service.handle();
            let session = handle.lock().unwrap_or_else(PoisonError::into_inner);
            (
                Arc::clone(session.vault().fs()),
                session.vault().clock().now(),
            )
        };
        let mut last = self.presence.lock().unwrap_or_else(PoisonError::into_inner);
        if !presence::due(last.0, now) {
            return;
        }
        let record = presence::Presence {
            name,
            last_seen: now,
            client: client.map(sanitised_name),
            read_only: self.read_only,
            instance: self.service.instance().map(str::to_owned),
            mount: presence::mount_of_vault(fs.as_ref()),
        };
        // Tried at most once a minute, written or not: a folder that can't be written costs no
        // write attempt on every request (R-3.3.83).
        last.0 = Some(now);
        if let Err(error) = presence::record(fs.as_ref(), &record) {
            // Presence is only "last used" on this device: a vault folder the agent can't write
            // (mounted read-only) costs nothing else, so it is a warning, once.
            if !last.1 {
                last.1 = true;
                tracing::warn!("could not note the agent's presence: {error}");
            }
        }
    }

    fn read(&self, caller: &Caller, tool: &str, args: &Value, result: &Value) {
        if !matches!(caller.actor, Actor::Agent(_)) {
            return;
        }
        let (fs, time, task, (kind, path, id)) = {
            let handle = self.service.handle();
            let session = handle.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(target) = read_target(&session, tool, args, result) else {
                return;
            };
            let task = caller
                .instance
                .as_deref()
                .and_then(|i| session.held_task(&caller.actor.to_string(), i))
                .map(|t| t.to_string());
            (
                Arc::clone(session.vault().fs()),
                session.vault().clock().now(),
                task,
                target,
            )
        };
        let read = reads::Read {
            time,
            actor: caller.actor.to_string(),
            instance: caller.instance.clone(),
            kind,
            path,
            id,
            task,
        };
        if let Err(error) = reads::record(fs.as_ref(), &read) {
            // The log is device state: a folder the agent can't write costs one warning per run.
            if !self.read_log_failed.swap(true, Ordering::Relaxed) {
                tracing::warn!("could not note what the agent read: {error}");
            }
        }
    }
}

/// The MCP server: tools, resources and prompts over the vaults a [`Resolver`] puts in scope.
/// One per MCP session (stdio: the process; `allmend-server`: each session of the session-ful
/// protocol, and each request of protocol 2026-07-28, which has no session), so the model an
/// agent states with `set_model` holds for its session (R-3.3.112). Without a session,
/// `allmend-server`'s resolver keeps it per agent token ([`Resolver::kept_model`]); a request's
/// `_meta` [`MODEL_META_KEY`] wins over both for that request.
#[derive(Clone)]
pub struct McpServer {
    resolver: Arc<dyn Resolver>,
    /// The model the agent stated with `set_model` in this session (a stateless request's
    /// server lives for that request only).
    stated: Arc<Mutex<Option<String>>>,
    /// The model `allmend mcp --model` (or `ALLMEND_MODEL`) gives until the agent states one.
    default_model: Option<String>,
}

impl std::fmt::Debug for McpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpServer").finish_non_exhaustive()
    }
}

/// The tools a caller sees (R-3.3.42, R-3.3.48): the read tools, and the write tools when one
/// of their vaults is writable. Every schema has the optional `vault` argument.
#[must_use]
pub fn tools_for(caller: &Caller) -> Vec<Tool> {
    let writable = caller.vaults.iter().any(|v| !v.read_only);
    TOOLS
        .iter()
        .filter(|t| writable || t.read_only)
        .map(|t| {
            Tool::new(t.name, t.description, schema(t.name)).with_annotations(
                ToolAnnotations::new()
                    .read_only(t.read_only)
                    .destructive(t.destructive),
            )
        })
        .collect()
}

/// The vault a tool call is for (R-3.3.48): its `vault` argument (removed from `args`), or the
/// caller's only vault.
fn pick<'a>(caller: &'a Caller, args: &mut Value) -> Result<&'a CallerVault, ToolError> {
    let named = match args.as_object_mut().and_then(|o| o.remove("vault")) {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) => Some(id),
        Some(other) => {
            return Err(ToolError::new(
                "invalid_input",
                format!("`vault` must be a vault id, not {other}"),
            ));
        }
    };
    match (named, caller.vaults.as_slice()) {
        (Some(id), vaults) => vaults
            .iter()
            .find(|v| v.id == id)
            .ok_or_else(|| ToolError::new("not_found", format!("no vault `{id}` in scope"))),
        (None, [only]) => Ok(only),
        (None, []) => Err(ToolError::new("not_found", "no vault in scope")),
        (None, _) => Err(ToolError::new(
            "invalid_input",
            "give `vault`: you have several vaults (see list_vaults)",
        )),
    }
}

/// Runs one tool for a caller (R-3.3.48). Blocking: call it off the async runtime.
///
/// # Errors
/// As [`VaultService::call`], plus `not_found` for a vault out of scope and `read_only` for a
/// write to a read-only vault.
pub fn dispatch(caller: &Caller, name: &str, args: Value) -> Result<Value, ToolError> {
    dispatch_with(caller, name, args, None)
}

/// [`dispatch`], the caller's agent writes recording `details` (R-3.3.112).
///
/// # Errors
/// As [`dispatch`].
pub fn dispatch_with(
    caller: &Caller,
    name: &str,
    mut args: Value,
    details: Option<AgentDetails>,
) -> Result<Value, ToolError> {
    if name == "list_vaults" {
        let args = if args.is_null() { json!({}) } else { args };
        serde_json::from_value::<args::NoArgs>(args)
            .map_err(|e| ToolError::new("invalid_input", e.to_string()))?;
        let vaults: Vec<Value> = caller
            .vaults
            .iter()
            .map(|v| Ok(vault_json(&v.id, &v.name, v.read_only, &v.config()?)))
            .collect::<Result<_, ToolError>>()?;
        return Ok(json!({ "vaults": vaults }));
    }
    if !TOOLS.iter().any(|t| t.name == name) {
        return Err(ToolError::new("unknown_tool", format!("no tool `{name}`")));
    }
    let vault = pick(caller, &mut args)?;
    let (confirm, config_modes) = vault.claims.clone();
    VaultService::shared(vault.session()?)
        .with_confirm(confirm)
        .with_config_modes(config_modes)
        .with_agent_details(details)
        .call_as(
            name,
            args,
            &caller.actor,
            caller.instance.as_deref(),
            vault.read_only,
        )
}

impl McpServer {
    /// A server over one vault (stdio): `read_only` for a viewer (R-3.3.42), its writes
    /// attributed to the client's name (R-3.3.41).
    #[must_use]
    pub fn new(service: VaultService, read_only: bool) -> Self {
        Self::stdio(service, read_only, None)
    }

    /// A server over one vault (stdio) whose writes are attributed to `actor` when given
    /// (`allmend mcp --as`, R-3.3.82), else to the client's name (R-3.3.41).
    #[must_use]
    pub fn stdio(service: VaultService, read_only: bool, actor: Option<Actor>) -> Self {
        Self::with_resolver(Arc::new(StdioResolver {
            service,
            read_only,
            actor,
            presence: Mutex::new((None, false)),
            read_log_failed: AtomicBool::new(false),
        }))
    }

    /// A server whose callers and vaults are resolved per request (`allmend-server`'s `/mcp`).
    #[must_use]
    pub fn with_resolver(resolver: Arc<dyn Resolver>) -> Self {
        Self {
            resolver,
            stated: Arc::new(Mutex::new(None)),
            default_model: None,
        }
    }

    /// The same server, recording `model` on agent writes until the agent states its own with
    /// `set_model` (`allmend mcp --model`, `ALLMEND_MODEL`; R-3.3.112).
    #[must_use]
    pub fn with_model(mut self, model: Option<String>) -> Self {
        self.default_model = model;
        self
    }

    /// The model this request's agent writes record (R-3.3.112): the request's `_meta`
    /// [`MODEL_META_KEY`], else the one the resolver keeps (`allmend-server`, whose replicas
    /// each serve the same session: the latest `set_model` on any of them), else the one stated
    /// with `set_model` in this session's server, else the default. Blocking.
    fn model(&self, ctx: &RequestContext<RoleServer>) -> Option<String> {
        request_model(ctx)
            .or_else(|| self.resolver.kept_model(ctx))
            .or_else(|| {
                self.stated
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            })
            .or_else(|| self.default_model.clone())
    }
}

/// The model a request names in its `_meta` [`MODEL_META_KEY`] (R-3.3.112), as a part's text
/// (R-3.3.111); none when absent, not a string, or empty once cleaned.
#[must_use]
pub fn meta_model(meta: &rmcp::model::JsonObject) -> Option<String> {
    meta.get(MODEL_META_KEY)
        .and_then(Value::as_str)
        .and_then(AgentDetails::part)
}

fn request_model(ctx: &RequestContext<RoleServer>) -> Option<String> {
    meta_model(&ctx.meta.0.0)
}

/// What an agent's writes record beside its actor (R-3.3.111, R-3.3.112): the client's
/// `clientInfo` name and version, and `model`; `None` for a caller that is no agent, or when
/// nothing is known.
#[must_use]
pub fn agent_details(
    actor: &Actor,
    client: Option<&Implementation>,
    model: Option<&str>,
) -> Option<AgentDetails> {
    if !matches!(actor, Actor::Agent(_)) {
        return None;
    }
    AgentDetails {
        client: client.and_then(|c| AgentDetails::part(&c.name)),
        client_version: client.and_then(|c| AgentDetails::part(&c.version)),
        model: model.and_then(AgentDetails::part),
    }
    .non_empty()
}

/// `set_model`'s model (R-3.3.112), checked.
///
/// # Errors
/// `invalid_input`: the arguments are not `{model}`, or the model is empty.
pub fn set_model(args: Value) -> Result<String, ToolError> {
    let args = if args.is_null() { json!({}) } else { args };
    let a: args::SetModel =
        serde_json::from_value(args).map_err(|e| ToolError::new("invalid_input", e.to_string()))?;
    AgentDetails::model_text(&a.model).map_err(|e| {
        ToolError::new("invalid_input", e.to_string()).with_data(json!({ "field": "model" }))
    })
}

/// The resource URI of a note (R-3.3.46): `vault://<vault id>/<path>`, percent-encoded.
#[must_use]
pub fn uri(vault: &str, path: &VaultPath) -> String {
    format!(
        "vault://{}/{}",
        utf8_percent_encode(vault, ID_SET),
        utf8_percent_encode(path.as_str(), PATH_SET)
    )
}

/// The vault id and path of a resource URI, the inverse of [`uri`].
fn split_uri(uri: &str) -> Option<(String, VaultPath)> {
    let rest = uri.strip_prefix("vault://")?;
    let (id, path) = rest.split_once('/')?;
    Some((unpercent(id)?, VaultPath::new(&unpercent(path)?).ok()?))
}

fn parse_uri<'a>(caller: &'a Caller, uri: &str) -> Option<(&'a CallerVault, VaultPath)> {
    let (id, path) = split_uri(uri)?;
    let vault = caller.vaults.iter().find(|v| v.id == id)?;
    Some((vault, path))
}

/// A tool's input schema, with the optional `vault` argument every tool but `list_vaults` takes
/// (R-3.3.48).
fn schema(name: &str) -> Arc<rmcp::model::JsonObject> {
    let mut schema = (*args_schema(name)).clone();
    if !matches!(name, "list_vaults" | "set_model")
        && let Some(Value::Object(props)) = schema.get_mut("properties")
    {
        props.insert(
            "vault".to_owned(),
            json!({ "type": ["string", "null"], "description": "The vault's id (see list_vaults); optional when you have one vault." }),
        );
    }
    Arc::new(schema)
}

fn args_schema(name: &str) -> Arc<rmcp::model::JsonObject> {
    use rmcp::handler::server::common::schema_for_type as s;
    match name {
        "set_model" => s::<args::SetModel>(),
        "query_tasks" => s::<args::QueryTasks>(),
        "get_task" | "release_task" => s::<args::TaskById>(),
        "get_task_context" => s::<args::GetTaskContext>(),
        "claim_task" => s::<args::ClaimTask>(),
        "create_task" => s::<args::CreateTask>(),
        "capture" => s::<args::Capture>(),
        "update_task" => s::<args::UpdateTask>(),
        "complete_task" => s::<args::CompleteTask>(),
        "add_comment" => s::<args::AddComment>(),
        "edit_comment" => s::<args::EditComment>(),
        "delete_comment" => s::<args::DeleteComment>(),
        "list_procedures" => s::<args::ListProcedures>(),
        "start_procedure" => s::<args::StartProcedure>(),
        "move_task" => s::<args::MoveTask>(),
        "search" => s::<args::Search>(),
        "read_note" | "get_backlinks" => s::<args::NoteRef>(),
        "write_note" => s::<args::WriteNote>(),
        "edit_note" => s::<args::EditNote>(),
        "append_to_note" => s::<args::AppendToNote>(),
        "move_path" => s::<args::MovePath>(),
        "delete_path" => s::<args::DeletePath>(),
        "add_attachment" => s::<args::AddAttachment>(),
        "list_attachments" => s::<args::ListAttachments>(),
        "agenda" => s::<args::Agenda>(),
        "get_graph" => s::<args::GetGraph>(),
        "vault_stats" => s::<args::VaultStats>(),
        "recent_changes" => s::<args::RecentChanges>(),
        "note_history" => s::<args::NoteHistory>(),
        "read_version" => s::<args::ReadVersion>(),
        "restore_version" => s::<args::RestoreVersion>(),
        "deleted_notes" => s::<args::DeletedNotes>(),
        "undo" => s::<args::Undo>(),
        _ => s::<args::NoArgs>(),
    }
}

/// A tool result: the JSON as text and as structured content; errors are tool errors with the
/// [`ToolError`] as their structured content (R-3.3.40).
fn result(outcome: Result<Value, ToolError>) -> CallToolResult {
    match outcome {
        Ok(value) => {
            let mut r = CallToolResult::structured(value);
            r.is_error = Some(false);
            r
        }
        Err(e) => CallToolResult::structured_error(json!({ "error": e })),
    }
}

impl ServerHandler for McpServer {
    fn get_info(&self) -> ServerConfig {
        let caps = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build();
        ServerConfig::new(caps)
            .with_server_info(
                Implementation::new("allmend", env!("CARGO_PKG_VERSION")).with_title("Allmend"),
            )
            .with_instructions(vault_core::vault::GUIDE_ESSENTIALS)
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        let resolver = Arc::clone(&self.resolver);
        let client = client_name(&context.peer);
        // A presence that can't be noted is logged by the resolver; the join fails only when
        // the runtime is shutting down.
        let _ = tokio::task::spawn_blocking(move || resolver.seen(client.as_deref())).await;
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let resolver = Arc::clone(&self.resolver);
        let span = resolver.span(&context);
        let caller = tokio::task::spawn_blocking(move || {
            span.in_scope(|| {
                resolver.seen(client_name(&context.peer).as_deref());
                resolver.listing_caller(&context)
            })
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?
        .map_err(|e| ErrorData::invalid_params(e.to_string(), Some(json!({ "error": e }))))?;
        Ok(ListToolsResult::with_all_items(tools_for(&caller)))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let resolver = Arc::clone(&self.resolver);
        let name = request.name.into_owned();
        let args = request.arguments.map_or(Value::Null, Value::Object);
        let span = resolver.span(&context);
        let server = self.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let _entered = span.enter();
            resolver.seen(client_name(&context.peer).as_deref());
            let caller = resolver.caller(&context)?;
            // The client as this request names it (every request in revision 2026-07-28, the
            // handshake before it).
            let client = context.client_info();
            if name == "set_model" {
                let model = set_model(args)?;
                *server.stated.lock().unwrap_or_else(PoisonError::into_inner) = Some(model.clone());
                resolver.keep_model(&context, &model);
                let d =
                    agent_details(&caller.actor, client.as_ref(), Some(&model)).unwrap_or_default();
                return Ok(json!({
                    "model": model,
                    "client": d.client,
                    "client_version": d.client_version,
                }));
            }
            let details = agent_details(
                &caller.actor,
                client.as_ref(),
                server.model(&context).as_deref(),
            );
            // Only a read tool's arguments are kept for the read log (R-3.3.97).
            let kept = READ_TOOLS.contains(&name.as_str()).then(|| args.clone());
            let outcome = dispatch_with(&caller, &name, args, details);
            if let (Some(args), Ok(result)) = (&kept, &outcome) {
                resolver.read(&caller, &name, args, result);
            }
            outcome
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(result(outcome).into())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resolver = Arc::clone(&self.resolver);
        let span = resolver.span(&context);
        let resources = tokio::task::spawn_blocking(move || -> Result<Vec<Resource>, ToolError> {
            let _entered = span.enter();
            resolver.seen(client_name(&context.peer).as_deref());
            let caller = resolver.caller(&context)?;
            let mut out = vec![
                Resource::new(GUIDE_URI, "Allmend guide for agents")
                    .with_mime_type("text/markdown"),
            ];
            for v in &caller.vaults {
                for p in VaultService::shared(v.session()?).note_paths()? {
                    out.push(
                        Resource::new(uri(&v.id, &p), p.as_str()).with_mime_type("text/markdown"),
                    );
                }
            }
            Ok(out)
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?
        .map_err(|e| ErrorData::internal_error(e.message, None))?;
        Ok(ListResourcesResult::with_all_items(resources))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let resolver = Arc::clone(&self.resolver);
        let uri_text = request.uri.clone();
        let span = resolver.span(&context);
        let text = tokio::task::spawn_blocking(move || -> Result<String, ToolError> {
            let _entered = span.enter();
            resolver.seen(client_name(&context.peer).as_deref());
            // The guide is a constant: it needs the caller authenticated, not the vault re-read.
            if uri_text == GUIDE_URI {
                resolver.listing_caller(&context)?;
                return Ok(full_guide());
            }
            let caller = resolver.caller(&context)?;
            let (vault, path) = parse_uri(&caller, &uri_text).ok_or_else(|| {
                ToolError::new("not_found", format!("not a resource in scope: {uri_text}"))
            })?;
            VaultService::shared(vault.session()?).note_text(&path)
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?
        .map_err(|e| ErrorData::resource_not_found(e.message, None))?;
        let contents = ResourceContents::text(text, request.uri).with_mime_type("text/markdown");
        Ok(ReadResourceResult::new(vec![contents]).into())
    }

    fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListPromptsResult, ErrorData>> + Send + '_ {
        let prompts = PROMPTS
            .iter()
            .map(|(name, description, _)| {
                let focus = PromptArgument::new("focus")
                    .with_description("An optional project key or tag to focus on.")
                    .with_required(false);
                Prompt::new(*name, Some(*description), Some(vec![focus]))
            })
            .chain(std::iter::once({
                let id = PromptArgument::new("id")
                    .with_description("The task's id, e.g. `t-8f2k`.")
                    .with_required(true);
                let vault = PromptArgument::new("vault")
                    .with_description("The vault's id; optional when you have one vault.")
                    .with_required(false);
                Prompt::new(WORK_ON_TASK.0, Some(WORK_ON_TASK.1), Some(vec![id, vault]))
            }))
            .collect();
        std::future::ready(Ok(ListPromptsResult::with_all_items(prompts)))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        if request.name != WORK_ON_TASK.0 {
            return prompt(&request);
        }
        // The task's title comes from its vault, read as a `get_task` call would (R-3.3.91).
        let resolver = Arc::clone(&self.resolver);
        let span = resolver.span(&context);
        let arg = |k: &str| {
            request
                .arguments
                .as_ref()
                .and_then(|a| a.get(k))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let id = arg("id").ok_or_else(|| {
            ErrorData::invalid_params("`work-on-task` needs the task's `id`", None)
        })?;
        let vault = arg("vault");
        let task_id = id.clone();
        let title = tokio::task::spawn_blocking(move || -> Result<String, ToolError> {
            let _entered = span.enter();
            resolver.seen(client_name(&context.peer).as_deref());
            let caller = resolver.caller(&context)?;
            let task = dispatch(
                &caller,
                "get_task",
                json!({ "id": task_id, "vault": vault }),
            )?;
            Ok(task["task"]["title"]
                .as_str()
                .unwrap_or_default()
                .to_owned())
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?
        .map_err(prompt_error)?;
        let text = work_on_task_prompt(&id, &title, &[]);
        let message = PromptMessage::new(Role::User, ContentBlock::text(text));
        Ok(GetPromptResult::new(vec![message])
            .with_description(WORK_ON_TASK.1)
            .into())
    }
}

/// A prompt's failure as a JSON-RPC error: the caller's own mistake (an unknown task, a bad
/// argument) `invalid_params`, anything else (the vault failing, not initialised) an internal
/// error; either way with the structured error attached, as `list_tools` gives it.
fn prompt_error(e: ToolError) -> ErrorData {
    let data = Some(json!({ "error": e }));
    match e.code {
        "not_found" | "invalid_input" => ErrorData::invalid_params(e.message, data),
        _ => ErrorData::internal_error(e.message, data),
    }
}

/// The client's `clientInfo.name`, once it has introduced itself.
fn client_name(peer: &rmcp::service::Peer<RoleServer>) -> Option<String> {
    peer.peer_info().map(|i| i.client_info.name.clone())
}

/// The text of a prompt (R-3.3.47), with an optional `focus`.
fn prompt(request: &GetPromptRequestParams) -> Result<GetPromptResponse, ErrorData> {
    let (_, description, text) = PROMPTS
        .iter()
        .find(|(n, _, _)| *n == request.name)
        .ok_or_else(|| ErrorData::invalid_params(format!("no prompt `{}`", request.name), None))?;
    let mut text = (*text).to_owned();
    if let Some(focus) = request
        .arguments
        .as_ref()
        .and_then(|a| a.get("focus"))
        .and_then(Value::as_str)
    {
        let _ = write!(text, " Focus on `{focus}`.");
    }
    let message = PromptMessage::new(Role::User, ContentBlock::text(text));
    Ok(GetPromptResult::new(vec![message])
        .with_description(*description)
        .into())
}

/// Serves `server` over stdin and stdout until the client disconnects (R-3.3.40).
///
/// # Errors
/// The transport failed to start or the session ended abnormally.
pub async fn serve_stdio(
    server: McpServer,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let running = server.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_prompt_s_failure_keeps_its_code_and_tells_the_caller_s_mistake_from_a_server_failure() {
        // vault-mcp#5: every failure was `invalid_params`, without its code.
        use rmcp::model::ErrorCode;
        for (code, expected) in [
            ("not_found", ErrorCode::INVALID_PARAMS),
            ("invalid_input", ErrorCode::INVALID_PARAMS),
            ("vault_error", ErrorCode::INTERNAL_ERROR),
            ("vault_not_initialised", ErrorCode::INTERNAL_ERROR),
        ] {
            let e = prompt_error(ToolError::new(code, "why"));
            assert_eq!(e.code, expected, "{code}");
            assert_eq!(e.message, "why");
            assert_eq!(e.data.unwrap()["error"]["code"], code);
        }
    }

    #[test]
    fn r_3_3_46_a_vault_id_with_a_slash_is_encoded() {
        let path = VaultPath::new("notes/a b.md").unwrap();
        let u = uri("Work/Home", &path);
        assert_eq!(u, "vault://Work%2FHome/notes/a%20b.md");
        assert_eq!(split_uri(&u), Some(("Work/Home".to_owned(), path)));
        // `%+1` is not an escape: `+` is not a hex digit.
        assert_eq!(unpercent("%+1").as_deref(), Some("%+1"));
    }

    proptest! {
        // R-3.3.46: every listed URI reads back as the vault and path it was made from.
        #[test]
        fn uri_round_trips(id in "\\PC{1,20}", segs in prop::collection::vec("[A-Za-z0-9 é_%#?-]{1,8}", 1..4)) {
            let Ok(path) = VaultPath::new(&format!("{}.md", segs.join("/"))) else {
                return Ok(());
            };
            prop_assert_eq!(split_uri(&uri(&id, &path)), Some((id, path)));
        }
    }

    #[test]
    fn r_3_3_41_a_long_name_is_cut_at_128_bytes() {
        let name = "名".repeat(60); // 180 bytes
        let actor = actor_for(Some(&name));
        let Actor::Agent(cut) = &actor else {
            panic!("{actor}")
        };
        assert_eq!(cut, &"名".repeat(42)); // 126 bytes: a 43rd would pass 128
        assert_eq!(
            actor_for(Some(&"a".repeat(200))).to_string().len(),
            "agent:".len() + 128
        );
    }
}
