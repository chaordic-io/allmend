// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend-server` binary: config, migrate, serve, JSON logs with trace ids, graceful shutdown.

use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::support::{Ctx, config_text, raw_s3};

const BIN: &str = env!("CARGO_BIN_EXE_allmend-server");

async fn get(port: u16, path: &str, trace: &str) -> Option<String> {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .ok()?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\ntraceparent: 00-{trace}-00f067aa0ba902b7-01\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).await.ok()?;
    Some(out)
}

fn refuses_bad_config(dir: &std::path::Path) {
    // A bad config file stops before anything starts.
    let bad = dir.join("bad.toml");
    std::fs::write(&bad, "listen = 1").unwrap();
    let out = Command::new(BIN)
        .env_remove("RUST_LOG")
        .arg("--config")
        .arg(&bad)
        .arg("migrate")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid config"));
    let missing = Command::new(BIN)
        .arg("--config")
        .arg(dir.join("none.toml"))
        .arg("serve")
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));
}

pub async fn the_binary_migrates_serves_and_stops_gracefully(ctx: Ctx) {
    let (db, accounts, _keep) = ctx.fresh_db().await;
    db.close().await;
    let dir = tempfile::tempdir().unwrap();
    let (collector, received) = fake_collector().await;
    // `listen` stays on port 0: the server binds a free port itself and logs it. Regression: a
    // port chosen here and released was taken by a parallel case's server, which answered
    // `/healthz`, so the SIGTERM reached a binary still starting and killed it (2026-12-07).
    let text = config_text(
        &accounts,
        &ctx.vaults_toml(None),
        &format!(
            "[log]\nformat = \"json\"\nlevel = \"info,allmend_server=debug\"\n\
             [telemetry]\notlp_endpoint = \"http://{collector}\"\nmetrics_interval_secs = 3600"
        ),
    );
    assert!(text.contains("listen = \"127.0.0.1:0\""), "{text}");
    let config = dir.path().join("allmend-server.toml");
    std::fs::write(&config, &text).unwrap();

    refuses_bad_config(dir.path());

    let out = Command::new(BIN)
        .env_remove("RUST_LOG")
        .arg("--config")
        .arg(&config)
        .arg("migrate")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("migrations applied"));

    let mut child = Serving::spawn(&config);
    let port = child.listening_port().await;
    let trace = format!("{}{}", ctx.prefix, "ab".repeat(12));
    let answer = get(port, "/healthz", &trace)
        .await
        .expect("allmend-server answered /healthz");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let missing = get(port, "/nope", &trace).await.unwrap();
    assert!(
        missing.starts_with("HTTP/1.1 404") && missing.contains(&trace),
        "{missing}"
    );

    let (status, stderr) = child.terminate().await;
    assert!(status.success(), "graceful exit; logs:\n{stderr}");
    check_logs(&stderr, &trace, &text, &accounts);
    verify_command(&config).await;
    // R-3.8.14: on shutdown the buffered spans and metrics went to the collector as OTLP/HTTP protobuf.
    let received = received.lock().unwrap().clone();
    for path in ["POST /v1/traces", "POST /v1/metrics"] {
        assert!(
            received
                .iter()
                .any(|r| r.starts_with(path) && r.contains("application/x-protobuf")),
            "{path} in {received:?}"
        );
    }
}

