// SPDX-License-Identifier: AGPL-3.0-or-later
//! The account HTTP API (JSON; errors as problem+json, [`error`]).
//!
//! Routes (all JSON; "device" means `Authorization: Bearer vlt_dev_…`, or the web app's session
//! cookie with `X-Allmend-Client: web` on every request that changes anything, R-3.8.17):
//!
//! | Method | Path | Auth |
//! |---|---|---|
//! | GET | `/healthz`, `/readyz` | none |
//! | GET | `/info`, `/.well-known/allmend` | none (R-3.8.20, R-3.8.22) |
//! | POST | `/auth/signup` | none |
//! | POST | `/auth/login` | none |
//! | POST | `/auth/logout` | device |
//! | GET | `/me` | device |
//! | GET | `/server/accounts` | device (the operator only, R-3.8.23) |
//! | DELETE | `/server/accounts/{user_id}` | device (the operator only, R-3.8.23) |
//! | PUT, DELETE | `/server/accounts/{user_id}/operator`, `/disabled` | device (the operator only, R-3.8.23) |
//! | PUT | `/server/signup` | device (the operator only, R-3.8.23) |
//! | GET | `/me/devices` | device |
//! | DELETE | `/me/devices/{device_id}` | device |
//! | POST | `/client-errors` | device |
//! | GET, POST | `/vaults` | device |
//! | POST | `/vaults/import` | device (body: a history archive, R-3.8.24) |
//! | GET | `/vaults/{vault_id}/export` | device (R-3.8.24) |
//! | GET, PATCH, DELETE | `/vaults/{vault_id}` | device |
//! | GET | `/vaults/{vault_id}/members` | device |
//! | PATCH, DELETE | `/vaults/{vault_id}/members/{user_id}` | device |
//! | POST | `/vaults/{vault_id}/transfer` | device |
//! | POST | `/vaults/{vault_id}/restore` | device (the deleted vault's account owner, R-3.8.12) |
//! | GET, POST | `/vaults/{vault_id}/invites` | device |
//! | DELETE | `/vaults/{vault_id}/invites/{invite_id}` | device |
//! | POST | `/invites/accept` | device |
//! | GET | `/vaults/{vault_id}/agent-tokens` | device |
//! | GET, PUT | `/vaults/{vault_id}/blobs/{hash}` | device or agent |
//! | POST | `/vaults/{vault_id}/blobs/missing` | device or agent |
//! | GET | `/vaults/{vault_id}/head`, `/manifest`, `/events` | device or agent |
//! | GET | `/vaults/{vault_id}/events?live={participant}` | device (R-3.9.15) |
//! | POST | `/vaults/{vault_id}/presence`, `/vaults/{vault_id}/relay` | device (R-3.9.15, R-3.9.16) |
//! | GET, POST | `/vaults/{vault_id}/changes` | device or agent |
//! | GET | `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource[/mcp]` | none |
//! | POST | `/oauth/register`, `/oauth/token` | none (OAuth) |
//! | GET, POST | `/oauth/authorize`; POST `/oauth/consent` | browser (sign-in form) |
//! | GET, POST | `/agent-tokens` | device |
//! | DELETE | `/agent-tokens/{token_id}` | device |
//! | GET, POST, DELETE | `/mcp` | agent token (OAuth access or by hand; streamable HTTP, R-3.13.1) |
//! | GET | any other path, with `[web] dir` set | none: the web app's files (R-3.8.19) |
//!
//! Every handler that touches a vault loads the caller's standing in that vault and asks
//! [`authz`](crate::authz) before any vault-scoped query (R-3.8.13).

mod accounts;
mod agent_tokens;
mod client_errors;
pub mod error;
mod extract;
mod health;
mod hosting;
mod invites;
mod live;
mod moving;
mod oauth;
mod operators;
mod sync;
mod vaults;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use axum::Router;
use axum::extract::{DefaultBodyLimit, MatchedPath, Request, State};
use axum::http::HeaderValue;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use opentelemetry::trace::TraceContextExt as _;
use tower_http::catch_panic::CatchPanicLayer;
use tracing::Instrument as _;
use tracing_opentelemetry::OpenTelemetrySpanExt as _;

