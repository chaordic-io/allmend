// SPDX-License-Identifier: AGPL-3.0-or-later
//! What every case uses: a backend (SQLite file or the shared Postgres), a running server on a
//! fresh database, an HTTP client, and fixtures.

pub mod logs;

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;

use allmend_server::clock::Clock;
use allmend_server::config::Config;
use allmend_server::db::{Backend, Db, SignupPolicy};
use allmend_server::email::Email;
use allmend_server::http::AppState;
use allmend_server::ids::{UserId, VaultId};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OnceCell, oneshot};

/// The password every fixture user has.
pub const PASSWORD: &str = "correct horse battery staple";

/// Which database a case runs against, and the trace-id prefix the case owns.
#[derive(Clone)]
pub struct Ctx {
    /// The engine.
    pub backend: Backend,
    /// The shared Postgres (always started, so a run without Docker fails).
    pub postgres: Arc<test_support::Postgres>,
    /// 8 hex characters; every trace id this case produces starts with it.
    pub prefix: String,
    /// The shared `SeaweedFS`; every app of this case uses its own key prefix.
    pub seaweed: Arc<test_support::Seaweed>,
    /// Counter for database names and store prefixes.
    pub seq: Arc<std::sync::atomic::AtomicU32>,
}

impl Ctx {
    /// A fresh, migrated database, and the `[storage.accounts]` TOML for it.
    pub async fn fresh_db(&self) -> (Db, String, Option<tempfile::TempDir>) {
        let (db, toml, dir) = self.empty_db().await;
        db.migrate().await.expect("migrate");
        (db, toml, dir)
    }

    /// A fresh database no migration has run on yet (a case that runs them itself, as an
    /// upgraded server would), and the `[storage.accounts]` TOML for it.
    pub async fn empty_db(&self) -> (Db, String, Option<tempfile::TempDir>) {
        let n = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match self.backend {
            Backend::Sqlite => {
                let dir = tempfile::tempdir().expect("temp dir");
                let path = dir.path().join("accounts.db");
                let toml = format!(
                    "kind = \"sqlite\"\npath = {:?}",
                    path.to_str().expect("utf-8 path")
                );
                let config: allmend_server::config::AccountsConfig =
                    toml::from_str(&toml).expect("accounts config");
                let db = Db::connect(&config).await.expect("connect sqlite");
                (db, toml, Some(dir))
            }
            Backend::Postgres => {
                let postgres = Arc::clone(&self.postgres);
                let name = format!("c_{}_{n}", self.prefix);
                let url = tokio::task::spawn_blocking(move || postgres.create_database(&name))
                    .await
                    .expect("create db");
                let db = Db::connect_url(&url, Backend::Postgres)
                    .await
                    .expect("connect postgres");
                (db, format!("kind = \"postgres\"\nurl = {url:?}"), None)
            }
        }
    }

    /// Starts a server on a fresh database and a fresh store prefix with the default config
    /// plus `extra` TOML.
    pub async fn app(&self, extra: &str) -> App {
        self.start(extra, None, None).await
    }

    /// The same, recording request metrics through `meter`.
    pub async fn app_with_meter(&self, extra: &str, meter: &opentelemetry::metrics::Meter) -> App {
        self.start(extra, Some(meter), None).await
    }

    /// The same, reaching the store through `endpoint` (a `test_support::Proxy`).
    pub async fn app_via(&self, extra: &str, endpoint: &str) -> App {
        self.start(extra, None, Some(endpoint)).await
    }

    /// The same, recording metrics through `meter` and reaching the store through `endpoint`.
    pub async fn app_with_meter_via(
        &self,
        meter: &opentelemetry::metrics::Meter,
        endpoint: &str,
    ) -> App {
        self.start("", Some(meter), Some(endpoint)).await
    }

    /// The `[storage.vaults]` TOML for a fresh prefix of this case.
    pub fn vaults_toml(&self, endpoint: Option<&str>) -> String {
        let n = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        test_support::Seaweed::server_storage_at(
            endpoint.unwrap_or(&self.seaweed.endpoint),
            &format!("t{}x{n}", self.prefix),
        )
    }