/// R-3.8.16: SIGTERM while the binary is still starting (connecting the store and the database,
/// migrating) stops it gracefully: exit 0 and the lifecycle log, not death by the signal.
/// Regression: the handler was installed only once serving began, so a SIGTERM during startup
/// killed it without a log line (2026-12-07).
pub async fn a_stop_while_starting_is_graceful(ctx: Ctx) {
    let (db, accounts, _keep) = ctx.fresh_db().await;
    db.close().await;
    let dir = tempfile::tempdir().unwrap();
    let text = config_text(
        &accounts,
        &ctx.vaults_toml(None),
        "[log]\nformat = \"json\"",
    );
    let config = dir.path().join("allmend-server.toml");
    std::fs::write(&config, &text).unwrap();
    let mut child = Serving::spawn(&config);
    // The first line it logs, before it connects anything: from here on a stop is graceful.
    child.wait_for("allmend-server starting").await;
    let (status, stderr) = child.terminate().await;
    assert!(
        status.success(),
        "graceful exit ({status}); logs:\n{stderr}"
    );
    let lines: Vec<Value> = stderr
        .lines()
        .map(|l| serde_json::from_str(l).expect("every log line is JSON"))
        .collect();
    assert!(
        lines.iter().all(|l| l["level"] != "ERROR"),
        "no error logs:\n{stderr}"
    );
    let messages: Vec<&str> = lines
        .iter()
        .filter_map(|l| l["fields"]["message"].as_str())
        .collect();
    let at = |m: &str| {
        messages
            .iter()
            .position(|x| *x == m)
            .unwrap_or_else(|| panic!("{m} in {messages:?}"))
    };
    assert!(at("allmend-server starting") < at("shutting down"));
    assert!(at("shutting down") < at("allmend-server stopped"));
}

/// Review question vaultd#1 (recommended answer, assumed 2026-12-07, not confirmed): while
/// startup sits on an unreachable store's retries, a first SIGTERM waits for it, and a second
/// stops the process at once (exit 130), with one line saying so.
pub async fn a_second_stop_while_starting_stops_at_once(ctx: Ctx) {
    let (db, accounts, _keep) = ctx.fresh_db().await;
    db.close().await;
    let dir = tempfile::tempdir().unwrap();
    // Nothing listens on port 1: the store's probe retries for about a minute.
    let text = config_text(
        &accounts,
        &ctx.vaults_toml(Some("http://127.0.0.1:1")),
        "[log]\nformat = \"json\"",
    );
    let config = dir.path().join("allmend-server.toml");
    std::fs::write(&config, &text).unwrap();
    let mut child = Serving::spawn(&config);
    child.wait_for("allmend-server starting").await;
    child.signal();
    child.wait_for("shutting down").await;
    let started = std::time::Instant::now();
    let (status, stderr) = child.terminate().await;
    assert_eq!(status.code(), Some(130), "{status}; logs:\n{stderr}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "stopped at once, not after the retries ({:?})",
        started.elapsed()
    );
    assert!(
        stderr.contains("a second stop signal: stopping at once"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("\"level\":\"ERROR\""),
        "no error logs:\n{stderr}"
    );
}

/// R-3.8.16, "at any point": a second Ctrl-C while the exit flushes the telemetry to a collector
/// that accepts connections but never answers stops the process at once (exit 130), well before
/// the export timeouts. Regression: the flush ran after the runtime, and with it the listener for
/// a second signal, was gone, so the signal was ignored (2026-12-07).
pub async fn a_second_ctrl_c_while_flushing_stops_at_once(ctx: Ctx) {
    let (db, accounts, _keep) = ctx.fresh_db().await;
    db.close().await;
    let dir = tempfile::tempdir().unwrap();
    // Accepts and then holds every connection without answering.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let collector = silent.local_addr().unwrap();
    let held = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((stream, _)) = silent.accept().await {
            open.push(stream);
        }
    });
    let text = config_text(
        &accounts,
        &ctx.vaults_toml(None),
        &format!(
            "[log]\nformat = \"json\"\n\
             [telemetry]\notlp_endpoint = \"http://{collector}\"\nmetrics_interval_secs = 3600"
        ),
    );
    let config = dir.path().join("allmend-server.toml");
    std::fs::write(&config, &text).unwrap();
    let mut child = Serving::spawn(&config);
    let port = child.listening_port().await;
    // A request, so there are spans to flush.
    let trace = format!("{}{}", ctx.prefix, "cd".repeat(12));
    assert!(get(port, "/healthz", &trace).await.is_some());
    child.send("-INT");
    child.wait_for("allmend-server stopped").await;
    let started = std::time::Instant::now();
    child.send("-INT");
    let (status, stderr) = child.exited().await;
    held.abort();
    assert_eq!(status.code(), Some(130), "{status}; logs:\n{stderr}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "stopped at once, not after the export timeouts ({:?})",
        started.elapsed()
    );
    assert!(
        stderr.contains("a second stop signal: stopping at once"),
        "{stderr}"
    );
}