pub use agent_tokens::valid_name as valid_agent_token_name;
pub use error::ApiError;
pub use extract::valid_display_name;
pub use sync::valid_client_change_id;

use crate::clock::Clock;
use crate::config::{Config, SignupMode};
use crate::db::Db;
use crate::ratelimit::{LimitError, Limiter, Limiters};
use crate::sync::Sync;
use crate::telemetry::{HttpMetrics, TraceId, extract_parent, with_trace_id};
use vault_store::Store;

/// The largest request body accepted (the account API takes small JSON documents).
pub const BODY_LIMIT: usize = 64 * 1024;
/// The history imports one process runs at once (R-3.8.24); more wait their turn before their
/// archive is read.
pub const IMPORTS_AT_ONCE: usize = 2;

/// What every handler can reach.
#[derive(Debug, Clone)]
pub struct AppState {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    db: Db,
    clock: Clock,
    signup: SignupMode,
    trust_forwarded_for: bool,
    limits: Limiters,
    ready: AtomicBool,
    metrics: HttpMetrics,
    gc_metrics: crate::telemetry::GcMetrics,
    sync: Arc<Sync>,
    max_blob_bytes: usize,
    /// `[sync] max_import_history_bytes` (R-3.8.24).
    max_import_history_bytes: usize,
    /// The history imports this process runs at once (R-3.8.24): each holds up to
    /// `max_import_history_bytes` of changes, so a few at a time bound the memory they take.
    imports: Arc<tokio::sync::Semaphore>,
    events_recheck: std::time::Duration,
    public_url: String,
    cors_origins: Vec<String>,
    web_dir: Option<std::path::PathBuf>,
    /// The name `GET /info` gives (R-3.8.20).
    name: String,
    /// The quotas per account (R-3.8.21).
    quotas: crate::config::HostedConfig,
    mcp: crate::config::McpConfig,
    /// How long a deleted vault can be restored, in seconds (R-3.8.12).
    deleted_vault_keep_secs: i64,
}

impl AppState {
    /// The state for a server with this config, account database, vault store (one that passed
    /// the probe) and clock, recording metrics through the global meter provider (a no-op unless
    /// telemetry export is on).
    #[must_use]
    pub fn new(config: &Config, db: Db, store: Store, clock: Clock) -> Self {
        Self::with_meter(
            config,
            db,
            store,
            clock,
            &opentelemetry::global::meter(crate::telemetry::SERVICE_NAME),
        )
    }

    /// The same, recording metrics through `meter`.
    #[must_use]
    pub fn with_meter(
        config: &Config,
        db: Db,
        store: Store,
        clock: Clock,
        meter: &opentelemetry::metrics::Meter,
    ) -> Self {
        let sync = Arc::new(Sync::new(store, config.sync, &db));
        let limits = Limiters::new(&config.limits, &db);
        Self {
            inner: Arc::new(Inner {
                db,
                clock,
                signup: config.signup.mode,
                trust_forwarded_for: config.proxy.trust_forwarded_for,
                limits,
                ready: AtomicBool::new(true),
                metrics: HttpMetrics::new(meter),
                gc_metrics: crate::telemetry::GcMetrics::new(meter),
                sync,
                max_blob_bytes: config.sync.max_blob_bytes,
                max_import_history_bytes: config.sync.max_import_history_bytes,
                imports: Arc::new(tokio::sync::Semaphore::new(IMPORTS_AT_ONCE)),
                events_recheck: std::time::Duration::from_secs(config.sync.events_recheck_secs),
                public_url: config.public_url.clone(),
                cors_origins: config.cors.allowed_origins.clone(),
                web_dir: config.web.dir.clone(),
                name: config.display_name(),
                quotas: config.hosted,
                mcp: config.mcp,
                deleted_vault_keep_secs: config.gc.deleted_vault_keep_secs(),
            }),
        }
    }

    /// The GC metrics.
    #[must_use]
    pub fn gc_metrics(&self) -> &crate::telemetry::GcMetrics {
        &self.inner.gc_metrics
    }

    /// The sync engine.
    #[must_use]
    pub fn sync(&self) -> &Sync {
        &self.inner.sync
    }

