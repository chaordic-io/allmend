// SPDX-License-Identifier: AGPL-3.0-or-later
//! The state replicas share in the account database (docs/proposals/app-sync.md §3.18): its GC
//! pass, its failures, and the vault write lock's connections (R-3.8.10, R-3.13.9).

use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use allmend_server::config::GcConfig;
use allmend_server::db::{Backend, MCP_SESSION_KEEP_SECS};
use allmend_server::ids::{AgentTokenId, VaultId};
use allmend_server::mcp::fs::{HISTORY_BLOB_BYTES, Mirror, StoreFs};
use allmend_server::server::gc_once;
use serde_json::json;
use vault_core::paths::VaultPath;
use vault_core::vault::{Fs as _, FsError};

use crate::support::{App, Ctx, logs};

/// Runs `f` on a blocking thread in the current span, so its log lines keep the case's trace id.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let span = tracing::Span::current();
    tokio::task::spawn_blocking(move || span.in_scope(f))
        .await
        .unwrap()
}

/// `agent`'s view of `vault` through `on`'s state.
fn store_fs(on: &App, vault: &VaultId, agent: &AgentTokenId) -> Arc<StoreFs> {
    Arc::new(StoreFs::new(
        Arc::new(Mirror::new(vault.clone())),
        on.state.clone(),
        agent.clone(),
    ))
}

fn local(path: &str) -> VaultPath {
    VaultPath::new(&format!(".allmend/local/{path}")).unwrap()
}

/// The rows of `table`.
async fn rows(app: &App, table: &str) -> i64 {
    let sql = match table {
        "rate_limits" => "SELECT COUNT(*) FROM rate_limits",
        "mcp_sessions" => "SELECT COUNT(*) FROM mcp_sessions",
        other => panic!("no count for {other}"),
    };
    let (n,): (i64,) = sqlx::query_as(sql).fetch_one(app.db.pool()).await.unwrap();
    n
}

/// Moves every shared bucket's last use `ms` back.
async fn age_buckets(app: &App, ms: i64) {
    sqlx::query("UPDATE rate_limits SET updated_ms = updated_ms - $1")
        .bind(ms)
        .execute(app.db.pool())
        .await
        .unwrap();
}

/// One request through each limited route, each taking a token from its limiter's bucket
/// before anything else is checked.
async fn take_from_every_limit(app: &App, round: u32) {
    let email = format!("owner{round}@example.com");
    let (_, owner) = app.user(&email).await;
    let vault = app.vault(&owner, "Home").await;
    let password = crate::support::PASSWORD;
    app.post(
        "/auth/signup",
        None,
        json!({ "email": format!("late{round}@example.com"), "password": password }),
    )
    .await;
    app.post(
        "/auth/login",
        None,
        json!({ "email": email, "password": "wrong", "device_name": "d" }),
    )
    .await;
    app.agent_token(&owner, "bot", "editor", &[&vault])
        .await
        .expect(201);
    let report = json!({
        "code": "internal", "operation": "op", "detail": "", "app_version": "1",
        "platform": "amiga",
    });
    app.post("/client-errors", Some(&owner), report)
        .await
        .expect_err(422, "validation_failed");
    app.post("/oauth/register", None, json!({})).await;
    app.post("/oauth/token", None, json!({})).await;
}