/// `allmend-server serve` as a child process, its stderr (the JSON log) read line by line.
struct Serving {
    child: std::process::Child,
    lines: tokio::sync::mpsc::UnboundedReceiver<String>,
    seen: Vec<String>,
}

impl Serving {
    fn spawn(config: &std::path::Path) -> Self {
        let mut child = Command::new(BIN)
            .env_remove("RUST_LOG")
            .arg("--config")
            .arg(config)
            .arg("serve")
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, lines) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::BufRead::lines(std::io::BufReader::new(stderr)) {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    /// Waits (up to 60 s) for the log line whose message is `message`, and returns it.
    async fn wait_for(&mut self, message: &str) -> Value {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let line = tokio::time::timeout_at(deadline, self.lines.recv())
                .await
                .unwrap_or_else(|_| panic!("no {message:?} in time; logs:\n{}", self.log()));
            let Some(line) = line else {
                panic!("exited before {message:?}; logs:\n{}", self.log());
            };
            self.seen.push(line);
            let parsed: Value = serde_json::from_str(self.seen.last().unwrap()).unwrap_or_default();
            if parsed["fields"]["message"] == message {
                return parsed;
            }
        }
    }

    /// The port its own "listening" line names: the one it bound, which no other server can
    /// answer for.
    async fn listening_port(&mut self) -> u16 {
        let line = self.wait_for("allmend-server listening").await;
        let addr: std::net::SocketAddr = line["fields"]["addr"]
            .as_str()
            .and_then(|a| a.parse().ok())
            .unwrap_or_else(|| panic!("an address in {line}"));
        addr.port()
    }

    /// Sends SIGTERM and goes on.
    fn signal(&self) {
        self.send("-TERM");
    }

    /// Sends `signal` (`-TERM`, `-INT`) and goes on.
    fn send(&self, signal: &str) {
        let pid = self.child.id().to_string();
        let killed = Command::new("kill").args([signal, &pid]).status().unwrap();
        assert!(killed.success());
    }

    /// Sends SIGTERM, waits for the exit, and returns its status and the whole log.
    async fn terminate(self) -> (std::process::ExitStatus, String) {
        self.signal();
        self.exited().await
    }

    /// Waits for the exit and returns its status and the whole log.
    async fn exited(mut self) -> (std::process::ExitStatus, String) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "no exit after the signal; logs:\n{}",
                self.log()
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        // The reader ends at the end of stderr, after the exit.
        while let Some(line) = self.lines.recv().await {
            self.seen.push(line);
        }
        (status, self.log())
    }

    fn log(&self) -> String {
        self.seen.join("\n")
    }
}

impl Drop for Serving {
    /// A failed case leaves no server running.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An OTLP/HTTP endpoint that answers 200 to everything and keeps each request's head.
async fn fake_collector() -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = std::sync::Arc::clone(&received);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let keep = std::sync::Arc::clone(&keep);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0_u8; 8192];
                // Read the head, then the body by Content-Length, then answer.
                loop {
                    let Ok(n) = stream.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(0);
                    if buf.len() >= end + 4 + length {
                        keep.lock().unwrap().push(head.replacen("post", "POST", 1));
                        let _ = stream
                            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
                            .await;
                        buf.drain(..end + 4 + length);
                    }
                }
            });
        }
    });
    (addr, received)
}