    /// Starts relaying other replicas' revision announcements to this process's event streams
    /// (Postgres only; ends at once on SQLite, and when the server shuts down).
    #[must_use]
    pub fn start_relay(&self) -> tokio::task::JoinHandle<()> {
        // In its own span, so its log lines carry a trace id (E9).
        // The live presence's sweep beside it (R-3.9.15): it ends with the server, as the relay.
        let sync = Arc::clone(&self.inner.sync);
        tokio::spawn(
            async move {
                tokio::join!(Arc::clone(&sync).relay(), sync.live_sweep());
            }
            .instrument(crate::telemetry::job_span("relay")),
        )
    }

    /// Now, by the server's clock (unix seconds).
    #[must_use]
    pub fn now_secs(&self) -> i64 {
        self.inner.clock.now()
    }

    /// The quotas per account (R-3.8.21): none without `[hosted]`.
    pub(crate) fn quotas(&self) -> crate::config::HostedConfig {
        self.inner.quotas
    }

    /// Who may sign up now (R-3.8.2, R-3.8.23): the mode an operator set on the Server page,
    /// else the config file's `[signup] mode`.
    async fn signup_mode(&self) -> Result<SignupMode, crate::db::DbError> {
        Ok(self
            .db()
            .stored_signup_mode()
            .await?
            .unwrap_or(self.inner.signup))
    }

    /// The URL clients reach this server at.
    fn public_url(&self) -> &str {
        &self.inner.public_url
    }

    /// How long a deleted vault can be restored, in seconds (R-3.8.12).
    fn deleted_vault_keep_secs(&self) -> i64 {
        self.inner.deleted_vault_keep_secs
    }

    /// The account database.
    #[must_use]
    pub fn database(&self) -> &Db {
        &self.inner.db
    }

    fn db(&self) -> &Db {
        &self.inner.db
    }

    fn now(&self) -> i64 {
        self.inner.clock.now()
    }

    /// Takes one request from a limiter's bucket for `key`.
    async fn limit(limiter: &Limiter, key: &str) -> Result<(), ApiError> {
        limiter.check(key).await.map_err(|e| match e {
            LimitError::Limited(wait) => ApiError::RateLimited(wait),
            LimitError::Db(e) => e.into(),
        })
    }

    /// Deletes the shared rate-limit buckets that have filled up again (R-3.8.10; Postgres
    /// only). Returns how many.
    ///
    /// # Errors
    /// Database failures.
    pub async fn prune_rate_limits(&self) -> Result<u64, crate::db::DbError> {
        self.inner.limits.prune().await
    }
}

/// The routes browser-based MCP clients call from other origins (OAuth metadata, registration,
/// token), with CORS for the configured origins only (R-3.11.8).
fn cross_origin(state: &AppState) -> Router<AppState> {
    // An OPTIONS route on each, so the CORS layer sees preflight requests before the router's
    // method-not-allowed fallback answers them.
    let preflight = || async { axum::http::StatusCode::NO_CONTENT };
    Router::new()
        .route(
            "/.well-known/oauth-authorization-server",
            get(oauth::server_metadata).options(preflight),
        )
        .route(
            "/.well-known/oauth-protected-resource",
            get(oauth::resource_metadata).options(preflight),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(oauth::resource_metadata).options(preflight),
        )
        .route("/oauth/register", post(oauth::register).options(preflight))
        .route("/oauth/token", post(oauth::token).options(preflight))
        .layer(cors_layer(&state.inner.cors_origins))
}