    async fn start(
        &self,
        extra: &str,
        meter: Option<&opentelemetry::metrics::Meter>,
        endpoint: Option<&str>,
    ) -> App {
        let (db, accounts, dir) = self.fresh_db().await;
        let config = Config::parse(&config_text(&accounts, &self.vaults_toml(endpoint), extra))
            .expect("test config");
        let global = opentelemetry::global::meter("allmend-server");
        launch(&config, db, meter.unwrap_or(&global), &self.prefix, dir).await
    }
}

/// Connects the store and serves an app state for `config` on a free port.
pub async fn launch(
    config: &Config,
    db: Db,
    meter: &opentelemetry::metrics::Meter,
    prefix: &str,
    dir: Option<tempfile::TempDir>,
) -> App {
    let store = vault_store::Store::connect(config.storage.vaults.s3())
        .await
        .expect("connect the store");
    // Frozen: time moves only when a case advances it, so boundary checks are exact.
    let clock = Clock::frozen();
    let state = AppState::with_meter(config, db.clone(), store, clock.clone(), meter);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(allmend_server::server::serve(
        listener,
        state.clone(),
        async {
            let _ = stopped.await;
        },
    ));
    let relay = state.start_relay();
    App {
        addr,
        db,
        clock,
        state,
        config: config.clone(),
        prefix: prefix.to_owned(),
        _dir: dir,
        stop: Some(stop),
        server: Some(server),
        relay: Some(relay),
    }
}

/// A whole config file around `[storage.accounts]` and `[storage.vaults]` bodies.
pub fn config_text(accounts: &str, vaults: &str, extra: &str) -> String {
    format!(
        "listen = \"127.0.0.1:0\"\npublic_url = \"http://localhost\"\n{extra}\n\
         [storage.vaults]\n{vaults}\n[storage.accounts]\n{accounts}\n"
    )
}

/// A running server for one case.
pub struct App {
    /// Where it listens.
    pub addr: SocketAddr,
    /// Its database, for checks on stored rows and repository-level calls.
    pub db: Db,
    /// Its clock.
    pub clock: Clock,
    /// Its state (the sync engine's cache, GC).
    pub state: AppState,
    config: Config,
    /// The trace-id prefix of the case that owns it: every request it sends carries it.
    pub prefix: String,
    _dir: Option<tempfile::TempDir>,
    stop: Option<oneshot::Sender<()>>,
    server: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    relay: Option<tokio::task::JoinHandle<()>>,
}

impl App {
    /// A client on this app's raw bucket and the key of `rest` (such as
    /// `snapshots/000000000010.json`) in `vault`, to change the store behind allmend-server's back.
    pub fn raw_object(
        &self,
        vault: &VaultId,
        rest: &str,
    ) -> (object_store::aws::AmazonS3, object_store::path::Path) {
        let s3config = self.config.storage.vaults.s3();
        let prefix = s3config.prefix.trim_matches('/');
        let root = if prefix.is_empty() {
            vault.to_string()
        } else {
            format!("{prefix}/{vault}")
        };
        (
            raw_s3(s3config),
            object_store::path::Path::from(format!("{root}/{rest}")),
        )
    }

    /// Stops the server as a SIGTERM does (its shutdown future completes) and waits, with a
    /// deadline, for it to drain and finish.
    pub async fn shut_down(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let server = self.server.take().expect("the server is running");
        tokio::time::timeout(std::time::Duration::from_secs(10), server)
            .await
            .expect("the server drained in time")
            .expect("the server task ended")
            .expect("the server ended cleanly");
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(server) = self.server.take() {
            server.abort();
        }
        if let Some(relay) = self.relay.take() {
            relay.abort();
        }
    }
}

/// A response.
#[derive(Debug)]
pub struct Resp {
    /// The status code.
    pub status: u16,
    /// Headers, names lowercased.
    pub headers: Vec<(String, String)>,
    /// The body as JSON (`Null` when empty or not JSON).
    pub body: Value,
    /// The body as text.
    pub text: String,
}

