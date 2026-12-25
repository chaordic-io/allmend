// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend-server` config file (TOML, docs/spec/05-server.md "Storage").
//!
//! ```toml
//! listen = "0.0.0.0:8080"
//! public_url = "https://vault.example.com"
//! name = "Example sync"  # optional: the name GET /info gives; the public URL's host by default
//!
//! [log]
//! format = "json"        # "json" (default) | "pretty"
//! level = "info"         # a tracing filter, e.g. "info,allmend_server=debug"
//!
//! [signup]
//! mode = "first-user"    # "first-user" (default): only the first account; "open": anyone
//!
//! [storage.vaults]       # the authoritative vault store; must pass the conditional-write probe
//! kind = "s3"
//! bucket = "my-vaults"
//! endpoint = "https://s3.eu-west-1.amazonaws.com"
//! prefix = "vaults/"
//! # region = "eu-west-1"; path_style = true; allow_http = false
//! # credentials = { access_key_id = "…", secret_access_key = "…" }   (else the instance's provider)
//!
//! [storage.accounts]
//! kind = "sqlite"        # "sqlite" | "postgres"
//! path = "/var/lib/allmend-server/accounts.db"
//! # kind = "postgres"
//! # url = "postgres://…"   (or leave it out and set ALLMEND_SERVER_ACCOUNTS_URL)
//!
//! [limits]               # optional; shared by replicas on Postgres (R-3.8.10)
//! login = { burst = 10, per_minute = 5 }
//! signup = { burst = 5, per_minute = 2 }
//! token_create = { burst = 20, per_minute = 10 }
//! oauth_token = { burst = 60, per_minute = 30 }      # /oauth/token, per client address
//! oauth_register = { burst = 20, per_minute = 10 }   # /oauth/register, per client address
//! client_errors = { burst = 20, per_minute = 10 }    # /client-errors, per device
//!
//! [proxy]
//! trust_forwarded_for = false   # true only behind a reverse proxy that sets X-Forwarded-For
//!
//! [sync]
//! snapshot_every = 100          # a snapshot at every 100th revision
//! max_blob_bytes = 33554432     # 32 MiB
//! events_recheck_secs = 60      # an open event stream re-checks the caller's access this often
//! presence_expires_secs = 45    # a live presence not repeated this long is gone (R-3.9.15)
//! max_import_history_bytes = 134217728  # 128 MiB of changes one history import holds (R-3.8.24)
//!
//! [gc]                          # background blob GC under the store's lease, and the purge
//! enabled = true
//! interval_secs = 86400
//! retention_days = 30           # every change of the last 30 days keeps its blobs
//! grace_hours = 24
//! lease_ttl_secs = 3600
//! deleted_vault_days = 30       # a deleted vault is purged after 30 days; restorable until then
//!
//! [web]                  # optional: the web app, served at / (a build of app/)
//! dir = "/usr/share/allmend-server/web"
//!
//! [hosted]               # optional: quotas per account, as a hosted service sets them (R-3.8.21)
//! vaults_per_account = 3        # vaults an account owns (R-3.8.15); no limit when left out
//! members_per_vault = 10        # members and open invites of a vault; no limit when left out
//! storage_per_account = 10737418240  # bytes stored for the vaults an account owns, at most 2^53-1; no limit when left out
//!
//! [telemetry]            # OpenTelemetry export over OTLP/HTTP (protobuf); off without an endpoint
//! otlp_endpoint = "http://otel-collector:4318"   # /v1/traces and /v1/metrics are appended
//! metrics_interval_secs = 60
//! ```
//!
//! Unknown keys are refused, so a typo never silently falls back to a default.

use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::ratelimit::Limit;

/// The environment variable that can carry the Postgres URL instead of the file (it holds a
/// password).
pub const ACCOUNTS_URL_ENV: &str = "ALLMEND_SERVER_ACCOUNTS_URL";