/// `/mcp`: the MCP tools over streamable HTTP (rmcp), for agent and OAuth access tokens
/// (R-3.13.1, R-3.13.7), with CORS outermost so preflight requests need no token.
fn mcp_routes(state: &AppState) -> Router<AppState> {
    use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
    use rmcp::transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService,
    };
    let sessions = Arc::new(crate::mcp::Sessions::new(state.clone(), state.inner.mcp));
    let resolver: Arc<dyn vault_mcp::Resolver> = Arc::new(crate::mcp::StoreResolver::new(sessions));
    let mut config = StreamableHttpServerConfig::default();
    config.json_response = true;
    // rmcp checks Host against DNS rebinding: this server's public host, and loopback.
    let public_host = crate::oauth::redirect_host(&state.inner.public_url);
    config.allowed_hosts = vec![
        public_host,
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "[::1]".to_owned(),
    ];
    // Browser origins: the CORS allow-list; with none, every request that carries an Origin is
    // refused (rmcp would otherwise skip the check for an empty list).
    config.allowed_origins.clone_from(&state.inner.cors_origins);
    // Sessions in the account database, so any replica takes one over (R-3.13.9).
    config.session_store = Some(Arc::new(crate::mcp::shared::DbSessionStore::new(
        state.clone(),
    )));
    // MCP's streams end when the server shuts down, as the sync event streams do (R-3.8.16), so
    // a replica stops gracefully while agents are connected to it.
    let ending = config.cancellation_token.clone();
    let mut closing = state.sync().closing();
    tokio::spawn(async move {
        while !*closing.borrow_and_update() {
            if closing.changed().await.is_err() {
                break;
            }
        }
        ending.cancel();
    });
    let config = config.enforce_origin_validation();
    let service = StreamableHttpService::new(
        move || Ok(vault_mcp::McpServer::with_resolver(Arc::clone(&resolver))),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(state.clone(), mcp_auth))
        .layer(cors_layer(&state.inner.cors_origins))
}

/// Authenticates `/mcp` requests and puts the agent in the request's extensions for the resolver.
async fn mcp_auth(State(state): State<AppState>, mut request: Request, next: Next) -> Response {
    match crate::mcp::authenticate(&state, request.headers()).await {
        Ok(agent) => {
            request.extensions_mut().insert(agent);
            request
                .extensions_mut()
                .insert(crate::mcp::RequestSpan(tracing::Span::current()));
            next.run(request).await
        }
        Err(e) => crate::mcp::challenge(&state.inner.public_url, e),
    }
}

/// CORS for the configured origins (exact matches; none by default, R-3.11.8): no credentials,
/// the headers MCP clients send allowed, and `WWW-Authenticate`, `Mcp-Session-Id` and
/// `Mcp-Protocol-Version` exposed.
pub fn cors_layer(origins: &[String]) -> tower_http::cors::CorsLayer {
    use axum::http::{HeaderName, Method, header};
    let origins: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    let mcp = |name: &'static str| HeaderName::from_static(name);
    tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::POST, Method::DELETE])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            mcp("mcp-protocol-version"),
            mcp("mcp-session-id"),
            mcp("mcp-method"),
            mcp("last-event-id"),
        ])
        .expose_headers([
            header::WWW_AUTHENTICATE,
            mcp("mcp-session-id"),
            mcp("mcp-protocol-version"),
            mcp("x-trace-id"),
        ])
        .max_age(std::time::Duration::from_secs(600))
}

/// The operator's routes (R-3.8.23): the accounts, the operators and who may sign up.
fn operator_routes() -> Router<AppState> {
    Router::new()
        .route("/server/accounts", get(operators::accounts))
        .route(
            "/server/accounts/{user_id}",
            delete(operators::remove_account),
        )
        .route(
            "/server/accounts/{user_id}/operator",
            put(operators::make_operator).delete(operators::stop_being_operator),
        )
        .route(
            "/server/accounts/{user_id}/disabled",
            put(operators::disable).delete(operators::enable),
        )
        .route("/server/signup", put(operators::set_signup))
}

