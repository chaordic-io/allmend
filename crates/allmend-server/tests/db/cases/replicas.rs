// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server scales by adding replicas (docs/proposals/app-sync.md §3.18, step 16): two
//! replicas on one account database and store, behind a round-robin proxy, serve the web
//! session (R-3.8.17), sync, remote MCP sessions (R-3.13.9) and rate limits (R-3.8.10) as one
//! server would; one replica is stopped and started again mid-run, and nothing is lost or
//! refused that one server would have accepted. With SQLite, which one process serves, the rate
//! limits stay per process, and that is checked too.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use allmend_server::db::{Backend, LocalRename, MCP_SESSION_KEEP_SECS};
use allmend_server::ratelimit::{Limit, Limiter, RateLimiter};
use rmcp::ServiceExt as _;
use rmcp::model::{ClientCapabilities, ClientConfig, Implementation};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};

use super::mcp_http::{Client, call, ok, rows_by_model, synced};
use super::web::{WEB, cookie_login, with_cookie};
use crate::support::{App, Ctx, Resp};

/// A round-robin TCP proxy, as a load balancer in front of the replicas: each connection goes
/// to the next replica in rotation; a replica taken out of rotation (a failed health check) or
/// that refuses the connection is passed over for the next.
struct Front {
    addr: SocketAddr,
    backends: Arc<Mutex<Vec<Option<SocketAddr>>>>,
    /// The connections each backend slot took.
    served: Arc<Vec<AtomicUsize>>,
    task: tokio::task::JoinHandle<()>,
}

impl Front {
    async fn start(backends: Vec<SocketAddr>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let served: Arc<Vec<AtomicUsize>> =
            Arc::new(backends.iter().map(|_| AtomicUsize::new(0)).collect());
        let backends = Arc::new(Mutex::new(
            backends.into_iter().map(Some).collect::<Vec<_>>(),
        ));
        let (pool, counts) = (Arc::clone(&backends), Arc::clone(&served));
        let task = tokio::spawn(async move {
            let next = AtomicUsize::new(0);
            loop {
                let Ok((mut inbound, _)) = listener.accept().await else {
                    return;
                };
                let start = next.fetch_add(1, Ordering::Relaxed);
                let slots = pool.lock().unwrap().clone();
                let counts = Arc::clone(&counts);
                tokio::spawn(async move {
                    for i in 0..slots.len() {
                        let slot = (start + i) % slots.len();
                        let Some(backend) = slots[slot] else { continue };
                        if let Ok(mut outbound) = TcpStream::connect(backend).await {
                            counts[slot].fetch_add(1, Ordering::Relaxed);
                            let _ =
                                tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                            return;
                        }
                    }
                });
            }
        });
        Self {
            addr,
            backends,
            served,
            task,
        }
    }

    /// Puts `slot` in rotation at `addr`, or takes it out.
    fn set(&self, slot: usize, addr: Option<SocketAddr>) {
        self.backends.lock().unwrap()[slot] = addr;
    }