/// The whole config file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The address to listen on.
    pub listen: SocketAddr,
    /// The URL clients reach this server at (links, OAuth issuer).
    pub public_url: String,
    /// The server's name as `GET /info` gives it (R-3.8.20); the public URL's host when absent.
    #[serde(default)]
    pub name: Option<String>,
    /// Logging.
    #[serde(default)]
    pub log: LogConfig,
    /// Who may sign up.
    #[serde(default)]
    pub signup: SignupConfig,
    /// Where data lives.
    pub storage: StorageConfig,
    /// Rate limits.
    #[serde(default)]
    pub limits: LimitsConfig,
    /// Reverse proxy settings.
    #[serde(default)]
    pub proxy: ProxyConfig,
    /// OpenTelemetry export.
    #[serde(default)]
    pub telemetry: TelemetryConfig,
    /// The sync API.
    #[serde(default)]
    pub sync: SyncConfig,
    /// The background blob GC.
    #[serde(default)]
    pub gc: GcConfig,
    /// Remote MCP sessions.
    #[serde(default)]
    pub mcp: McpConfig,
    /// Browser origins allowed to call the OAuth and MCP endpoints.
    #[serde(default)]
    pub cors: CorsConfig,
    /// The web app's files.
    #[serde(default)]
    pub web: WebConfig,
    /// Quotas per account (R-3.8.21).
    #[serde(default)]
    pub hosted: HostedConfig,
}

/// `[hosted]`: the quotas a hosted service sets per account (R-3.8.21; docs/proposals/app-sync.md
/// §3.16). One code path: every server checks them, and a quota left out is no limit, which is
/// what a self-hosted server without the section has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedConfig {
    /// The most vaults an account owns (its account-owner vaults that are not deleted, R-3.8.15).
    #[serde(default)]
    pub vaults_per_account: Option<u32>,
    /// The most members of a vault, its open invites counted as members.
    #[serde(default)]
    pub members_per_vault: Option<u32>,
    /// The most bytes stored for the vaults an account owns: each blob the vault store keeps
    /// for one of them, once per vault, old versions included until GC removes them.
    #[serde(default)]
    pub storage_per_account: Option<u64>,
}

/// The largest `storage_per_account` taken: 2^53 - 1 bytes (about 9 PB), the largest whole number
/// the apps read exactly from `GET /info` (JavaScript's `Number.MAX_SAFE_INTEGER`); above it the
/// app would find the server's answer unreadable.
pub const STORAGE_PER_ACCOUNT_MAX: u64 = (1 << 53) - 1;

impl HostedConfig {
    /// A quota of 0 would refuse everything: leave the key out for no limit. A storage quota above
    /// [`STORAGE_PER_ACCOUNT_MAX`] could not be shown by the apps: leave it out for no limit too.
    fn check(&self) -> Result<(), ConfigError> {
        if self.vaults_per_account == Some(0)
            || self.members_per_vault == Some(0)
            || self.storage_per_account == Some(0)
        {
            return Err(ConfigError::Invalid(
                "hosted quotas must be at least 1; leave a quota out for no limit",
            ));
        }
        if self
            .storage_per_account
            .is_some_and(|bytes| bytes > STORAGE_PER_ACCOUNT_MAX)
        {
            return Err(ConfigError::Invalid(
                "hosted storage_per_account must be at most 9007199254740991 bytes; leave it out for no limit",
            ));
        }
        Ok(())
    }
}

impl Config {
    /// The server's name for `GET /info` (R-3.8.20): `name`, else the public URL's host.
    #[must_use]
    pub fn display_name(&self) -> String {
        self.name.clone().unwrap_or_else(|| {
            let rest = self
                .public_url
                .split_once("://")
                .map_or(self.public_url.as_str(), |(_, rest)| rest);
            let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
            authority.to_owned()
        })
    }
}

/// `[web]`: the web app, served at `/` from this folder (R-3.8.19): a build of `app/`, with its
/// `index.html`. Not served without it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebConfig {
    /// The folder of the web build.
    #[serde(default)]
    pub dir: Option<PathBuf>,
}

/// `[mcp]`: how long server-side MCP sessions are kept (R-3.13.6).
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpConfig {
    /// A session unused this long is closed, in seconds.
    #[serde(default = "default_mcp_idle")]
    pub idle_secs: u64,
    /// At most this many sessions are kept; the least recently used goes first.
    #[serde(default = "default_mcp_max")]
    pub max_sessions: usize,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            idle_secs: default_mcp_idle(),
            max_sessions: default_mcp_max(),
        }
    }
}