/// The router with every route and the middleware (trace ids, panics, body limit, CORS).
pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(health::healthz))
        .route("/readyz", get(health::readyz))
        .route("/info", get(hosting::info))
        .route("/.well-known/allmend", get(hosting::well_known))
        .route("/auth/signup", post(accounts::signup))
        .route("/auth/login", post(accounts::login))
        .route("/auth/logout", post(accounts::logout))
        .route("/me", get(accounts::me))
        .route("/me/devices", get(accounts::list_devices))
        .merge(operator_routes())
        .route("/me/devices/{device_id}", delete(accounts::revoke_device))
        .route("/client-errors", post(client_errors::report))
        .route("/vaults", get(vaults::list).post(vaults::create))
        // The archive streams in, line by line, each at most a file's size (R-3.8.24).
        .route(
            "/vaults/import",
            post(moving::import).layer(DefaultBodyLimit::disable()),
        )
        .route("/vaults/{vault_id}/export", get(moving::export))
        .route(
            "/vaults/{vault_id}",
            get(vaults::show)
                .patch(vaults::rename)
                .delete(vaults::delete),
        )
        .route("/vaults/{vault_id}/members", get(vaults::list_members))
        .route(
            "/vaults/{vault_id}/members/{user_id}",
            patch(vaults::change_role).delete(vaults::remove_member),
        )
        .route("/vaults/{vault_id}/transfer", post(vaults::transfer))
        .route("/vaults/{vault_id}/restore", post(vaults::restore))
        .route(
            "/vaults/{vault_id}/invites",
            get(invites::list).post(invites::create),
        )
        .route(
            "/vaults/{vault_id}/invites/{invite_id}",
            delete(invites::revoke),
        )
        .route("/invites/accept", post(invites::accept))
        .merge(cross_origin(&state))
        .merge(mcp_routes(&state))
        .route(
            "/oauth/authorize",
            get(oauth::authorize).post(oauth::sign_in),
        )
        .route("/oauth/consent", post(oauth::consent))
        .route(
            "/vaults/{vault_id}/blobs/{hash}",
            get(sync::get_blob)
                .put(sync::put_blob)
                .layer(DefaultBodyLimit::max(state.inner.max_blob_bytes)),
        )
        .route(
            "/vaults/{vault_id}/blobs/missing",
            post(sync::missing_blobs).layer(DefaultBodyLimit::max(sync::PUSH_BODY_LIMIT)),
        )
        .route("/vaults/{vault_id}/head", get(sync::head))
        .route("/vaults/{vault_id}/manifest", get(sync::manifest))
        .route(
            "/vaults/{vault_id}/changes",
            get(sync::changes)
                .post(sync::push)
                .layer(DefaultBodyLimit::max(sync::PUSH_BODY_LIMIT)),
        )
        .route("/vaults/{vault_id}/events", get(sync::events))
        .route("/vaults/{vault_id}/presence", post(live::presence))
        .route(
            "/vaults/{vault_id}/relay",
            post(live::relay).layer(DefaultBodyLimit::max(crate::live::RELAY_BODY_LIMIT)),
        )
        .route(
            "/vaults/{vault_id}/agent-tokens",
            get(agent_tokens::list_for_vault),
        )
        .route(
            "/agent-tokens",
            get(agent_tokens::list_own).post(agent_tokens::create),
        )
        .route("/agent-tokens/{token_id}", delete(agent_tokens::revoke))
        .merge(web_routes(&state))
        .method_not_allowed_fallback(|| async { ApiError::MethodNotAllowed })
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(CatchPanicLayer::custom(
            |_: Box<dyn std::any::Any + Send>| {
                ApiError::Internal("handler panicked".to_owned()).into_response()
            },
        ))
        .layer(middleware::from_fn_with_state(state.clone(), trace))
        .with_state(state)
}

/// The web app's files at `/` (R-3.8.19), when `[web] dir` is set: any GET or HEAD no API route
/// matched is a file of the build (`/` is its `index.html`). Everything else no route matched is
/// `not_found` as problem+json.
fn web_routes(state: &AppState) -> Router<AppState> {
    let not_found = || async { ApiError::NotFound };
    let Some(dir) = &state.inner.web_dir else {
        return Router::new().fallback(not_found);
    };
    let files = tower_http::services::ServeDir::new(dir)
        .append_index_html_on_directories(true)
        .call_fallback_on_method_not_allowed(true)
        .fallback(axum::handler::HandlerWithoutStateExt::into_service(
            not_found,
        ));
    Router::new()
        .fallback_service(files)
        .layer(middleware::map_response(web_headers))
}