impl Resp {
    /// A header's value.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The problem `code`.
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or("")
    }

    /// Asserts the status (and for errors the problem shape) and returns self.
    #[track_caller]
    pub fn expect(self, status: u16) -> Self {
        assert_eq!(
            self.status, status,
            "unexpected status; body: {}",
            self.body
        );
        if status >= 400 {
            assert_eq!(
                self.header("content-type"),
                Some("application/problem+json"),
                "{}",
                self.body
            );
            assert_eq!(self.body["status"], json!(status));
            // R-3.8.11: the error carries the request's trace id.
            assert_eq!(self.body["trace_id"].as_str(), self.header("x-trace-id"));
        }
        self
    }

    /// Asserts an error status and code.
    #[track_caller]
    pub fn expect_err(self, status: u16, code: &str) -> Self {
        let r = self.expect(status);
        assert_eq!(r.code(), code, "body: {}", r.body);
        r
    }
}

impl App {
    /// A second server on the same account database and store prefix, with its own state
    /// (another replica: its own locks and head cache).
    pub async fn replica(&self) -> App {
        launch(
            &self.config,
            self.db.clone(),
            &opentelemetry::global::meter("allmend-server"),
            &self.prefix,
            None,
        )
        .await
    }

    /// A replica whose config `change` alters (an operator who changed `[hosted]`, say).
    pub async fn replica_with(&self, change: impl FnOnce(&mut Config)) -> App {
        let mut config = self.config.clone();
        change(&mut config);
        launch(
            &config,
            self.db.clone(),
            &opentelemetry::global::meter("allmend-server"),
            &self.prefix,
            None,
        )
        .await
    }

    /// This app's own key prefix in the shared store: every store request it makes, and so every
    /// error about one, names it. GC logs under its own trace id, so this is how a case picks
    /// out its own GC errors from those of the cases running beside it.
    pub fn store_prefix(&self) -> String {
        self.config
            .storage
            .vaults
            .s3()
            .prefix
            .trim_matches('/')
            .to_owned()
    }

    /// The ids of every vault in this app's store (each one's `vault.json`), read behind
    /// allmend-server's back, sorted.
    pub async fn store_vault_ids(&self) -> Vec<String> {
        use futures_util::TryStreamExt as _;
        use object_store::ObjectStore as _;
        let s3config = self.config.storage.vaults.s3();
        let prefix = s3config.prefix.trim_matches('/');
        let root = (!prefix.is_empty()).then(|| object_store::path::Path::from(prefix));
        let keys: Vec<String> = raw_s3(s3config)
            .list(root.as_ref())
            .map_ok(|m| m.location.to_string())
            .try_collect()
            .await
            .unwrap();
        let mut ids: Vec<String> = keys
            .iter()
            .filter_map(|key| {
                let rest = key
                    .strip_prefix(prefix)
                    .unwrap_or(key)
                    .trim_start_matches('/');
                rest.strip_suffix("/vault.json").map(str::to_owned)
            })
            .collect();
        ids.sort();
        ids
    }