/// The server's stderr: JSON lines, the lifecycle messages, no errors, trace ids, and none of the
/// secrets in `config` (the config file's text; `accounts` its `[storage.accounts]` body).
fn check_logs(stderr: &str, trace: &str, config: &str, accounts: &str) {
    let lines: Vec<Value> = stderr
        .lines()
        .map(|l| serde_json::from_str(l).expect("every log line is JSON"))
        .collect();
    let messages: Vec<&str> = lines
        .iter()
        .filter_map(|l| l["fields"]["message"].as_str())
        .collect();
    for expected in [
        "allmend-server listening",
        "shutting down",
        "allmend-server stopped",
    ] {
        assert!(messages.contains(&expected), "{expected} in {messages:?}");
    }
    assert!(
        lines.iter().all(|l| l["level"] != "ERROR"),
        "no error logs:\n{stderr}"
    );
    // Request log lines carry the request's trace id.
    let request_lines: Vec<&Value> = lines
        .iter()
        .filter(|l| l["fields"]["message"] == "request done")
        .collect();
    assert!(!request_lines.is_empty(), "{stderr}");
    assert!(
        request_lines.iter().all(|l| l["span"]["trace_id"] == trace),
        "{stderr}"
    );
    // E9, no secrets in the logs: the S3 secret key and, on Postgres, the accounts URL and its
    // password. Each one is checked to be in the config, so the check cannot go vacuous.
    let mut secrets = vec![test_support::SECRET_KEY.to_owned()];
    if accounts.contains("kind = \"postgres\"") {
        let url = accounts
            .split('"')
            .find(|part| part.starts_with("postgres://"))
            .expect("the accounts URL");
        secrets.push(url.to_owned());
        secrets.push(format!(":{}@", test_support::POSTGRES_PASSWORD));
    }
    for secret in &secrets {
        assert!(config.contains(secret.as_str()), "{secret} in the config");
        assert!(
            !stderr.contains(secret.as_str()),
            "{secret} in the logs:\n{stderr}"
        );
    }
}

/// The container's health check: `allmend-server healthcheck` against a running server.
pub async fn the_health_check_command_asks_the_server(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_db, accounts, _keep) = ctx.fresh_db().await;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("allmend-server.toml");
    let text = config_text(&accounts, &ctx.vaults_toml(None), "").replace(
        "listen = \"127.0.0.1:0\"",
        &format!("listen = \"0.0.0.0:{}\"", app.addr.port()),
    );
    std::fs::write(&config, text).unwrap();
    healthcheck_command(&config).await;
}

/// `allmend-server healthcheck` asks the running server over loopback: 0 for a 200, 1 otherwise, and
/// nothing on stdout or in the logs (the container's health check, no shell in the image).
async fn healthcheck_command(config: &std::path::Path) {
    let run = |path: &'static str| {
        let config = config.to_owned();
        tokio::task::spawn_blocking(move || {
            Command::new(BIN)
                .env_remove("RUST_LOG")
                .arg("--config")
                .arg(&config)
                .args(["healthcheck", "--path", path])
                .output()
                .unwrap()
        })
    };
    let healthy = run("/healthz").await.unwrap();
    assert!(
        healthy.status.success(),
        "{}",
        String::from_utf8_lossy(&healthy.stderr)
    );
    assert!(healthy.stdout.is_empty() && healthy.stderr.is_empty());
    let unhealthy = run("/nope").await.unwrap();
    assert_eq!(unhealthy.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unhealthy.stderr).contains("404"));
}

/// R-3.9.11: `allmend-server verify <vault>` checks a vault in the store and prints a JSON report.
async fn verify_command(config: &std::path::Path) {
    let parsed = allmend_server::config::Config::load(config).unwrap();
    let store = vault_store::Store::connect(parsed.storage.vaults.s3())
        .await
        .unwrap();
    let id = allmend_server::ids::VaultId::random();
    store
        .vault(id.as_str().parse().unwrap())
        .create(jiff::Timestamp::now())
        .await
        .unwrap();
    let run = |id: String| {
        let config = config.to_owned();
        tokio::task::spawn_blocking(move || {
            Command::new(BIN)
                .env_remove("RUST_LOG")
                .arg("--config")
                .arg(&config)
                .arg("verify")
                .arg(id)
                .output()
                .unwrap()
        })
    };
    let ok = run(id.to_string()).await.unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let report: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(report["head"], 0);
    assert_eq!(report["problems"], serde_json::json!([]));
    let unknown = run(allmend_server::ids::VaultId::random().to_string())
        .await
        .unwrap();
    assert_eq!(unknown.status.code(), Some(1));
    let malformed = run("../x".to_owned()).await.unwrap();
    assert_eq!(malformed.status.code(), Some(1));
    verify_reports_damage(config, &store).await;
}