const fn default_mcp_idle() -> u64 {
    15 * 60
}
const fn default_mcp_max() -> usize {
    256
}

/// `[cors]`: browser origins allowed to call the OAuth metadata, registration and token
/// endpoints and `/mcp` (R-3.11.8). None by default.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorsConfig {
    /// Exact origins (`https://app.example`, `http://localhost:6274`); never `*`.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
}

/// Whether `origin` is a bare origin: scheme, host and optional port, no path, no wildcard.
#[must_use]
pub fn is_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains(['/', '*', '?', '#', '@'])
        && !rest.contains(char::is_whitespace)
}

/// `[telemetry]`: traces and metrics over OTLP/HTTP.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TelemetryConfig {
    /// The collector's base URL (e.g. `http://otel-collector:4318`); export is off without it.
    #[serde(default)]
    pub otlp_endpoint: Option<String>,
    /// How often metrics are exported, in seconds.
    #[serde(default = "default_metrics_interval")]
    pub metrics_interval_secs: u64,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            otlp_endpoint: None,
            metrics_interval_secs: default_metrics_interval(),
        }
    }
}

const fn default_metrics_interval() -> u64 {
    60
}

/// `[log]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogConfig {
    /// Output format.
    #[serde(default)]
    pub format: LogFormat,
    /// A `tracing` filter directive.
    #[serde(default = "default_level")]
    pub level: String,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            format: LogFormat::default(),
            level: default_level(),
        }
    }
}

fn default_level() -> String {
    "info".to_owned()
}

/// How log lines are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// One JSON object per line (production).
    #[default]
    Json,
    /// Human-readable lines (development).
    Pretty,
}

/// `[signup]`.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignupConfig {
    /// Who may create an account.
    #[serde(default)]
    pub mode: SignupMode,
}

/// Who may create an account (R-3.8.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignupMode {
    /// Only the first account on a fresh server; then sign-up is closed.
    #[default]
    FirstUser,
    /// Anyone who can reach the server.
    Open,
}

/// `[storage]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    /// The vault store (used by the sync API).
    pub vaults: VaultStoreConfig,
    /// The account database.
    pub accounts: AccountsConfig,
}

/// `[storage.vaults]`: the authoritative vault store, S3-compatible only. The keys after `kind`
/// are `vault_store::S3Config`'s: `endpoint`, `bucket`, `region`, `prefix`, `credentials`
/// (`access_key_id`, `secret_access_key`, `session_token`), `path_style`, `allow_http`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum VaultStoreConfig {
    /// An S3-compatible bucket.
    S3(vault_store::S3Config),
}

impl VaultStoreConfig {
    /// The S3 settings.
    #[must_use]
    pub fn s3(&self) -> &vault_store::S3Config {
        let Self::S3(s3) = self;
        s3
    }
}

/// `[sync]`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncConfig {
    /// A snapshot is written at every revision divisible by this (R-3.9.6).
    #[serde(default = "default_snapshot_every")]
    pub snapshot_every: u64,
    /// The largest blob accepted, in bytes.
    #[serde(default = "default_max_blob_bytes")]
    pub max_blob_bytes: usize,
    /// How often an open event stream re-checks its caller's access, in seconds; it ends once
    /// the access is gone (R-3.9.7).
    #[serde(default = "default_events_recheck_secs")]
    pub events_recheck_secs: u64,
    /// How long a live co-editing presence lasts without its heartbeat, in seconds (R-3.9.15:
    /// 45, three of the apps' 15 s heartbeats); swept every few seconds, at most every half of it.
    #[serde(default = "default_presence_expires_secs")]
    pub presence_expires_secs: u64,
    /// The most bytes of change lines one history-archive import holds while it reads the
    /// archive (R-3.8.24); a larger history is refused with 413.
    #[serde(default = "default_max_import_history_bytes")]
    pub max_import_history_bytes: usize,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            snapshot_every: default_snapshot_every(),
            max_blob_bytes: default_max_blob_bytes(),
            events_recheck_secs: default_events_recheck_secs(),
            presence_expires_secs: default_presence_expires_secs(),
            max_import_history_bytes: default_max_import_history_bytes(),
        }
    }
}

const fn default_events_recheck_secs() -> u64 {
    60
}

const fn default_presence_expires_secs() -> u64 {
    crate::live::EXPIRES.as_secs()
}