    fn served(&self, slot: usize) -> usize {
        self.served[slot].load(Ordering::Relaxed)
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// An MCP session through the proxy whose every request opens a new connection, so the
/// requests of one session go to the replicas in turn.
async fn mcp_session(front: SocketAddr, token: &str) -> Client {
    let http = reqwest::Client::builder()
        .pool_max_idle_per_host(0)
        .build()
        .expect("http client");
    let config = StreamableHttpClientTransportConfig::with_uri(format!("http://{front}/mcp"))
        .auth_header(token);
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("replica-client", "1"),
    )
    .serve(StreamableHttpClientTransport::with_client(http, config))
    .await
    .expect("an MCP session through the proxy")
}

/// The claim hold `two` is refused with on `t-bugs`: its instance.
async fn holder(two: &Client) -> Value {
    let (failed, e) = call(two, "claim_task", json!({ "id": "t-bugs" })).await;
    assert!(failed, "{e}");
    assert_eq!(e["error"]["code"], "claim_refused", "{e}");
    e["error"]["data"]["hold"]["instance"].clone()
}

/// `one` claims `t-bugs` again, `times` times: each time it already holds it, whichever
/// replica serves the call (R-3.13.8: one session, one instance, on every replica).
async fn still_holds(one: &Client, times: usize) {
    for _ in 0..times {
        let v = ok(call(one, "claim_task", json!({ "id": "t-bugs" })).await);
        assert_eq!(v["already"], true, "{v}");
    }
}

/// `GET /me` with the web session's cookie at `addr`.
async fn me_at(app: &App, addr: SocketAddr, cookie: &str) -> Resp {
    app.send_at(addr, "GET", "/me", None, None, &[("Cookie", cookie)])
        .await
}

/// An agent token for `owner`'s vault `vault`, created at `addr`: its status.
async fn token_at(app: &App, addr: SocketAddr, owner: &str, vault: &str, name: &str) -> u16 {
    let body = json!({ "name": name, "role": "viewer", "vault_ids": [vault] }).to_string();
    app.send_at(addr, "POST", "/agent-tokens", Some(owner), Some(&body), &[])
        .await
        .status
}

/// The web session (R-3.8.17): signed up and in through the proxy, then used on each replica
/// directly; it makes a vault of its own. The `Cookie` header value.
async fn web_session(app: &App, replicas: [SocketAddr; 2]) -> String {
    let cookie = cookie_login(app, "web@example.com").await;
    for addr in replicas {
        let me = me_at(app, addr, &cookie).await.expect(200);
        assert_eq!(me.body["user"]["email"], "web@example.com");
    }
    let body = json!({ "name": "Web" });
    with_cookie(app, "POST", "/vaults", &cookie, Some(&body), true)
        .await
        .expect(201);
    cookie
}

/// A user's token creations, three at replica `a`, take the burst of 3: the next one at `b` is
/// refused when the buckets are shared (Postgres), let through when each process has its own
/// (SQLite). The user's device token and vault.
async fn take_the_burst(app: &App, a: SocketAddr, b: SocketAddr, shared: bool) -> (String, String) {
    let (_, limited) = app.user("limited@example.com").await;
    let own = app.vault(&limited, "Limited").await.to_string();
    for n in 0..3 {
        let status = token_at(app, a, &limited, &own, &format!("r{n}")).await;
        assert_eq!(status, 201);
    }
    let at_b = token_at(app, b, &limited, &own, "r3").await;
    assert_eq!(at_b, if shared { 429 } else { 201 });
    (limited, own)
}

/// Session `one` writes a task and undoes it at once: the write and its undo reach different
/// replicas, the undo reading the history the other wrote (R-3.13.2, R-3.13.9).
async fn write_and_undo(one: &Client, text: &str) {
    let made = ok(call(one, "create_task", json!({ "text": text })).await);
    let change = made["changes"][0]["change"].clone();
    assert!(change.is_string(), "{made}");
    let undone = ok(call(one, "undo", json!({ "changes": [change] })).await);
    assert_eq!(undone["skipped"], json!([]), "{undone}");
}

// docs/proposals/app-sync.md §3.18: two replicas behind a round-robin proxy, one restarted
// mid-run. R-3.8.17: the web session signs in on one replica and works on every one, and its
// logout holds on every one. R-3.13.9: an MCP session made on one replica is taken over by the
// other, and by the restarted one, with its claim instance (R-3.13.8), its stated model
// (R-3.3.112) and the history behind undo (R-3.13.2). R-3.8.10: on Postgres a limit counts
// every replica's requests and survives a restart; on SQLite each process has its own. R-2.7:
// isolation holds on both replicas.
pub async fn two_replicas_behind_a_proxy_lose_nothing(ctx: Ctx) {
    let mut app = ctx
        .app("[limits]\ntoken_create = { burst = 3, per_minute = 1 }")
        .await;
    let mut b = app.replica().await;
    let (a_addr, b_addr) = (app.addr, b.addr);
    let front = Front::start(vec![a_addr, b_addr]).await;
    // From here on every request of the fixtures goes through the proxy.
    app.addr = front.addr;
    let cookie = web_session(&app, [a_addr, b_addr]).await;
    // A synced team vault and an agent on it, through the proxy.
    let (vault, editor, token) = synced(&app, "editor").await;
    let tasks = "# Tasks\n- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n";
    app.write(&editor, &vault, "Tasks.md", tasks, None)
        .await
        .expect(201);
    // R-2.7 on both replicas: the web user is no member of the team vault.
    let team = format!("/vaults/{vault}");
    for addr in [a_addr, b_addr] {
        app.send_at(addr, "GET", &team, None, None, &[("Cookie", &cookie)])
            .await
            .expect_err(404, "not_found");
    }

    // Two MCP sessions of one token; each request of each goes to the next replica.
    let one = mcp_session(front.addr, &token).await;
    let two = mcp_session(front.addr, &token).await;
    ok(call(&one, "set_model", json!({ "model": "opus" })).await);
    let v = ok(call(&one, "claim_task", json!({ "id": "t-bugs" })).await);
    assert_eq!(v["claimed"], true, "{v}");
    still_holds(&one, 3).await;
    let instance = holder(&two).await;
    assert!(
        instance.as_str().is_some_and(|i| i.starts_with("mcp-")),
        "{instance}"
    );
    assert_eq!(
        holder(&two).await,
        instance,
        "one instance on both replicas"
    );
    write_and_undo(&one, "Before the restart").await;
    let shared = ctx.backend == Backend::Postgres;
    let (limited, own) = take_the_burst(&app, a_addr, b_addr, shared).await;

    // Replica B is taken out of rotation and stopped; A serves alone meanwhile.
    front.set(1, None);
    b.shut_down().await;
    drop(b);
    ok(call(&one, "create_task", json!({ "text": "While B is down" })).await);
    still_holds(&one, 2).await;
    me_at(&app, front.addr, &cookie).await.expect(200);

    // B starts again (a new process: nothing in its memory) and is back in rotation.
    let b = app.replica().await;
    front.set(1, Some(b.addr));
    let before = front.served(1);
    still_holds(&one, 3).await;
    assert_eq!(holder(&two).await, instance);
    assert_eq!(holder(&two).await, instance);
    write_and_undo(&one, "After the restart").await;
    ok(call(&one, "create_task", json!({ "text": "Kept" })).await);
    assert!(
        front.served(1) > before,
        "the restarted replica served requests"
    );
    me_at(&app, b.addr, &cookie).await.expect(200);
    // The restarted replica still counts the limit's requests from before (Postgres); a new
    // process starts with full buckets (SQLite).
    let after = token_at(&app, b.addr, &limited, &own, "r4").await;
    assert_eq!(after, if shared { 429 } else { 201 });

    // Sync through the proxy, read back from the restarted replica.
    app.write(&editor, &vault, "notes/b.md", "# B\n", None)
        .await
        .expect(201);
    let since = format!("/vaults/{vault}/changes?since=0");
    let changes = b.get(&since, &editor).await.expect(200);
    assert!(changes.text.contains("notes/b.md"), "{}", changes.text);

    // Every write of session one, on every replica, recorded the model stated once (R-3.3.112).
    let rows = rows_by_model(&one, &vault).await;
    let opus =
        |(agent, model, _): &(Value, Value, Value)| agent == "agent:claude" && model == "opus";
    assert!(rows.len() == 1 && rows.iter().all(opus), "{rows:?}");
    // A model stated again, on whichever replica serves it, holds for the session's later
    // writes on every replica: no replica's memory of the earlier one wins (R-3.3.112).
    let opus_changes = rows[0].2.clone();
    ok(call(&one, "set_model", json!({ "model": "sonnet" })).await);
    for text in ["Sonnet one", "Sonnet two"] {
        ok(call(&one, "create_task", json!({ "text": text })).await);
    }
    let mut rows = rows_by_model(&one, &vault).await;
    rows.sort_by_key(|(_, model, _)| model.to_string());
    let models: Vec<(&Value, &Value)> = rows.iter().map(|(_, m, n)| (m, n)).collect();
    assert_eq!(
        models,
        [
            (&json!("opus"), &opus_changes),
            (&json!("sonnet"), &json!(2))
        ],
        "{rows:?}"
    );
    let v = ok(call(&one, "release_task", json!({ "id": "t-bugs" })).await);
    assert_eq!(v["released"], true, "{v}");

    // A logout through the proxy ends the web session on every replica.
    let logout = [("Cookie", cookie.as_str()), WEB];
    app.send_with("POST", "/auth/logout", None, None, &logout)
        .await
        .expect(204);
    for addr in [a_addr, b.addr] {
        assert_eq!(me_at(&app, addr, &cookie).await.status, 401);
    }
    let _ = one.cancel().await;
    let _ = two.cancel().await;
}

// R-3.13.9: an MCP session is kept by the SHA-256 of its id only, taken over only while it is
// kept, forgotten when its client ends it, and pruned a week after its last use; a stated
// model goes with it. R-3.13.8: every replica derives claim instances with one key, made once.
pub async fn mcp_sessions_are_kept_hashed_and_pruned(ctx: Ctx) {
    let app = ctx.app("").await;
    let db = &app.db;
    let now = app.clock.now();
    let id = "5f0c4f6e-0d1b-4c39-9a51-3c9fbd8e8a77";
    let init = r#"{"protocolVersion":"2025-06-18"}"#;
    db.put_mcp_session(id, init, now).await.unwrap();
    let stored: Vec<(String, String)> = sqlx::query_as("SELECT id_hash, init FROM mcp_sessions")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_ne!(stored[0].0, id);
    assert!(!stored[0].0.contains(id));
    assert_eq!(stored[0].1, init);
    assert_eq!(db.take_mcp_session("another", now).await.unwrap(), None);
    db.set_session_model(id, "opus").await.unwrap();
    assert_eq!(db.session_model(id).await.unwrap().as_deref(), Some("opus"));
    // Taken over a day later: its keep starts again from then.
    let later = now + 24 * 60 * 60;
    assert_eq!(
        db.take_mcp_session(id, later).await.unwrap().as_deref(),
        Some(init)
    );
    assert_eq!(
        db.prune_mcp(later + MCP_SESSION_KEEP_SECS - 1)
            .await
            .unwrap(),
        0
    );
    let gone = later + MCP_SESSION_KEEP_SECS;
    assert_eq!(db.take_mcp_session(id, gone).await.unwrap(), None);
    assert_eq!(db.prune_mcp(gone).await.unwrap(), 1);
    assert_eq!(db.session_model(id).await.unwrap(), None);
    // Ended by its client.
    db.put_mcp_session(id, init, now).await.unwrap();
    db.delete_mcp_session(id).await.unwrap();
    assert_eq!(db.take_mcp_session(id, now).await.unwrap(), None);
    // One instance key, whoever asks first; a later offer changes nothing.
    let key = db.instance_key([7; 32]).await.unwrap();
    assert_eq!(key, [7; 32]);
    assert_eq!(db.instance_key([9; 32]).await.unwrap(), key);
}

/// A deterministic pseudo-random sequence (xorshift), so the comparison below is the same run
/// after run.
fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

// R-3.8.10: the shared buckets (Postgres) decide as a bucket in one process does, over a long
// run of requests at uneven intervals on a few keys; racing requests never take more than the
// burst; a replica whose clock is behind refills nothing; full buckets are pruned. On SQLite
// the limiter stays in process and nothing is shared.
pub async fn shared_rate_limits_decide_as_one_bucket(ctx: Ctx) {
    let app = ctx.app("").await;
    let limit = Limit {
        burst: 3,
        per_minute: 7,
    };
    let limiter = Limiter::new("test", limit, &app.db);
    if ctx.backend == Backend::Sqlite {
        assert!(matches!(limiter, Limiter::Local(_)));
        assert_eq!(limiter.prune().await.unwrap(), 0);
        return;
    }
    assert!(matches!(limiter, Limiter::Shared { .. }));
    let db = &app.db;
    let local = RateLimiter::new(limit);
    let t0 = std::time::Instant::now();
    let base: i64 = 1_800_000_000_000;
    let (mut seed, mut elapsed_ms) = (0x9e37_79b9_7f4a_7c15_u64, 0_u64);
    for step in 0..300 {
        elapsed_ms += xorshift(&mut seed) % 12_000;
        let key = ["ip:a", "ip:b", "email:c"][usize::try_from(xorshift(&mut seed) % 3).unwrap()];
        let expected = local.check(key, t0 + Duration::from_millis(elapsed_ms));
        let now = base + i64::try_from(elapsed_ms).unwrap();
        let got = db.take_rate_token("seq", key, limit, now).await.unwrap();
        assert_eq!(got.is_ok(), expected.is_ok(), "step {step}, key {key}");
        if let (Err(a), Err(b)) = (got, expected) {
            assert!(
                a.abs_diff(b) < Duration::from_millis(1),
                "step {step}: {a:?} {b:?}"
            );
        }
    }
    // Racing requests on one key: exactly the burst is taken.
    let racing = (0..20).map(|_| db.take_rate_token("race", "ip:x", limit, base));
    let taken = futures_util::future::join_all(racing)
        .await
        .into_iter()
        .filter(|r| matches!(r, Ok(Ok(()))))
        .count();
    assert_eq!(taken, 3);
    // A replica whose clock is an hour behind refills nothing and moves nothing back.
    let behind = base - 3_600_000;
    assert!(
        db.take_rate_token("race", "ip:x", limit, behind)
            .await
            .unwrap()
            .is_err()
    );
    let wait = db
        .take_rate_token("race", "ip:x", limit, base)
        .await
        .unwrap()
        .unwrap_err();
    assert!(
        wait > Duration::from_secs(8) && wait <= Duration::from_secs(9),
        "{wait:?}"
    );
    // Buckets untouched until they are full again are pruned; others stay.
    assert_eq!(db.prune_rate_limits("race", base - 1).await.unwrap(), 0);
    assert_eq!(db.prune_rate_limits("race", base + 1).await.unwrap(), 1);
    let rows: Vec<(String,)> = sqlx::query_as("SELECT key_hash FROM rate_limits")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert!(
        rows.iter().all(|(k,)| k.len() == 64 && !k.contains("ip:")),
        "{rows:?}"
    );
}

// R-3.13.9: the server copy's local files (history, caches) are shared byte for byte by every
// replica: appends of any bytes land whole, racing appends all land, reads from an offset read
// the rest, renames never overwrite, swaps only replace what was compared, the history versions
// stay under their bound (the newest kept), and a deleted vault takes its files along.
pub async fn local_files_are_shared_byte_exact(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Local").await;
    let db = &app.db;
    // Not UTF-8, with NULs: bytes stay bytes.
    let bytes: Vec<u8> = (0..=255_u8).chain([0, 0xc3, 0x28, 0xff, 0]).collect();
    db.local_append(&vault, "a", &bytes).await.unwrap();
    db.local_append(&vault, "a", &bytes).await.unwrap();
    let twice = [bytes.clone(), bytes.clone()].concat();
    assert_eq!(
        db.local_read(&vault, "a").await.unwrap(),
        Some(twice.clone())
    );
    assert_eq!(db.local_len(&vault, "a").await.unwrap(), Some(522));
    let tail = db.local_read_from(&vault, "a", 300).await.unwrap();
    assert_eq!(tail.as_deref(), Some(&twice[300..]));
    assert_eq!(
        db.local_read_from(&vault, "a", 999).await.unwrap(),
        Some(Vec::new())
    );
    assert_eq!(db.local_read_from(&vault, "none", 0).await.unwrap(), None);

    // Racing appends (as from several replicas) all land, each line whole.
    let lines: Vec<String> = (0..24).map(|i| format!("{{\"n\":{i}}}\n")).collect();
    let appends = lines
        .iter()
        .map(|l| db.local_append(&vault, "log", l.as_bytes()));
    for r in futures_util::future::join_all(appends).await {
        r.unwrap();
    }
    let log = String::from_utf8(db.local_read(&vault, "log").await.unwrap().unwrap()).unwrap();
    let mut got: Vec<&str> = log.split_inclusive('\n').collect();
    got.sort_unstable();
    let mut want: Vec<&str> = lines.iter().map(String::as_str).collect();
    want.sort_unstable();
    assert_eq!(got, want);

    // Renames never overwrite; swaps replace only what was compared.
    assert_eq!(
        db.local_rename(&vault, "a", "b").await.unwrap(),
        LocalRename::Done
    );
    assert_eq!(
        db.local_rename(&vault, "a", "b").await.unwrap(),
        LocalRename::NotFound
    );
    db.local_write(&vault, "c", b"c").await.unwrap();
    assert_eq!(
        db.local_rename(&vault, "b", "c").await.unwrap(),
        LocalRename::Exists
    );
    assert!(!db.local_swap(&vault, "c", None, Some(b"x")).await.unwrap());
    assert!(
        !db.local_swap(&vault, "c", Some(b"other"), Some(b"x"))
            .await
            .unwrap()
    );
    assert!(
        db.local_swap(&vault, "c", Some(b"c"), Some(b"x"))
            .await
            .unwrap()
    );
    assert!(!db.local_swap(&vault, "c", Some(b"c"), None).await.unwrap());
    assert!(db.local_swap(&vault, "c", Some(b"x"), None).await.unwrap());
    assert!(db.local_swap(&vault, "c", None, None).await.unwrap());
    assert!(db.local_swap(&vault, "d", None, Some(b"d")).await.unwrap());
    assert!(db.local_remove(&vault, "d").await.unwrap());
    assert!(!db.local_remove(&vault, "d").await.unwrap());

    // The bound drops the oldest first, never the newest.
    for i in 1..=5 {
        db.local_write(&vault, &format!("p/{i}"), &[0; 10])
            .await
            .unwrap();
    }
    db.local_write(&vault, "q", &[0; 100]).await.unwrap();
    assert_eq!(db.local_bound(&vault, "p/", 50).await.unwrap(), 0);
    assert_eq!(db.local_bound(&vault, "p/", 25).await.unwrap(), 3);
    for i in 1..=5 {
        let kept = db
            .local_len(&vault, &format!("p/{i}"))
            .await
            .unwrap()
            .is_some();
        assert_eq!(kept, i > 3, "p/{i}");
    }
    db.local_write(&vault, "p/6", &[0; 100]).await.unwrap();
    assert_eq!(db.local_bound(&vault, "p/", 25).await.unwrap(), 2);
    assert_eq!(db.local_len(&vault, "p/6").await.unwrap(), Some(100));
    assert_eq!(
        db.local_len(&vault, "q").await.unwrap(),
        Some(100),
        "outside the folder"
    );

    // A vault's record goes at the end of its purge (R-3.8.12), and its local files with it.
    sqlx::query("DELETE FROM vaults WHERE id = $1")
        .bind(vault.as_str())
        .execute(db.pool())
        .await
        .unwrap();
    let (left,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM vault_local_files")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(left, 0);
}

// R-3.13.9: the vault's write lock holds across replicas (Postgres): a writer on one replica
// waits until the other's is done, so history is never compacted under another's append.
pub async fn the_vault_write_lock_holds_across_replicas(ctx: Ctx) {
    use allmend_server::mcp::fs::{Mirror, StoreFs};
    use vault_core::vault::Fs as _;
    let app = ctx.app("").await;
    let replica = app.replica().await;
    let (vault, _, _, agent) = super::mcp::synced(&app, "editor").await;
    let fs = |on: &App| {
        Arc::new(StoreFs::new(
            Arc::new(Mirror::new(vault.clone())),
            on.state.clone(),
            agent.id.clone(),
        ))
    };
    let (one, two) = (fs(&app), fs(&replica));
    let events = Arc::new(Mutex::new(Vec::new()));
    let (inside, entered) = std::sync::mpsc::channel();
    let first = {
        let events = Arc::clone(&events);
        tokio::task::spawn_blocking(move || {
            one.with_lock(&mut || {
                events.lock().unwrap().push("one in");
                inside.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(300));
                events.lock().unwrap().push("one out");
                Ok(())
            })
        })
    };
    let second = {
        let events = Arc::clone(&events);
        tokio::task::spawn_blocking(move || {
            entered.recv().unwrap();
            two.with_lock(&mut || {
                events.lock().unwrap().push("two in");
                Ok(())
            })
        })
    };
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    let order = events.lock().unwrap().clone();
    if ctx.backend == Backend::Postgres {
        assert_eq!(order, ["one in", "one out", "two in"]);
    } else {
        // SQLite: one process serves, whose own lock is all there is; these two mirrors are two
        // processes' worth, so they do not exclude each other.
        assert_eq!(order.len(), 3);
    }
}
