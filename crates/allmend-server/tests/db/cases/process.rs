// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend-server` binary: config, migrate, serve, JSON logs with trace ids, graceful shutdown.

use std::io::Read as _;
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
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let (collector, received) = fake_collector().await;
    let text = config_text(
        &accounts,
        &ctx.vaults_toml(None),
        &format!(
            "[log]\nformat = \"json\"\nlevel = \"info,allmend_server=debug\"\n\
             [telemetry]\notlp_endpoint = \"http://{collector}\"\nmetrics_interval_secs = 3600"
        ),
    )
    .replace(
        "listen = \"127.0.0.1:0\"",
        &format!("listen = \"127.0.0.1:{port}\""),
    );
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

    let mut child = Command::new(BIN)
        .env_remove("RUST_LOG")
        .arg("--config")
        .arg(&config)
        .arg("serve")
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let trace = format!("{}{}", ctx.prefix, "ab".repeat(12));
    let mut answer = None;
    for _ in 0..100 {
        if let Some(r) = get(port, "/healthz", &trace).await {
            answer = Some(r);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let answer = answer.expect("allmend-server answered /healthz");
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    let missing = get(port, "/nope", &trace).await.unwrap();
    assert!(
        missing.starts_with("HTTP/1.1 404") && missing.contains(&trace),
        "{missing}"
    );

    let status = Command::new("kill")
        .arg("-TERM")
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(status.success());
    let exit = tokio::task::spawn_blocking(move || {
        let status = child.wait().unwrap();
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        (status, stderr)
    })
    .await
    .unwrap();
    let (status, stderr) = exit;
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