/// The headers of the web app's files a `<meta>` CSP can't give: never framed by another site,
/// no content-type sniffing, no referrer.
async fn web_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [
        ("content-security-policy", "frame-ancestors 'none'"),
        ("x-frame-options", "DENY"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// Runs each request in a `request` span (an OpenTelemetry server span when export is on, a
/// child of the caller's `traceparent`), returns the trace id in `x-trace-id`, and records the
/// request in the request-duration histogram.
async fn trace(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str)
        .to_owned();
    let method = request.method().as_str().to_owned();
    let span = tracing::info_span!(
        "request",
        otel.name = %format!("{method} {route}"),
        otel.kind = "server",
        otel.status_code = tracing::field::Empty,
        http.request.method = %method,
        http.route = %route,
        http.response.status_code = tracing::field::Empty,
        trace_id = tracing::field::Empty,
    );
    // Without an OpenTelemetry layer this is a no-op and the span context stays invalid.
    let _ = span.set_parent(extract_parent(request.headers()));
    let otel_trace = span.context().span().span_context().trace_id();
    let trace_id = if otel_trace == opentelemetry::trace::TraceId::INVALID {
        request
            .headers()
            .get("traceparent")
            .and_then(|h| h.to_str().ok())
            .and_then(TraceId::from_traceparent)
            .unwrap_or_else(TraceId::random)
    } else {
        TraceId::from_otel(otel_trace)
    };
    span.record("trace_id", tracing::field::display(&trace_id));
    let started = Instant::now();
    let mut response = with_trace_id(trace_id.clone(), next.run(request))
        .instrument(span.clone())
        .await;
    let status = response.status().as_u16();
    let elapsed = started.elapsed();
    span.record("http.response.status_code", status);
    if status >= 500 {
        span.record("otel.status_code", "error");
    }
    state
        .inner
        .metrics
        .record(&route, &method, status, elapsed.as_secs_f64());
    span.in_scope(|| {
        tracing::debug!(
            status,
            elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
            "request done"
        );
    });
    if let Ok(value) = HeaderValue::from_str(trace_id.as_str()) {
        response.headers_mut().insert("x-trace-id", value);
    }
    response
}

/// The client's address: the peer, or with `trust_forwarded_for` the last `X-Forwarded-For`
/// entry (the one the trusted proxy added; R-3.8.10).
fn client_ip(state: &AppState, peer: SocketAddr, headers: &axum::http::HeaderMap) -> String {
    let forwarded = state
        .inner
        .trust_forwarded_for
        .then(|| last_forwarded_for(headers))
        .flatten();
    forwarded.unwrap_or_else(|| peer.ip()).to_string()
}

/// The last `X-Forwarded-For` entry, as an address or `address:port`. Only the last one: the
/// entries before it are the client's to write, so one that doesn't parse never lets an earlier
/// entry stand in for it.
fn last_forwarded_for(headers: &axum::http::HeaderMap) -> Option<std::net::IpAddr> {
    let last = headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()?
        .to_str()
        .ok()?
        .rsplit(',')
        .next()?
        .trim();
    last.parse::<std::net::IpAddr>()
        .ok()
        .or_else(|| last.parse::<SocketAddr>().ok().map(|a| a.ip()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod forwarded_tests {
    use super::last_forwarded_for;
    use axum::http::{HeaderMap, HeaderValue};

    fn last(values: &[&str]) -> Option<String> {
        let mut headers = HeaderMap::new();
        for v in values {
            headers.append("x-forwarded-for", HeaderValue::from_str(v).unwrap());
        }
        last_forwarded_for(&headers).map(|ip| ip.to_string())
    }

    // R-3.8.10: the address is the last entry, the one the trusted proxy appended.
    #[test]
    fn only_the_last_forwarded_entry_counts() {
        assert_eq!(
            last(&["198.51.100.7, 203.0.113.5"]).as_deref(),
            Some("203.0.113.5")
        );
        assert_eq!(
            last(&["198.51.100.7", "203.0.113.5"]).as_deref(),
            Some("203.0.113.5")
        );
        assert_eq!(
            last(&["198.51.100.7, 203.0.113.5:51234"]).as_deref(),
            Some("203.0.113.5")
        );
        assert_eq!(
            last(&["198.51.100.7, [2001:db8::1]:443"]).as_deref(),
            Some("2001:db8::1")
        );
        assert_eq!(
            last(&["198.51.100.7,2001:db8::2"]).as_deref(),
            Some("2001:db8::2")
        );
        // A last entry that doesn't parse never falls back to the client's own earlier entry.
        assert_eq!(last(&["198.51.100.7, unknown"]), None);
        assert_eq!(last(&["198.51.100.7, "]), None);
        assert_eq!(last(&["198.51.100.7", "garbage"]), None);
        assert_eq!(last(&[]), None);
    }
}