const fn default_snapshot_every() -> u64 {
    100
}
const fn default_max_blob_bytes() -> usize {
    32 * 1024 * 1024
}
const fn default_max_import_history_bytes() -> usize {
    128 * 1024 * 1024
}

/// `[gc]`: the background blob GC (R-3.5.9, R-3.9.9) and the purge of deleted vaults (R-3.8.12).
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GcConfig {
    /// Whether this process runs GC.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Seconds between runs.
    #[serde(default = "default_gc_interval")]
    pub interval_secs: u64,
    /// Every change of the last this many days keeps its blobs (history retention).
    #[serde(default = "default_retention_days")]
    pub retention_days: u32,
    /// Blobs younger than this are never trashed, and trashed blobs are deleted after this long.
    #[serde(default = "default_grace_hours")]
    pub grace_hours: u32,
    /// How long one run holds a vault's GC lease.
    #[serde(default = "default_lease_ttl")]
    pub lease_ttl_secs: u64,
    /// A deleted vault's data is purged this many days after its deletion; until then its
    /// account owner can restore it (R-3.8.12).
    #[serde(default = "default_deleted_vault_days")]
    pub deleted_vault_days: u32,
}

impl Default for GcConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: default_gc_interval(),
            retention_days: default_retention_days(),
            grace_hours: default_grace_hours(),
            lease_ttl_secs: default_lease_ttl(),
            deleted_vault_days: default_deleted_vault_days(),
        }
    }
}

const fn default_true() -> bool {
    true
}
const fn default_gc_interval() -> u64 {
    24 * 60 * 60
}
const fn default_retention_days() -> u32 {
    30
}
const fn default_grace_hours() -> u32 {
    24
}
const fn default_lease_ttl() -> u64 {
    60 * 60
}
const fn default_deleted_vault_days() -> u32 {
    30
}

impl GcConfig {
    /// How long a deleted vault is kept before its purge, in seconds (R-3.8.12).
    #[must_use]
    pub fn deleted_vault_keep_secs(&self) -> i64 {
        i64::from(self.deleted_vault_days) * 24 * 60 * 60
    }

    /// The store's GC policy.
    #[must_use]
    pub fn policy(&self) -> vault_store::GcPolicy {
        vault_store::GcPolicy {
            retention: jiff::SignedDuration::from_hours(i64::from(self.retention_days) * 24),
            grace: jiff::SignedDuration::from_hours(i64::from(self.grace_hours)),
            lease_ttl: jiff::SignedDuration::from_secs(
                i64::try_from(self.lease_ttl_secs).unwrap_or(i64::MAX),
            ),
        }
    }
}

/// `[storage.accounts]`.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
pub enum AccountsConfig {
    /// A SQLite file (created if missing).
    Sqlite {
        /// The database file.
        path: PathBuf,
    },
    /// A Postgres database.
    Postgres {
        /// The connection URL; when absent, [`ACCOUNTS_URL_ENV`] is read.
        #[serde(default)]
        url: Option<String>,
    },
}

impl fmt::Debug for AccountsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite { path } => f.debug_struct("Sqlite").field("path", path).finish(),
            // The URL can hold a password.
            Self::Postgres { .. } => f.write_str("Postgres { url: <redacted> }"),
        }
    }
}

/// `[limits]`.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitsConfig {
    /// Login attempts, per client address and per email.
    #[serde(default = "default_login")]
    pub login: Limit,
    /// Sign-ups, per client address.
    #[serde(default = "default_signup")]
    pub signup: Limit,
    /// Token creation (agent tokens, invites), per user.
    #[serde(default = "default_token_create")]
    pub token_create: Limit,
    /// OAuth token requests (code exchanges and refreshes), per client address. Apart from
    /// `login`, so refreshes are tuned without loosening the password-guessing limit (R-3.8.10).
    #[serde(default = "default_oauth_token")]
    pub oauth_token: Limit,
    /// OAuth client registrations, per client address (R-3.8.10).
    #[serde(default = "default_oauth_register")]
    pub oauth_register: Limit,
    /// Client error reports (`POST /client-errors`), per device (R-3.8.18).
    #[serde(default = "default_client_errors")]
    pub client_errors: Limit,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            login: default_login(),
            signup: default_signup(),
            token_create: default_token_create(),
            oauth_token: default_oauth_token(),
            oauth_register: default_oauth_register(),
            client_errors: default_client_errors(),
        }
    }
}