// R-3.8.10, R-3.13.9: the GC pass deletes the shared buckets of every kind of limit once they
// are full again, never one still filling (the limiter counts in milliseconds), and the MCP
// sessions past their keep; a failed prune is logged once.
pub async fn the_gc_pass_prunes_full_buckets_and_old_mcp_sessions(ctx: Ctx) {
    // Every limit full again 5 minutes after its last use.
    let limit = "{ burst = 5, per_minute = 1 }";
    let app = ctx
        .app(&format!(
            "[limits]\nlogin = {limit}\nsignup = {limit}\ntoken_create = {limit}\n\
             oauth_token = {limit}\noauth_register = {limit}\nclient_errors = {limit}"
        ))
        .await;
    let gc = GcConfig::default();
    take_from_every_limit(&app, 1).await;
    if ctx.backend == Backend::Postgres {
        let kinds: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT kind FROM rate_limits ORDER BY kind")
                .fetch_all(app.db.pool())
                .await
                .unwrap();
        let kinds: Vec<&str> = kinds.iter().map(|(k,)| k.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "client_errors",
                "login",
                "oauth_register",
                "oauth_token",
                "signup",
                "token_create"
            ]
        );
        let taken = rows(&app, "rate_limits").await;
        gc_once(&app.state, &gc).await;
        assert_eq!(rows(&app, "rate_limits").await, taken, "just used");
        age_buckets(&app, 200_000).await;
        gc_once(&app.state, &gc).await;
        assert_eq!(rows(&app, "rate_limits").await, taken, "still filling");
        age_buckets(&app, 101_000).await;
        assert_eq!(
            app.state.prune_rate_limits().await.unwrap(),
            u64::try_from(taken).unwrap()
        );
        assert_eq!(rows(&app, "rate_limits").await, 0);
        // And through the GC pass itself.
        take_from_every_limit(&app, 2).await;
        age_buckets(&app, 301_000).await;
        gc_once(&app.state, &gc).await;
        assert_eq!(rows(&app, "rate_limits").await, 0, "pruned by the pass");
    } else {
        // In process: nothing shared, nothing to prune.
        assert_eq!(app.state.prune_rate_limits().await.unwrap(), 0);
    }

    let id = "0b5b4b1e-8f7c-4c3e-a1d2-7d1c9e0f6a55";
    app.db
        .put_mcp_session(id, r#"{"protocolVersion":"2025-06-18"}"#, app.clock.now())
        .await
        .unwrap();
    app.clock.advance(MCP_SESSION_KEEP_SECS - 1);
    gc_once(&app.state, &gc).await;
    assert_eq!(rows(&app, "mcp_sessions").await, 1, "still kept");
    app.clock.advance(1);
    gc_once(&app.state, &gc).await;
    assert_eq!(rows(&app, "mcp_sessions").await, 0, "pruned by the pass");

    if ctx.backend == Backend::Postgres {
        sqlx::query("ALTER TABLE rate_limits RENAME TO rate_limits_gone")
            .execute(app.db.pool())
            .await
            .unwrap();
        gc_once(&app.state, &gc).await;
        let errors = logs::take_where(|c| c.text.contains("pruning rate-limit rows failed"));
        assert_eq!(errors.len(), 1, "{errors:#?}");
    }
}

// R-3.8.10, E9: a shared bucket that cannot be read is a failed dependency, never a limit and
// never a pass: 500 `internal` (OAuth: `server_error`), logged once with the request's trace id.
pub async fn a_failed_shared_bucket_is_a_logged_failure(ctx: Ctx) {
    if ctx.backend != Backend::Postgres {
        return; // SQLite's buckets are in process.
    }
    let app = ctx.app("").await;
    sqlx::query("ALTER TABLE rate_limits RENAME TO rate_limits_gone")
        .execute(app.db.pool())
        .await
        .unwrap();
    let login = json!({ "email": "a@example.com", "password": "pw", "device_name": "d" });
    let r = app
        .post("/auth/login", None, login)
        .await
        .expect_err(500, "internal");
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].trace_id.as_deref(), r.header("x-trace-id"));
    for route in ["/oauth/token", "/oauth/register"] {
        let r = app.post(route, None, json!({})).await;
        assert_eq!(r.status, 500, "{route}: {}", r.text);
        assert_eq!(r.body["error"], "server_error", "{route}: {}", r.body);
        let errors = logs::take(&ctx.prefix);
        assert_eq!(errors.len(), 1, "{route}: {errors:#?}");
        assert_eq!(errors[0].trace_id.as_deref(), r.header("x-trace-id"));
    }
}

// R-3.13.9: a write lock dropped without its release (a panic in the write it guards) closes its
// connection, so the lock is free for every replica, never kept by a pooled connection.
pub async fn a_dropped_write_lock_is_released_everywhere(ctx: Ctx) {
    let app = ctx.app("").await;
    let replica = app.replica().await;
    let key = 0x5eed_1234;
    let Some(lock) = app.db.try_local_lock(key).await.unwrap() else {
        assert_eq!(ctx.backend, Backend::Sqlite, "Postgres has the lock");
        return;
    };
    assert!(replica.db.try_local_lock(key).await.unwrap().is_none());
    drop(lock);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let again = loop {
        if let Some(lock) = replica.db.try_local_lock(key).await.unwrap() {
            break lock;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the dropped lock was kept"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    again.release().await;
    // Released properly, it is free at once, and its connection serves the next lock.
    let lock = app.db.try_local_lock(key).await.unwrap().unwrap();
    lock.release().await;

    // A write that panics while holding the vault's lock leaves it free for the other replica.
    let (vault, _, _, agent) = super::mcp::synced(&app, "editor").await;
    let one = store_fs(&app, &vault, &agent.id);
    let panicked = tokio::task::spawn_blocking(move || {
        one.with_lock(&mut || std::panic::resume_unwind(Box::new("a bug in the write")))
    })
    .await;
    assert!(panicked.is_err());
    let two = store_fs(&replica, &vault, &agent.id);
    blocking(move || two.with_lock(&mut || Ok(())))
        .await
        .unwrap();
}

// R-3.13.9: writers holding the write locks of more vaults than the account database has
// connections all finish: a held lock never takes a connection the writes need.
pub async fn many_vaults_written_at_once_all_finish(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, _, _, agent) = super::mcp::synced(&app, "editor").await;
    let (_, owner) = app.user("many@example.com").await;
    let mut writers = Vec::new();
    for n in 0..24 {
        let vault = app.vault(&owner, &format!("V{n}")).await;
        let fs = store_fs(&app, &vault, &agent.id);
        writers.push(blocking(move || {
            fs.with_lock(&mut || {
                // Every writer holds its lock while the others take theirs.
                std::thread::sleep(Duration::from_millis(300));
                fs.write_atomic(&local("n"), b"written")
            })
        }));
    }
    let started = std::time::Instant::now();
    for outcome in futures_util::future::join_all(writers).await {
        outcome.unwrap();
    }
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "no write waited out the pool"
    );
}