    /// Sends a request with a trace id this case owns.
    pub async fn send(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Resp {
        self.send_with(
            method,
            path,
            token,
            body.map(ToString::to_string).as_deref(),
            &[],
        )
        .await
    }

    /// Sends a raw request.
    pub async fn send_with(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Resp {
        self.send_at(self.addr, method, path, token, body, headers)
            .await
    }

    /// Sends a raw request to `addr` (another replica, or a proxy in front of them), with a
    /// trace id this case owns.
    pub async fn send_at(
        &self,
        addr: SocketAddr,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<&str>,
        headers: &[(&str, &str)],
    ) -> Resp {
        let trace = format!(
            "{}{}",
            self.prefix,
            &allmend_server::telemetry::TraceId::random().as_str()[8..]
        );
        // `Host: test` unless the caller sends its own.
        let host = if headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("host")) {
            ""
        } else {
            "Host: test\r\n"
        };
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\n{host}Connection: close\r\ntraceparent: 00-{trace}-00f067aa0ba902b7-01\r\n"
        );
        if let Some(t) = token {
            let _ = write!(req, "Authorization: Bearer {t}\r\n");
        }
        for (n, v) in headers {
            let _ = write!(req, "{n}: {v}\r\n");
        }
        if let Some(b) = body {
            if !headers
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case("content-type"))
            {
                req.push_str("Content-Type: application/json\r\n");
            }
            let _ = write!(req, "Content-Length: {}\r\n\r\n{b}", b.len());
        } else {
            req.push_str("\r\n");
        }
        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream.write_all(req.as_bytes()).await.expect("write");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read");
        let resp = parse_response(&raw);
        assert_eq!(
            resp.header("x-trace-id"),
            Some(trace.as_str()),
            "trace id adopted from traceparent"
        );
        resp
    }

    pub async fn get(&self, path: &str, token: &str) -> Resp {
        self.send("GET", path, Some(token), None).await
    }
    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> Resp {
        self.send("POST", path, token, Some(&body)).await
    }
    pub async fn patch(&self, path: &str, token: &str, body: Value) -> Resp {
        self.send("PATCH", path, Some(token), Some(&body)).await
    }
    pub async fn delete(&self, path: &str, token: &str) -> Resp {
        self.send("DELETE", path, Some(token), None).await
    }

    /// A user created directly in the database (fast: the password hash is computed once per
    /// run), with a device token.
    pub async fn user(&self, email: &str) -> (UserId, String) {
        let hash = fixture_hash().await;
        let email = Email::parse(email).expect("fixture email");
        let user = self
            .db
            .sign_up(&email, hash, SignupPolicy::Open, self.clock.now())
            .await
            .expect("fixture user");
        let (secret, _) = self
            .db
            .issue_device_token(&user.id, "fixture", self.clock.now())
            .await
            .expect("token");
        (user.id, secret.expose().to_owned())
    }

    /// Another device token for an existing user.
    pub async fn user_token_for(&self, email: &str) -> (UserId, String) {
        let email = Email::parse(email).expect("fixture email");
        let (user, _) = self
            .db
            .user_by_email(&email)
            .await
            .expect("lookup")
            .expect("user exists");
        let (secret, _) = self
            .db
            .issue_device_token(&user.id, "second", self.clock.now())
            .await
            .expect("token");
        (user.id, secret.expose().to_owned())
    }

    /// A vault created over HTTP by the token's user.
    pub async fn vault(&self, token: &str, name: &str) -> VaultId {
        let r = self
            .post("/vaults", Some(token), json!({ "name": name }))
            .await
            .expect(201);
        VaultId::parse(r.body["vault"]["id"].as_str().expect("vault id")).expect("vault id format")
    }

    /// A new user who joins the vault with `role` through an invite; returns their id and token.
    pub async fn member(
        &self,
        owner_token: &str,
        vault: &VaultId,
        email: &str,
        role: &str,
    ) -> (UserId, String) {
        let invite = self
            .post(
                &format!("/vaults/{vault}/invites"),
                Some(owner_token),
                json!({ "email": email, "role": role }),
            )
            .await
            .expect(201);
        let (id, token) = self.user(email).await;
        self.post(
            "/invites/accept",
            Some(&token),
            json!({ "token": invite.body["token"] }),
        )
        .await
        .expect(200);
        (id, token)
    }

    /// An owner with a vault "Team", an editor and a viewer in it: (owner, vault, editor, viewer)
    /// device tokens.
    pub async fn team(&self) -> (String, VaultId, String, String) {
        let (_, owner) = self.user("owner@example.com").await;
        let vault = self.vault(&owner, "Team").await;
        let (_, editor) = self
            .member(&owner, &vault, "ed@example.com", "editor")
            .await;
        let (_, viewer) = self
            .member(&owner, &vault, "vi@example.com", "viewer")
            .await;
        (owner, vault, editor, viewer)
    }

    /// Uploads `content` as a blob of `vault` and returns its hash.
    pub async fn upload(&self, token: &str, vault: &VaultId, content: &str) -> String {
        let hash = sha(content);
        let r = self
            .send_with(
                "PUT",
                &format!("/vaults/{vault}/blobs/{hash}"),
                Some(token),
                Some(content),
                &[("Content-Type", "application/octet-stream")],
            )
            .await;
        assert_eq!(r.status, 204, "upload: {}", r.body);
        hash
    }

    /// Pushes `ops` to `vault`.
    pub async fn push(&self, token: &str, vault: &VaultId, ops: Value) -> Resp {
        self.post(
            &format!("/vaults/{vault}/changes"),
            Some(token),
            json!({ "ops": ops }),
        )
        .await
    }

    /// Uploads `content` and pushes it to `path`, replacing `base` (`None`: a new file).
    pub async fn write(
        &self,
        token: &str,
        vault: &VaultId,
        path: &str,
        content: &str,
        base: Option<&str>,
    ) -> Resp {
        self.upload(token, vault, content).await;
        self.push(token, vault, json!([put(path, content, base)]))
            .await
    }

    /// An agent token created over HTTP.
    pub async fn agent_token(
        &self,
        token: &str,
        name: &str,
        role: &str,
        vaults: &[&VaultId],
    ) -> Resp {
        let ids: Vec<String> = vaults.iter().map(ToString::to_string).collect();
        self.post(
            "/agent-tokens",
            Some(token),
            json!({ "name": name, "role": role, "vault_ids": ids }),
        )
        .await
    }
}