const fn default_client_errors() -> Limit {
    Limit {
        burst: 20,
        per_minute: 10,
    }
}

const fn default_login() -> Limit {
    Limit {
        burst: 10,
        per_minute: 5,
    }
}
const fn default_signup() -> Limit {
    Limit {
        burst: 5,
        per_minute: 2,
    }
}
const fn default_token_create() -> Limit {
    Limit {
        burst: 20,
        per_minute: 10,
    }
}
const fn default_oauth_token() -> Limit {
    Limit {
        burst: 60,
        per_minute: 30,
    }
}
const fn default_oauth_register() -> Limit {
    Limit {
        burst: 20,
        per_minute: 10,
    }
}

/// `[proxy]`.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProxyConfig {
    /// Take the client address from the last `X-Forwarded-For` entry.
    #[serde(default)]
    pub trust_forwarded_for: bool,
}

/// A config file that cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// The file is not valid TOML for this config.
    #[error("invalid config: {0}")]
    Parse(String),
    /// A value is out of range.
    #[error("invalid config: {0}")]
    Invalid(&'static str),
}

impl Config {
    /// Reads and checks a config file.
    ///
    /// # Errors
    /// When the file cannot be read, parsed or checked.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Parses and checks config text.
    ///
    /// # Errors
    /// When the text is not a valid config.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self =
            toml::from_str(text).map_err(|e| ConfigError::Parse(e.message().to_owned()))?;
        config.check()?;
        Ok(config)
    }

    fn check(&self) -> Result<(), ConfigError> {
        // A web folder without the app in it would answer every page with "not found".
        if let Some(dir) = &self.web.dir
            && !dir.join("index.html").is_file()
        {
            return Err(ConfigError::Invalid(
                "web.dir must be a folder with the web app's index.html",
            ));
        }
        if !is_http_url(&self.public_url) {
            return Err(ConfigError::Invalid("public_url must be an http(s) URL"));
        }
        if self.name.as_deref().is_some_and(|n| {
            n.trim().is_empty() || n.chars().count() > 64 || n.chars().any(char::is_control)
        }) {
            return Err(ConfigError::Invalid(
                "name must be 1 to 64 characters without control characters",
            ));
        }
        self.hosted.check()?;
        if self
            .telemetry
            .otlp_endpoint
            .as_deref()
            .is_some_and(|u| !is_http_url(u))
        {
            return Err(ConfigError::Invalid(
                "telemetry.otlp_endpoint must be an http(s) URL",
            ));
        }
        if self.telemetry.metrics_interval_secs == 0 {
            return Err(ConfigError::Invalid(
                "telemetry.metrics_interval_secs must be at least 1",
            ));
        }
        self.storage.vaults.s3().validate().map_err(|_| {
            ConfigError::Invalid("storage.vaults: invalid S3 settings (see vault_store::S3Config)")
        })?;
        if self.sync.snapshot_every == 0 || self.sync.max_blob_bytes == 0 {
            return Err(ConfigError::Invalid(
                "sync.snapshot_every and sync.max_blob_bytes must be at least 1",
            ));
        }
        if self.mcp.idle_secs == 0 || self.mcp.max_sessions == 0 {
            return Err(ConfigError::Invalid(
                "mcp.idle_secs and mcp.max_sessions must be at least 1",
            ));
        }
        if !self.cors.allowed_origins.iter().all(|o| is_origin(o)) {
            return Err(ConfigError::Invalid(
                "cors.allowed_origins: exact origins like https://app.example, never *",
            ));
        }
        if self.sync.events_recheck_secs == 0 {
            return Err(ConfigError::Invalid(
                "sync.events_recheck_secs must be at least 1",
            ));
        }
        if self.sync.presence_expires_secs == 0 {
            return Err(ConfigError::Invalid(
                "sync.presence_expires_secs must be at least 1",
            ));
        }
        if self.gc.interval_secs == 0 || self.gc.lease_ttl_secs == 0 {
            return Err(ConfigError::Invalid(
                "gc.interval_secs and gc.lease_ttl_secs must be at least 1",
            ));
        }
        // A deleted vault can always be restored for a while (R-3.8.12).
        if self.gc.deleted_vault_days == 0 {
            return Err(ConfigError::Invalid(
                "gc.deleted_vault_days must be at least 1",
            ));
        }
        let LimitsConfig {
            login,
            signup,
            token_create,
            oauth_token,
            oauth_register,
            client_errors,
        } = self.limits;
        for limit in [
            login,
            signup,
            token_create,
            oauth_token,
            oauth_register,
            client_errors,
        ] {
            if limit.burst == 0 || limit.per_minute == 0 {
                return Err(ConfigError::Invalid(
                    "limits must allow at least one request",
                ));
            }
        }
        Ok(())
    }
}