// R-3.13.9: a write that waits too long for the vault's lock another replica holds is refused
// (`WouldBlock`, try again; no error log), and history versions written through the server copy
// stay under their bound, the oldest dropped first.
pub async fn the_server_copy_refuses_a_stuck_lock_and_bounds_history(ctx: Ctx) {
    let app = ctx.app("").await;
    let replica = app.replica().await;
    let (vault, _, _, agent) = super::mcp::synced(&app, "editor").await;
    let one = store_fs(&app, &vault, &agent.id);
    let two = Arc::new(
        StoreFs::new(
            Arc::new(Mirror::new(vault.clone())),
            replica.state.clone(),
            agent.id.clone(),
        )
        .with_lock_wait(Duration::from_millis(100)),
    );
    let (inside, entered) = std::sync::mpsc::channel();
    let (done, finish) = std::sync::mpsc::channel::<()>();
    let holder = tokio::spawn(blocking(move || {
        one.with_lock(&mut || {
            inside.send(()).unwrap();
            finish.recv().unwrap();
            Ok(())
        })
    }));
    let refused = blocking(move || {
        entered.recv().unwrap();
        two.with_lock(&mut || Ok(()))
    })
    .await;
    done.send(()).unwrap();
    holder.await.unwrap().unwrap();
    if ctx.backend == Backend::Postgres {
        match refused {
            Err(FsError::Io { kind, message, .. }) => {
                assert_eq!(kind, ErrorKind::WouldBlock);
                assert!(message.contains("try again"), "{message}");
            }
            other => panic!("refused, not {other:?}"),
        }
    } else {
        // SQLite: one process serves, whose own lock is all there is.
        refused.unwrap();
    }

    let fs = store_fs(&app, &vault, &agent.id);
    let blob =
        |name: &str| VaultPath::new(&format!("{}/{name}", vault_core::history::BLOBS_DIR)).unwrap();
    let half = usize::try_from(HISTORY_BLOB_BYTES / 2 + 1).unwrap();
    let (a, b) = (blob("a"), blob("b"));
    let lens = blocking(move || {
        fs.write_atomic(&a, &vec![1; half]).unwrap();
        // Written in this order, so `a` is the oldest even within one clock millisecond.
        std::thread::sleep(Duration::from_millis(5));
        fs.write_atomic(&b, &vec![2; half]).unwrap();
        (fs.len(&a).unwrap(), fs.len(&b).unwrap())
    })
    .await;
    assert_eq!(lens, (None, Some(u64::try_from(half).unwrap())));
}

// E9: a failure of the server copy's local files is logged once at error by the server copy on
// a tool's read or write, which nothing above it logs; while a session opens, whose caller
// handles it, it is not logged at error there: opening only compacts history, whose failure is
// one warning and never stops the open (R-3.3.12).
pub async fn local_file_failures_are_logged_once(ctx: Ctx) {
    use allmend_server::mcp::Sessions;
    let app = ctx.app("").await;
    let (vault, _, _, agent) = super::mcp::synced(&app, "editor").await;
    let sessions = Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    );
    sqlx::query("ALTER TABLE vault_local_files RENAME TO vault_local_files_gone")
        .execute(app.db.pool())
        .await
        .unwrap();
    let fs = store_fs(&app, &vault, &agent.id);
    let read = blocking(move || fs.read(&local("history/log.jsonl"))).await;
    assert!(read.is_err());
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0].text.contains("the vault's local files failed"),
        "{errors:#?}"
    );
    let opened = sessions.session(&agent, &vault).await;
    assert!(opened.is_ok(), "{opened:?}");
    let errors = logs::take(&ctx.prefix);
    assert!(errors.is_empty(), "{errors:#?}");
}