/// R-3.9.11: a vault whose store lost one blob and holds other bytes under another's hash:
/// `verify` names both, and the binary exits 1 with the report on stdout.
async fn verify_reports_damage(config: &std::path::Path, store: &vault_store::Store) {
    use object_store::ObjectStoreExt as _;
    let parsed = allmend_server::config::Config::load(config).unwrap();
    let s3config = parsed.storage.vaults.s3();
    let broken = allmend_server::ids::VaultId::random();
    let vault = store.vault(broken.as_str().parse().unwrap());
    vault.create(jiff::Timestamp::now()).await.unwrap();
    let (gone, wrong) = (b"lost".as_slice(), b"replaced".as_slice());
    let mut ops = Vec::new();
    for (path, content) in [("a.md", gone), ("b.md", wrong)] {
        let hash = vault_store::BlobHash::of(content);
        vault.put_blob(&hash, content.to_vec()).await.unwrap();
        ops.push(vault_store::Op::Put {
            path: path.parse().unwrap(),
            hash,
            base_hash: None,
        });
    }
    vault
        .commit(&vault_store::Change {
            rev: vault_store::Rev::new(1).unwrap(),
            parent: vault_store::Rev::ZERO,
            actor: "user:u".parse().unwrap(),
            device: None,
            timestamp: jiff::Timestamp::now(),
            ops,
            client_change_id: None,
            coauthors: Vec::new(),
            session: None,
        })
        .await
        .unwrap();
    let raw = raw_s3(s3config);
    let key = |content: &[u8]| {
        let prefix = s3config.prefix.trim_matches('/');
        let root = if prefix.is_empty() {
            broken.to_string()
        } else {
            format!("{prefix}/{broken}")
        };
        object_store::path::Path::from(format!(
            "{root}/blobs/{}",
            vault_store::BlobHash::of(content)
        ))
    };
    raw.delete(&key(gone)).await.unwrap();
    raw.put(&key(wrong), b"other bytes".to_vec().into())
        .await
        .unwrap();
    let report = allmend_server::sync::verify(
        &vault,
        jiff::Timestamp::now(),
        jiff::SignedDuration::from_hours(30 * 24),
    )
    .await
    .unwrap();
    assert_eq!(report.blobs_checked, 2);
    assert_eq!(report.problems.len(), 2, "{:?}", report.problems);
    let named = |content: &[u8]| {
        let hash = vault_store::BlobHash::of(content).to_string();
        report.problems.iter().any(|p| p.contains(&hash))
    };
    assert!(named(gone) && named(wrong), "{:?}", report.problems);
    let config = config.to_owned();
    let id = broken.to_string();
    let bad = tokio::task::spawn_blocking(move || {
        Command::new(BIN)
            .env_remove("RUST_LOG")
            .arg("--config")
            .arg(&config)
            .arg("verify")
            .arg(id)
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    let printed: Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(
        printed["problems"].as_array().map(Vec::len),
        Some(2),
        "{printed}"
    );
}

/// R-3.9.1: `allmend-server serve` refuses to start when the vault store cannot be used.
pub async fn the_binary_refuses_an_unusable_store(ctx: Ctx) {
    let (db, accounts, _keep) = ctx.fresh_db().await;
    db.close().await;
    let dir = tempfile::tempdir().unwrap();
    // A port nothing listens on, held for the whole test: bound but never listening, so a
    // connection is refused and no other process (a parallel test's SeaweedFS) can take it.
    // Regression: the port was freed right away, a parallel test's store took it, the probe
    // passed, and the binary served until the test timed out (2026-11-29, `make check`).
    let held = tokio::net::TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let dead = format!("http://{}", held.local_addr().unwrap());
    let vaults = test_support::Seaweed::server_storage_at(&dead, "unused");
    let config = dir.path().join("allmend-server.toml");
    std::fs::write(
        &config,
        config_text(&accounts, &vaults, "[log]\nformat = \"json\""),
    )
    .unwrap();
    let out = tokio::task::spawn_blocking(move || {
        Command::new(BIN)
            .env_remove("RUST_LOG")
            .arg("--config")
            .arg(&config)
            .arg("serve")
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("vault store"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    drop(held);
}