fn is_http_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.contains(char::is_whitespace))
}

impl AccountsConfig {
    /// The Postgres URL, from the file or [`ACCOUNTS_URL_ENV`].
    ///
    /// # Errors
    /// When neither gives one.
    pub fn postgres_url(file_url: Option<&str>) -> Result<String, ConfigError> {
        file_url
            .map(str::to_owned)
            .or_else(|| std::env::var(ACCOUNTS_URL_ENV).ok())
            .filter(|u| !u.is_empty())
            .ok_or(ConfigError::Invalid(
                "storage.accounts: postgres needs url or ALLMEND_SERVER_ACCOUNTS_URL",
            ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    // R-3.8.19: a web folder must hold the app's index.html, else the server doesn't start.
    #[test]
    fn a_web_folder_needs_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().display().to_string().replace('\\', "\\\\");
        let with_web = |extra: &str| format!("{MINIMAL}\n{extra}");
        let empty = Config::parse(&with_web(&format!("[web]\ndir = \"{path}\"")));
        assert!(
            matches!(empty, Err(ConfigError::Invalid(m)) if m.contains("web.dir")),
            "{empty:?}"
        );
        std::fs::write(dir.path().join("index.html"), "<!doctype html>").unwrap();
        let config = Config::parse(&with_web(&format!("[web]\ndir = \"{path}\""))).unwrap();
        assert_eq!(config.web.dir.as_deref(), Some(dir.path()));
        assert!(Config::parse(MINIMAL).unwrap().web.dir.is_none());
        assert!(Config::parse(&with_web("[web]\nfolder = \"x\"")).is_err());
    }

    // R-3.8.20, R-3.8.21: the name and the quotas; without [hosted], no quota at all.
    #[test]
    fn the_name_and_hosted_quotas() {
        let plain = Config::parse(MINIMAL).unwrap();
        assert_eq!(plain.hosted, HostedConfig::default());
        assert_eq!(plain.hosted.vaults_per_account, None);
        assert_eq!(plain.display_name(), "vault.example.com");
        let hosted = Config::parse(&format!(
            "name = \"Example Cloud\"\n{MINIMAL}\n[hosted]\nvaults_per_account = 3\nmembers_per_vault = 10\n\
             storage_per_account = 10737418240"
        ))
        .unwrap();
        assert_eq!(hosted.display_name(), "Example Cloud");
        assert_eq!(
            hosted.hosted,
            HostedConfig {
                vaults_per_account: Some(3),
                members_per_vault: Some(10),
                storage_per_account: Some(10 * 1024 * 1024 * 1024)
            }
        );
        let port = MINIMAL.replace("https://vault.example.com", "http://localhost:8080/sync/");
        assert_eq!(
            Config::parse(&port).unwrap().display_name(),
            "localhost:8080"
        );
        for bad in [
            format!("{MINIMAL}\n[hosted]\nvaults_per_account = 0"),
            format!("{MINIMAL}\n[hosted]\nmembers_per_vault = 0"),
            format!("{MINIMAL}\n[hosted]\nstorage_per_account = 0"),
            format!("{MINIMAL}\n[hosted]\nstorage_per_account = -1"),
            format!("{MINIMAL}\n[hosted]\nstorage = 1"),
            format!("{MINIMAL}\n[hosted]\nvaults_per_account = -1"),
            format!("name = \"  \"\n{MINIMAL}"),
            format!("name = \"a\\u0007b\"\n{MINIMAL}"),
            format!("name = \"{}\"\n{MINIMAL}", "x".repeat(65)),
        ] {
            assert!(Config::parse(&bad).is_err(), "{bad}");
        }
    }

    // R-3.8.21: a storage quota the apps could not read from `GET /info` is refused at start, so a
    // server never answers with a limit that makes the app take the whole answer as unreadable.
    #[test]
    fn a_storage_quota_above_what_the_apps_read_is_refused() {
        let with = |bytes: u64| format!("{MINIMAL}\n[hosted]\nstorage_per_account = {bytes}");
        assert_eq!(
            Config::parse(&with(STORAGE_PER_ACCOUNT_MAX))
                .unwrap()
                .hosted
                .storage_per_account,
            Some(STORAGE_PER_ACCOUNT_MAX)
        );
        for bytes in [STORAGE_PER_ACCOUNT_MAX + 1, 10_000_000_000_000_000, 1 << 60] {
            assert!(Config::parse(&with(bytes)).is_err(), "{bytes}");
        }
    }

    const MINIMAL: &str = r#"
        listen = "127.0.0.1:8080"
        public_url = "https://vault.example.com"
        [storage.vaults]
        kind = "s3"
        bucket = "b"
        endpoint = "https://s3.example"
        [storage.accounts]
        kind = "sqlite"
        path = "/tmp/a.db"
    "#;

    #[test]
    fn parses_a_minimal_file_with_conservative_defaults() {
        let c = Config::parse(MINIMAL).unwrap();
        assert_eq!(c.log.format, LogFormat::Json);
        assert_eq!(c.log.level, "info");
        // R-3.8.2: sign-up is closed after the first user unless opened.
        assert_eq!(c.signup.mode, SignupMode::FirstUser);
        assert!(!c.proxy.trust_forwarded_for);
        // Telemetry export is off by default.
        assert_eq!(c.telemetry.otlp_endpoint, None);
        assert_eq!(c.telemetry.metrics_interval_secs, 60);
        assert_eq!(c.limits.login, default_login());
        // R-3.8.10: OAuth has its own limits, apart from login and token creation.
        assert_eq!(c.limits.oauth_token, default_oauth_token());
        assert_eq!(
            c.limits.oauth_token,
            Limit {
                burst: 60,
                per_minute: 30
            }
        );
        assert_eq!(c.limits.oauth_register, default_oauth_register());
        let s3 = c.storage.vaults.s3();
        assert_eq!(s3.prefix, "");
        assert_eq!(s3.region, "us-east-1");
        assert_eq!(c.sync.snapshot_every, 100);
        assert_eq!(c.sync.events_recheck_secs, 60);
        assert_eq!(c.sync.presence_expires_secs, 45);
        assert_eq!(c.sync.max_import_history_bytes, 128 * 1024 * 1024);
        assert_eq!(c.gc.retention_days, 30);
        assert!(c.gc.enabled);
        // R-3.8.12: deleted vaults are purged 30 days after the deletion.
        assert_eq!(c.gc.deleted_vault_days, 30);
        assert_eq!(c.gc.deleted_vault_keep_secs(), 30 * 24 * 60 * 60);
        // No browser origin is allowed unless configured (R-3.11.8).
        assert_eq!(c.cors.allowed_origins, Vec::<String>::new());
        assert_eq!(c.mcp.idle_secs, 900);
        assert!(is_origin("http://localhost:6274") && is_origin("https://app.example"));
        assert_eq!(
            c.gc.policy().retention,
            jiff::SignedDuration::from_hours(30 * 24)
        );
        assert!(format!("{:?}", c.storage.accounts).contains("a.db"));
    }

    #[test]
    fn parses_everything() {
        let text = r#"
            listen = "0.0.0.0:9000"
            public_url = "http://localhost:9000"
            [log]
            format = "pretty"
            level = "debug"
            [signup]
            mode = "open"
            [storage.vaults]
            kind = "s3"
            bucket = "b"
            endpoint = "http://s3"
            allow_http = true
            prefix = "vaults/"
            region = "eu-west-1"
            [storage.accounts]
            kind = "postgres"
            url = "postgres://u:secret@db/x"
            [limits]
            login = { burst = 1, per_minute = 1 }
            oauth_token = { burst = 3, per_minute = 2 }
            oauth_register = { burst = 4, per_minute = 1 }
            [proxy]
            trust_forwarded_for = true
            [telemetry]
            otlp_endpoint = "http://collector:4318"
            metrics_interval_secs = 5
        "#;
        let c = Config::parse(text).unwrap();
        assert_eq!(c.signup.mode, SignupMode::Open);
        assert_eq!(c.log.format, LogFormat::Pretty);
        assert_eq!(
            c.limits.login,
            Limit {
                burst: 1,
                per_minute: 1
            }
        );
        assert_eq!(c.limits.signup, default_signup());
        assert_eq!(
            (c.limits.oauth_token, c.limits.oauth_register),
            (
                Limit {
                    burst: 3,
                    per_minute: 2
                },
                Limit {
                    burst: 4,
                    per_minute: 1
                }
            )
        );
        assert_eq!(
            c.telemetry.otlp_endpoint.as_deref(),
            Some("http://collector:4318")
        );
        assert_eq!(c.telemetry.metrics_interval_secs, 5);
        // The URL's password never reaches Debug output (logs).
        assert!(!format!("{c:?}").contains("secret"));
        let AccountsConfig::Postgres { url } = &c.storage.accounts else {
            panic!("postgres")
        };
        assert_eq!(
            AccountsConfig::postgres_url(url.as_deref()).unwrap(),
            "postgres://u:secret@db/x"
        );
    }

    #[test]
    fn refuses_bad_files() {
        let cases = [
            MINIMAL.replace(
                "public_url = \"https://vault.example.com\"",
                "public_url = \"vault.example.com\"",
            ),
            MINIMAL.replace(
                "public_url = \"https://vault.example.com\"",
                "public_url = \"https://\"",
            ),
            MINIMAL.replace("bucket = \"b\"", "bucket = \"\""),
            MINIMAL.replace("kind = \"sqlite\"", "kind = \"mysql\""),
            MINIMAL.replace("kind = \"s3\"", "kind = \"fs\""),
            MINIMAL.replace("https://s3.example", "http://s3.example"),
            MINIMAL.replace("bucket = \"b\"", "bucket = \"b\"\ntypo = 1"),
            format!("{MINIMAL}\n[sync]\nsnapshot_every = 0"),
            format!("{MINIMAL}\n[gc]\ninterval_secs = 0"),
            format!("{MINIMAL}\n[gc]\ndeleted_vault_days = 0"),
            format!("{MINIMAL}\n[mcp]\nmax_sessions = 0"),
            format!("{MINIMAL}\n[cors]\nallowed_origins = [\"*\"]"),
            format!("{MINIMAL}\n[cors]\nallowed_origins = [\"https://a.example/path\"]"),
            format!("{MINIMAL}\n[cors]\nallowed_origins = [\"app.example\"]"),
            format!("{MINIMAL}\nunknown = 1"),
            format!("{MINIMAL}\n[telemetry]\notlp_endpoint = \"collector:4318\""),
            format!("{MINIMAL}\n[telemetry]\nmetrics_interval_secs = 0"),
            format!("{MINIMAL}\n[limits]\nlogin = {{ burst = 0, per_minute = 1 }}"),
            format!("{MINIMAL}\n[sync]\nevents_recheck_secs = 0"),
            format!("{MINIMAL}\n[sync]\npresence_expires_secs = 0"),
            format!("{MINIMAL}\n[limits]\noauth_token = {{ burst = 1, per_minute = 0 }}"),
            format!("{MINIMAL}\n[limits]\noauth_register = {{ burst = 0, per_minute = 1 }}"),
            "not toml".to_owned(),
        ];
        for text in &cases {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn reads_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("allmend-server.toml");
        std::fs::write(&path, MINIMAL).unwrap();
        assert!(Config::load(&path).is_ok());
        let err = Config::load(&dir.path().join("missing.toml")).unwrap_err();
        assert!(err.to_string().contains("missing.toml"));
    }

    #[test]
    fn postgres_needs_a_url() {
        // The variable is not set in the test environment.
        if std::env::var(ACCOUNTS_URL_ENV).is_err() {
            assert!(AccountsConfig::postgres_url(None).is_err());
        }
        assert!(AccountsConfig::postgres_url(Some("")).is_err());
    }
}