pub async fn fixture_hash() -> &'static str {
    static HASH: OnceCell<String> = OnceCell::const_new();
    HASH.get_or_init(|| async {
        allmend_server::password::hash(
            allmend_server::password::Password::new(PASSWORD.to_owned()).expect("password"),
        )
        .await
        .expect("hash")
    })
    .await
}

fn parse_response(raw: &[u8]) -> Resp {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("header end");
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("status line");
    let status: u16 = status_line
        .split(' ')
        .nth(1)
        .expect("status")
        .parse()
        .expect("status code");
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let mut body = raw[split + 4..].to_vec();
    if headers
        .iter()
        .any(|(n, v)| n == "transfer-encoding" && v.contains("chunked"))
    {
        body = dechunk(&body);
    }
    let text = String::from_utf8_lossy(&body).into_owned();
    let body = serde_json::from_slice(text.as_bytes()).unwrap_or(Value::Null);
    Resp {
        status,
        headers,
        body,
        text,
    }
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(line_end) = data.windows(2).position(|w| w == b"\r\n") {
        let size = usize::from_str_radix(String::from_utf8_lossy(&data[..line_end]).trim(), 16)
            .unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = line_end + 2;
        out.extend_from_slice(&data[start..start + size]);
        data = &data[start + size + 2..];
    }
    out
}

/// A GC policy with no retention window and no grace: everything unreachable goes.
pub fn keep_nothing() -> vault_store::GcPolicy {
    vault_store::GcPolicy {
        retention: jiff::SignedDuration::ZERO,
        grace: jiff::SignedDuration::ZERO,
        lease_ttl: jiff::SignedDuration::from_mins(5),
    }
}

/// The SHA-256 of `content` in hex: its blob hash.
pub fn sha(content: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(content.as_bytes()))
}

/// A put op writing `content` to `path` over `base`.
pub fn put(path: &str, content: &str, base: Option<&str>) -> Value {
    json!({ "op": "put", "path": path, "hash": sha(content), "base_hash": base.map(sha) })
}

/// A client on the raw bucket, to damage a vault's store behind allmend-server's back.
pub fn raw_s3(cfg: &vault_store::S3Config) -> object_store::aws::AmazonS3 {
    let mut builder = object_store::aws::AmazonS3Builder::new()
        .with_endpoint(&cfg.endpoint)
        .with_bucket_name(&cfg.bucket)
        .with_region(&cfg.region)
        .with_allow_http(cfg.allow_http)
        .with_virtual_hosted_style_request(!cfg.path_style);
    if let Some(c) = &cfg.credentials {
        builder = builder
            .with_access_key_id(&c.access_key_id)
            .with_secret_access_key(c.secret_access_key.expose());
    }
    builder.build().unwrap()
}
