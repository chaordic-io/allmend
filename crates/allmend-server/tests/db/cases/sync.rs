// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sync API on a real `SeaweedFS` (docs/SPEC.md 3.9).

use std::sync::Arc;
use std::time::Duration;

use allmend_server::ids::VaultId;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use crate::support::{App, Ctx, logs, put, sha};
use test_support::Proxy;

/// An app whose team vault holds `a.md`: (app, vault, editor, viewer).
async fn with_one_file(ctx: &Ctx) -> (App, VaultId, String, String) {
    let app = ctx.app("").await;
    let (_, vault, editor, viewer) = team(&app).await;
    app.write(&editor, &vault, "a.md", "a", None)
        .await
        .expect(201);
    (app, vault, editor, viewer)
}

/// An owner with a vault, and an editor and a viewer in it.
async fn team(app: &App) -> (String, VaultId, String, String) {
    app.team().await
}

/// The pull side of `push_and_pull`: after four revisions by `me`.
async fn check_pull(app: &App, vault: &VaultId, viewer: &str, me: &str) {
    let (vault, viewer) = (vault, viewer);
    // Pull: the changes with their actor and device, the head, the manifest, the blobs.
    let pulled = app
        .get(&format!("/vaults/{vault}/changes?since=0"), viewer)
        .await
        .expect(200);
    assert_eq!(pulled.body["head"], 4);
    let changes = pulled.body["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 4);
    assert_eq!(changes[0]["rev"], 1);
    assert_eq!(changes[0]["parent"], 0);
    assert_eq!(changes[0]["actor"], format!("user:{me}"));
    assert!(changes[0]["device"].is_string(), "{}", changes[0]);
    assert_eq!(changes[0]["ops"][0]["path"], "notes/a.md");
    let page = app
        .get(&format!("/vaults/{vault}/changes?since=1&limit=2"), viewer)
        .await
        .expect(200);
    let revs: Vec<_> = page.body["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["rev"].clone())
        .collect();
    assert_eq!(revs, [json!(2), json!(3)]);
    let none = app
        .get(&format!("/vaults/{vault}/changes?since=9"), viewer)
        .await
        .expect(200);
    assert_eq!(none.body["changes"], json!([]));
    for bad in [
        "limit=0",
        "limit=1001",
        "since=1000000000000",
        "since=x",
        "other=1",
    ] {
        let r = app
            .get(&format!("/vaults/{vault}/changes?{bad}"), viewer)
            .await;
        assert!(r.status == 422 || r.status == 400, "{bad}: {}", r.status);
    }
    let manifest = app
        .get(&format!("/vaults/{vault}/manifest"), viewer)
        .await
        .expect(200);
    assert_eq!(
        manifest.body,
        json!({ "rev": 4, "files": { "notes/c.md": sha("hello again") } })
    );
    let at_one = app
        .get(&format!("/vaults/{vault}/manifest?rev=1"), viewer)
        .await
        .expect(200);
    assert_eq!(at_one.body["files"], json!({ "notes/a.md": sha("hello") }));
    app.get(&format!("/vaults/{vault}/manifest?rev=99"), viewer)
        .await
        .expect_err(404, "not_found");
    let blob = app
        .send(
            "GET",
            &format!("/vaults/{vault}/blobs/{}", sha("hello again")),
            Some(viewer),
            None,
        )
        .await;
    assert_eq!(blob.status, 200);
    assert_eq!(
        blob.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(
        blob.header("etag"),
        Some(format!("\"{}\"", sha("hello again")).as_str())
    );
    assert_eq!(blob.header("content-length"), Some("11"));
    assert_eq!(blob.text, "hello again");
    app.get(&format!("/vaults/{vault}/blobs/{}", sha("never")), viewer)
        .await
        .expect_err(404, "not_found");
}

// R-3.9.2 R-3.9.3 R-3.9.4 R-3.9.8 R-3.9.10
pub async fn push_and_pull(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, viewer) = team(&app).await;
    let me = app.get("/me", &editor).await.body["user"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &viewer)
            .await
            .expect(200)
            .body["rev"],
        0
    );
    // Blobs first: the missing ones are named, uploading is idempotent.
    let missing = app
        .post(
            &format!("/vaults/{vault}/blobs/missing"),
            Some(&editor),
            json!({ "hashes": [sha("hello"), sha("other")] }),
        )
        .await
        .expect(200);
    assert_eq!(missing.body["missing"], json!([sha("hello"), sha("other")]));
    app.upload(&editor, &vault, "hello").await;
    app.upload(&editor, &vault, "hello").await;
    let missing = app
        .post(
            &format!("/vaults/{vault}/blobs/missing"),
            Some(&editor),
            json!({ "hashes": [sha("hello"), sha("other")] }),
        )
        .await;
    assert_eq!(missing.body["missing"], json!([sha("other")]));
    // A push commits the next revision.
    let r = app
        .push(&editor, &vault, json!([put("notes/a.md", "hello", None)]))
        .await
        .expect(201);
    assert_eq!(r.body["rev"], 1);
    app.write(&editor, &vault, "notes/a.md", "hello again", Some("hello"))
        .await
        .expect(201);
    app.upload(&owner, &vault, "b").await;
    let r = app
        .push(&owner, &vault, json!([put("b.md", "b", None), { "op": "rename", "from": "notes/a.md", "to": "notes/c.md", "base_hash": sha("hello again") }]))
        .await
        .expect(201);
    assert_eq!(r.body["rev"], 3);
    app.push(
        &owner,
        &vault,
        json!([{ "op": "delete", "path": "b.md", "base_hash": sha("b") }]),
    )
    .await
    .expect(201);
    check_pull(&app, &vault, &viewer, &me).await;
    // R-3.9.2: a blob of many chunks streams through whole.
    let big: String = "abcdefghijklmnopqrstuvwxyz".repeat(12_000);
    let big_hash = app.upload(&owner, &vault, &big).await;
    let streamed = app
        .send(
            "GET",
            &format!("/vaults/{vault}/blobs/{big_hash}"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(streamed.status, 200);
    assert!(streamed.text == big, "the streamed blob is its content");
    // The empty change is refused like an oversized one: 422 on `ops` (R-3.9.3; this was 400
    // `invalid_body` before docs/decisions/2026-11-27-push-op-count-refusal.md).
    let r = app
        .push(&editor, &vault, json!([]))
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(r.body["field"], "ops");
}

// R-3.9.8: an agent token writes as `agent:<name>`; a viewer token only reads.
pub async fn agent_tokens_sync_with_their_role(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, _, _) = team(&app).await;
    let writer = app
        .agent_token(&owner, "claude-laptop", "editor", &[&vault])
        .await
        .expect(201);
    let writer = writer.body["token"].as_str().unwrap().to_owned();
    let reader = app
        .agent_token(&owner, "reader", "viewer", &[&vault])
        .await
        .expect(201);
    let reader = reader.body["token"].as_str().unwrap().to_owned();
    app.write(&writer, &vault, "agent.md", "from an agent", None)
        .await
        .expect(201);
    let changes = app
        .get(&format!("/vaults/{vault}/changes"), &reader)
        .await
        .expect(200);
    assert_eq!(changes.body["changes"][0]["actor"], "agent:claude-laptop");
    assert_eq!(changes.body["changes"][0]["device"], Value::Null);
    let r = app
        .send_with(
            "PUT",
            &format!("/vaults/{vault}/blobs/{}", sha("x")),
            Some(&reader),
            Some("x"),
            &[("Content-Type", "application/octet-stream")],
        )
        .await;
    r.expect_err(403, "forbidden");
    app.push(&reader, &vault, json!([put("x.md", "x", None)]))
        .await
        .expect_err(403, "forbidden");
    app.get(
        &format!("/vaults/{vault}/blobs/{}", sha("from an agent")),
        &reader,
    )
    .await
    .expect(200);
}

// R-3.9.8 R-2.1 R-2.2: viewers read, editors write, outsiders find nothing, tokens are needed.
pub async fn sync_permissions(ctx: Ctx) {
    let (app, vault, editor, viewer) = with_one_file(&ctx).await;
    let (_, stranger) = app.user("stranger@example.com").await;
    let blob = format!("/vaults/{vault}/blobs/{}", sha("a"));
    let octet = [("Content-Type", "application/octet-stream")];
    // Viewers: read yes, write no.
    for path in [
        format!("/vaults/{vault}/head"),
        format!("/vaults/{vault}/changes"),
        format!("/vaults/{vault}/manifest"),
        blob.clone(),
    ] {
        app.get(&path, &viewer).await.expect(200);
        app.get(&path, &stranger).await.expect_err(404, "not_found");
        app.send("GET", &path, None, None)
            .await
            .expect_err(401, "unauthenticated");
    }
    app.send_with("PUT", &blob, Some(&viewer), Some("a"), &octet)
        .await
        .expect_err(403, "forbidden");
    app.push(&viewer, &vault, json!([put("v.md", "a", Some("a"))]))
        .await
        .expect_err(403, "forbidden");
    app.post(
        &format!("/vaults/{vault}/blobs/missing"),
        Some(&viewer),
        json!({ "hashes": [] }),
    )
    .await
    .expect_err(403, "forbidden");
    // Outsiders: not found, for writes too.
    app.send_with("PUT", &blob, Some(&stranger), Some("a"), &octet)
        .await
        .expect_err(404, "not_found");
    app.push(&stranger, &vault, json!([put("s.md", "a", None)]))
        .await
        .expect_err(404, "not_found");
    // Invite tokens and malformed tokens are no callers.
    app.get(
        &format!("/vaults/{vault}/head"),
        &format!("vlt_inv_{}", "a".repeat(64)),
    )
    .await
    .expect_err(401, "unauthenticated");
    app.get(&format!("/vaults/{vault}/head"), "garbage")
        .await
        .expect_err(401, "unauthenticated");
    app.get(
        &format!("/vaults/{vault}/head"),
        &format!("vlt_agt_{}", "a".repeat(64)),
    )
    .await
    .expect_err(401, "unauthenticated");
    app.get("/vaults/not-an-id/head", &editor)
        .await
        .expect_err(404, "not_found");
}

// R-3.9.2: blob uploads are checked.
pub async fn blob_uploads_are_checked(ctx: Ctx) {
    let app = ctx.app("[sync]\nmax_blob_bytes = 1024").await;
    let (_, vault, editor, _) = team(&app).await;
    let octet = [("Content-Type", "application/octet-stream")];
    let wrong = app
        .send_with(
            "PUT",
            &format!("/vaults/{vault}/blobs/{}", sha("a")),
            Some(&editor),
            Some("b"),
            &octet,
        )
        .await;
    wrong.expect_err(422, "blob_hash_mismatch");
    let bad = app
        .send_with(
            "PUT",
            &format!("/vaults/{vault}/blobs/xyz"),
            Some(&editor),
            Some("b"),
            &octet,
        )
        .await;
    assert_eq!(
        bad.expect_err(422, "validation_failed").body["field"],
        "hash"
    );
    let big = "x".repeat(2000);
    let r = app
        .send_with(
            "PUT",
            &format!("/vaults/{vault}/blobs/{}", sha(&big)),
            Some(&editor),
            Some(&big),
            &octet,
        )
        .await;
    r.expect_err(413, "payload_too_large");
    let many: Vec<String> = (0..1001).map(|i| sha(&i.to_string())).collect();
    app.post(
        &format!("/vaults/{vault}/blobs/missing"),
        Some(&editor),
        json!({ "hashes": many }),
    )
    .await
    .expect_err(422, "validation_failed");
    app.post(
        &format!("/vaults/{vault}/blobs/missing"),
        Some(&editor),
        json!({ "hashes": ["nope"] }),
    )
    .await
    .expect_err(422, "validation_failed");
    // A push that writes a blob nobody uploaded names it and commits nothing.
    let r = app
        .push(
            &editor,
            &vault,
            json!([put("a.md", "never uploaded", None)]),
        )
        .await
        .expect_err(422, "blobs_missing");
    assert_eq!(r.body["missing"], json!([sha("never uploaded")]));
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &editor)
            .await
            .body["rev"],
        0
    );
    let ops: Vec<Value> = (0..1001)
        .map(|i| put(&format!("{i}.md"), "x", None))
        .collect();
    let r = app
        .push(&editor, &vault, Value::Array(ops))
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(r.body["field"], "ops");
    assert_eq!(r.body["detail"], "1 to 1000 ops");
    // A push stays strict: an op field the server does not know is refused, though clients
    // read such fields leniently in changes they pull (decision
    // 2026-11-27-sync-ops-tolerate-unknown-fields-when-read-pushes-stay-stric).
    let mut op = put("a.md", "x", None);
    op["mode"] = json!("0644");
    app.push(&editor, &vault, json!([op]))
        .await
        .expect_err(400, "invalid_body");
    // Other JSON bodies stay small.
    let long = "x".repeat(70 * 1024);
    app.post(
        &format!("/vaults/{vault}/invites"),
        Some(&editor),
        json!({ "email": long, "role": "viewer" }),
    )
    .await
    .expect_err(413, "payload_too_large");
}

// R-3.9.3: per-file compare-and-swap; all ops or none.
pub async fn conflicting_pushes_are_refused_with_their_paths(ctx: Ctx) {
    let app = ctx.app("").await;
    let (owner, vault, editor, _) = team(&app).await;
    app.write(&owner, &vault, "shared.md", "v1", None)
        .await
        .expect(201);
    app.write(&owner, &vault, "other.md", "o1", None)
        .await
        .expect(201);
    // Both clients base their edit on v1; the first wins.
    app.write(&owner, &vault, "shared.md", "owner's edit", Some("v1"))
        .await
        .expect(201);
    app.upload(&editor, &vault, "editor's edit").await;
    app.upload(&editor, &vault, "o2").await;
    let r = app
        .push(
            &editor,
            &vault,
            json!([
                put("other.md", "o2", Some("o1")),
                put("shared.md", "editor's edit", Some("v1"))
            ]),
        )
        .await
        .expect_err(409, "cas_conflict");
    assert_eq!(
        r.body["conflicts"],
        json!([{ "path": "shared.md", "expected": sha("v1"), "found": sha("owner's edit") }])
    );
    // Nothing of the refused change was committed, not even its good op.
    let head = app
        .get(&format!("/vaults/{vault}/manifest"), &editor)
        .await
        .expect(200);
    assert_eq!(head.body["rev"], 3);
    assert_eq!(head.body["files"]["other.md"], sha("o1"));
    // A new file that exists, a delete or rename with the wrong base: conflicts too.
    app.push(&editor, &vault, json!([put("other.md", "o2", None)]))
        .await
        .expect_err(409, "cas_conflict");
    app.push(
        &editor,
        &vault,
        json!([{ "op": "delete", "path": "gone.md", "base_hash": sha("x") }]),
    )
    .await
    .expect_err(409, "cas_conflict");
    app.push(
        &editor,
        &vault,
        json!([{ "op": "rename", "from": "other.md", "to": "shared.md", "base_hash": sha("o1") }]),
    )
    .await
    .expect_err(409, "cas_conflict");
    // Touching another file goes through.
    app.push(&editor, &vault, json!([put("other.md", "o2", Some("o1"))]))
        .await
        .expect(201);
}

// R-3.9.5: created paths follow the vault-format rules.
pub async fn created_paths_follow_the_format_rules(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, vault, editor, _) = team(&app).await;
    app.upload(&editor, &vault, "x").await;
    app.push(&editor, &vault, json!([put("../escape.md", "x", None)]))
        .await
        .expect_err(400, "invalid_body");
    let r = app
        .push(&editor, &vault, json!([put("cafe\u{301}.md", "x", None)]))
        .await
        .expect_err(422, "invalid_path");
    assert_eq!(r.body["path"], "cafe\u{301}.md");
    app.push(&editor, &vault, json!([put("Readme.md", "x", None)]))
        .await
        .expect(201);
    let r = app
        .push(&editor, &vault, json!([put("README.md", "x", None)]))
        .await
        .expect_err(422, "invalid_path");
    assert!(r.body["detail"].as_str().unwrap().contains("letter case"));
}

// R-3.9.4: two replicas (two app states on one store and database) pushing at once leave a
// gap-free log in which every acknowledged push is present.
pub async fn replicas_push_concurrently_without_gaps(ctx: Ctx) {
    let one = Arc::new(ctx.app("").await);
    let two = Arc::new(one.replica().await);
    let (_, vault, editor, _) = team(&one).await;
    let mut tasks = Vec::new();
    for i in 0..16 {
        let app = Arc::clone(if i % 2 == 0 { &one } else { &two });
        let (editor, vault) = (editor.clone(), vault.clone());
        tasks.push(tokio::spawn(async move {
            let path = format!("file-{i}.md");
            let r = app
                .write(&editor, &vault, &path, &format!("content {i}"), None)
                .await;
            (path, r.status, r.body["rev"].as_u64())
        }));
    }
    let mut acked = Vec::new();
    for t in tasks {
        let (path, status, rev) = t.await.unwrap();
        assert_eq!(status, 201, "{path}");
        acked.push((rev.unwrap(), path));
    }
    acked.sort();
    let revs: Vec<u64> = acked.iter().map(|(r, _)| *r).collect();
    assert_eq!(
        revs,
        (1..=16).collect::<Vec<_>>(),
        "every push got its own revision"
    );
    let log = one
        .get(
            &format!("/vaults/{vault}/changes?since=0&limit=1000"),
            &editor,
        )
        .await
        .expect(200);
    let log = log.body["changes"].as_array().unwrap().clone();
    assert_eq!(log.len(), 16);
    for ((rev, path), change) in acked.iter().zip(&log) {
        assert_eq!(change["rev"], *rev);
        assert_eq!(
            change["ops"][0]["path"],
            path.as_str(),
            "the acknowledged change is the one in the log"
        );
    }
    // Same-file contention across replicas: one wins, the other is refused against the real head
    // (its cache is stale, so it re-reads the store before refusing).
    one.upload(&editor, &vault, "left").await;
    one.upload(&editor, &vault, "right").await;
    let a = one
        .push(
            &editor,
            &vault,
            json!([put("file-0.md", "left", Some("content 0"))]),
        )
        .await;
    let b = two
        .push(
            &editor,
            &vault,
            json!([put("file-0.md", "right", Some("content 0"))]),
        )
        .await;
    assert_eq!((a.status, b.status), (201, 409), "{} {}", a.body, b.body);
    // A push through the stale replica based on the new content succeeds.
    two.push(
        &editor,
        &vault,
        json!([put("file-0.md", "right", Some("left"))]),
    )
    .await
    .expect(201);
    // The head cache equals the store.
    let store = one
        .get(&format!("/vaults/{vault}/manifest"), &editor)
        .await
        .expect(200);
    let cached = two
        .state
        .sync()
        .cached_head(&vault)
        .await
        .expect("a cached head");
    assert_eq!(store.body["rev"], cached.rev.get());
    assert_eq!(
        store.body["files"],
        serde_json::to_value(&cached.manifest).unwrap()
    );
}

// R-3.9.1 R-3.9.4: a failing store leaves no half-made vault and no half-made revision; an
// acknowledged push is in the log.
pub async fn a_failing_store_leaves_nothing_half_done(ctx: Ctx) {
    let fault = Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (_, token) = app.user("me@example.com").await;
    fault.set_failing(true);
    app.post("/vaults", Some(&token), json!({ "name": "Doomed" }))
        .await
        .expect_err(503, "store_unavailable");
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(
        app.get("/vaults", &token).await.body["vaults"],
        json!([]),
        "no account record without the store vault"
    );
    fault.set_failing(false);
    let vault = app.vault(&token, "Home").await;
    app.upload(&token, &vault, "draft").await;
    // The store fails between the blob upload and the commit: no revision, an error once.
    fault.set_failing(true);
    app.push(&token, &vault, json!([put("draft.md", "draft", None)]))
        .await
        .expect_err(503, "store_unavailable");
    assert_eq!(logs::take(&ctx.prefix).len(), 1);
    fault.set_failing(false);
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &token).await.body["rev"],
        0,
        "the uploaded blob is no revision"
    );
    let r = app
        .push(&token, &vault, json!([put("draft.md", "draft", None)]))
        .await
        .expect(201);
    assert_eq!(r.body["rev"], 1);
    let log = app
        .get(&format!("/vaults/{vault}/changes"), &token)
        .await
        .expect(200);
    assert_eq!(log.body["changes"].as_array().unwrap().len(), 1);
}

// R-3.9.12: blobs and changes reach only the path's vault, whatever hash is guessed.
pub async fn sync_never_crosses_vaults(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, alice) = app.user("alice@example.com").await;
    let (_, bob) = app.user("bob@example.com").await;
    let a = app.vault(&alice, "A").await;
    let b = app.vault(&bob, "B").await;
    app.write(&bob, &b, "secret.md", "bob's secret", None)
        .await
        .expect(201);
    let secret = sha("bob's secret");
    // Alice guesses the hash in her own vault, and through Bob's.
    app.get(&format!("/vaults/{a}/blobs/{secret}"), &alice)
        .await
        .expect_err(404, "not_found");
    app.get(&format!("/vaults/{b}/blobs/{secret}"), &alice)
        .await
        .expect_err(404, "not_found");
    app.get(&format!("/vaults/{b}/changes"), &alice)
        .await
        .expect_err(404, "not_found");
    app.get(&format!("/vaults/{b}/manifest"), &alice)
        .await
        .expect_err(404, "not_found");
    let missing = app
        .post(
            &format!("/vaults/{a}/blobs/missing"),
            Some(&alice),
            json!({ "hashes": [secret] }),
        )
        .await;
    assert_eq!(
        missing.body["missing"],
        json!([secret]),
        "B's blobs are not A's"
    );
    // A change in A cannot refer to B's blob.
    app.push(&alice, &a, json!([put("stolen.md", "bob's secret", None)]))
        .await
        .expect_err(422, "blobs_missing");
    // An agent token scoped to A reaches nothing in B.
    let agent = app
        .agent_token(&alice, "bot", "editor", &[&a])
        .await
        .expect(201);
    let agent = agent.body["token"].as_str().unwrap().to_owned();
    app.get(&format!("/vaults/{b}/blobs/{secret}"), &agent)
        .await
        .expect_err(404, "not_found");
    app.push(&agent, &b, json!([put("x.md", "bob's secret", None)]))
        .await
        .expect_err(404, "not_found");
    let events = app
        .send("GET", &format!("/vaults/{b}/events"), Some(&agent), None)
        .await;
    events.expect_err(404, "not_found");
    assert_eq!(
        app.get(&format!("/vaults/{b}/head"), &bob).await.body["rev"],
        1
    );
}

/// Opens `/vaults/{vault}/events` as `token` and checks it is accepted.
async fn open_events(
    app: &App,
    vault: &VaultId,
    token: &str,
) -> tokio::io::Lines<BufReader<tokio::net::TcpStream>> {
    open_events_at(app, app.addr, &format!("/vaults/{vault}/events"), token).await
}

/// Opens the event stream at `path` (with its query) on `addr` as `token` (a bearer token, or
/// a `Cookie` header's value), and checks it is accepted.
pub(super) async fn open_events_at(
    app: &App,
    addr: std::net::SocketAddr,
    path: &str,
    token: &str,
) -> tokio::io::Lines<BufReader<tokio::net::TcpStream>> {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    // The case's trace-id prefix, as every request of the case has it, so the stream's log
    // lines are the case's own.
    let trace = format!(
        "{}{}",
        app.prefix,
        &allmend_server::telemetry::TraceId::random().as_str()[8..]
    );
    let auth = if token.starts_with("allmend_session=") {
        format!("Cookie: {token}")
    } else {
        format!("Authorization: Bearer {token}")
    };
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: t\r\ntraceparent: 00-{trace}-00f067aa0ba902b7-01\r\n{auth}\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    let status = lines.next_line().await.unwrap().unwrap();
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    lines
}

pub(super) async fn read_event(
    lines: &mut tokio::io::Lines<BufReader<tokio::net::TcpStream>>,
) -> (String, String) {
    let mut event = String::new();
    loop {
        let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
            .await
            .expect("an event in time")
            .unwrap()
            .unwrap();
        if let Some(e) = line.strip_prefix("event: ") {
            e.clone_into(&mut event);
        } else if let Some(d) = line.strip_prefix("data: ") {
            return (event, d.to_owned());
        }
    }
}

// R-3.9.7: clients hear of every revision.
pub async fn events_announce_new_revisions(ctx: Ctx) {
    let (app, vault, editor, viewer) = with_one_file(&ctx).await;
    let mut lines = open_events(&app, &vault, &viewer).await;
    assert_eq!(
        read_event(&mut lines).await,
        ("head".to_owned(), "{\"rev\":1}".to_owned())
    );
    app.write(&editor, &vault, "b.md", "b", None)
        .await
        .expect(201);
    assert_eq!(
        read_event(&mut lines).await,
        ("rev".to_owned(), "{\"rev\":2}".to_owned())
    );
    app.write(&editor, &vault, "c.md", "c", None)
        .await
        .expect(201);
    assert_eq!(
        read_event(&mut lines).await,
        ("rev".to_owned(), "{\"rev\":3}".to_owned())
    );
}

/// Whether the event stream ends within `secs` seconds (reading whatever it still sends): the
/// connection closes, or the chunked body ends (its last chunk, `0`) on a connection kept alive.
pub(super) async fn ends_within(
    lines: &mut tokio::io::Lines<BufReader<tokio::net::TcpStream>>,
    secs: u64,
) -> bool {
    tokio::time::timeout(Duration::from_secs(secs), async {
        while let Ok(Some(line)) = lines.next_line().await {
            if line == "0" {
                return;
            }
        }
    })
    .await
    .is_ok()
}

// R-3.9.7: an open event stream re-checks its caller's access and ends once it is gone: a removed
// member, a revoked agent token, a device logged out. A caller who keeps access keeps hearing.
pub async fn event_streams_end_once_access_is_lost(ctx: Ctx) {
    let app = ctx.app("[sync]\nevents_recheck_secs = 1").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let (viewer_id, viewer) = app.member(&owner, &vault, "vi@example.com", "viewer").await;
    let (_, editor) = app.member(&owner, &vault, "ed@example.com", "editor").await;
    let (_, editor_laptop) = app.user_token_for("ed@example.com").await;
    let agent = app
        .agent_token(&editor, "bot", "viewer", &[&vault])
        .await
        .expect(201);
    let agent_secret = agent.body["token"].as_str().unwrap().to_owned();
    let agent_id = agent.body["agent_token"]["id"].as_str().unwrap().to_owned();
    let mut streams = Vec::new();
    for token in [&viewer, &agent_secret, &editor_laptop, &editor] {
        let mut lines = open_events(&app, &vault, token).await;
        assert_eq!(read_event(&mut lines).await.0, "head");
        streams.push(lines);
    }
    app.delete(&format!("/vaults/{vault}/members/{viewer_id}"), &owner)
        .await
        .expect(204);
    app.delete(&format!("/agent-tokens/{agent_id}"), &editor)
        .await
        .expect(204);
    app.post("/auth/logout", Some(&editor_laptop), json!({}))
        .await
        .expect(204);
    let mut kept = streams.pop().unwrap();
    for (n, lines) in streams.iter_mut().enumerate() {
        assert!(ends_within(lines, 10).await, "stream {n} ended");
    }
    // The editor's own stream outlived several re-checks and still hears revisions.
    app.write(&editor, &vault, "b.md", "b", None)
        .await
        .expect(201);
    assert_eq!(read_event(&mut kept).await.0, "rev");
}

// R-3.9.7, E9: when the re-check can't reach the account database, the stream ends (access is
// not confirmed; the client reconnects and is checked afresh), with one error log, which carries
// the stream request's trace id. Before the fix the re-check logged outside the request's span,
// without a trace id, so this test also took the line of its twin on the other database and
// failed now and then with two.
pub async fn an_event_stream_ends_when_its_recheck_fails(ctx: Ctx) {
    let app = ctx.app("[sync]\nevents_recheck_secs = 1").await;
    let (_, owner) = app.user("owner@example.com").await;
    let vault = app.vault(&owner, "Team").await;
    let mut lines = open_events(&app, &vault, &owner).await;
    assert_eq!(read_event(&mut lines).await.0, "head");
    // The request's server span ends when the handler returns, while the stream is still open
    // (review vaultd-http#1): it never lasts as long as the connection.
    let ours = |s: &opentelemetry_sdk::trace::SpanData, name: &str| {
        s.name == name && format!("{:032x}", s.span_context.trace_id()).starts_with(&ctx.prefix)
    };
    let exported = |name: &'static str| async move {
        for _ in 0..100 {
            if crate::support::logs::spans().iter().any(|s| ours(s, name)) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    };
    assert!(
        exported("GET /vaults/{vault_id}/events").await,
        "the events request's span stayed open with its stream"
    );
    app.db.close().await;
    assert!(ends_within(&mut lines, 10).await, "the stream ended");
    // Each re-check is a short span of its own in the request's trace.
    assert!(
        exported("events_recheck").await,
        "a re-check span was exported"
    );
    let errors = crate::support::logs::take_where(|c| {
        c.trace_id
            .as_deref()
            .is_some_and(|t| t.starts_with(&ctx.prefix))
            && c.text.contains("event stream: access re-check failed")
    });
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

// R-3.9.7: on shutdown an open event stream ends, so the drain does not wait on it.
pub async fn event_streams_end_on_shutdown(ctx: Ctx) {
    let (mut app, vault, _editor, viewer) = with_one_file(&ctx).await;
    let mut lines = open_events(&app, &vault, &viewer).await;
    assert_eq!(read_event(&mut lines).await.0, "head");
    app.shut_down().await;
    let end = tokio::time::timeout(Duration::from_secs(10), async {
        while let Ok(Some(_)) = lines.next_line().await {}
    })
    .await;
    assert!(end.is_ok(), "the stream reached its end");
}

// R-3.9.6 R-3.9.11: snapshots at every Nth revision; `verify` finds a sound vault sound.
pub async fn snapshots_and_verify(ctx: Ctx) {
    let app = ctx.app("[sync]\nsnapshot_every = 2").await;
    let (_, vault, editor, _) = team(&app).await;
    let mut base: Option<String> = None;
    for i in 0..5 {
        let content = format!("v{i}");
        app.write(&editor, &vault, "a.md", &content, base.as_deref())
            .await
            .expect(201);
        base = Some(content);
    }
    let report = app
        .state
        .sync()
        .verify(
            &vault,
            jiff::Timestamp::now(),
            jiff::SignedDuration::from_hours(30 * 24),
        )
        .await
        .unwrap();
    assert_eq!(report.head, 5);
    assert_eq!(report.files, 1);
    assert_eq!(report.blobs_checked, 5);
    assert_eq!(report.problems, Vec::<String>::new());
    // The manifest at a snapshotted revision and after it replays the same.
    let at_four = app
        .get(&format!("/vaults/{vault}/manifest?rev=4"), &editor)
        .await
        .expect(200);
    assert_eq!(at_four.body["files"]["a.md"], sha("v3"));
    assert!(
        app.state
            .sync()
            .verify(
                &VaultId::random(),
                jiff::Timestamp::now(),
                jiff::SignedDuration::from_hours(30 * 24)
            )
            .await
            .is_err(),
        "an unknown vault does not verify"
    );
}

// E9: a GC pass while the store is down logs one error, not one per vault.
pub async fn a_gc_pass_during_a_store_outage_logs_once(ctx: Ctx) {
    let fault = Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (_, token) = app.user("me@example.com").await;
    for name in ["A", "B", "C"] {
        app.vault(&token, name).await;
    }
    fault.set_failing(true);
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    // A GC pass has its own trace id, not the test's: its errors are told apart by this app's
    // vaults (the only ones behind this failing proxy).
    let names: Vec<String> = app.get("/vaults", &token).await.body["vaults"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap().to_owned())
        .collect();
    let mine = |c: &logs::Captured| names.iter().any(|id| c.text.contains(id.as_str()));
    let errors = logs::take_where(mine);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].text.contains("pass stopped"), "{errors:#?}");
    fault.set_failing(false);
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    assert_eq!(logs::take_where(mine).len(), 0);
}

// R-3.9.9, E9: a store failure in one vault does not stop the pass for the others, and it is
// logged once. (Regression: the pass used to stop at the first failing vault, so the vaults that
// sort after it were never collected.)
pub async fn a_gc_pass_goes_on_past_one_failing_vault(ctx: Ctx) {
    let fault = Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (_, token) = app.user("me@example.com").await;
    let mut vaults = Vec::new();
    for name in ["A", "B", "C"] {
        let vault = app.vault(&token, name).await;
        app.upload(&token, &vault, "orphan").await;
        vaults.push(vault.as_str().to_owned());
    }
    // The vault the pass used to take first (it listed them by id).
    vaults.sort();
    fault.fail_requests_to(Some(&vaults[0]));
    let no_grace = allmend_server::config::GcConfig {
        grace_hours: 0,
        ..allmend_server::config::GcConfig::default()
    };
    allmend_server::server::gc_once(&app.state, &no_grace).await;
    fault.fail_requests_to(None);
    let errors = logs::take_where(|c| vaults.iter().any(|id| c.text.contains(id.as_str())));
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].text.contains(vaults[0].as_str()), "{errors:#?}");
    assert!(errors[0].text.contains("the pass went on"), "{errors:#?}");
    // The other vaults were collected: their orphan went to the trash.
    for vault in &vaults[1..] {
        let r = app
            .post(
                &format!("/vaults/{vault}/blobs/missing"),
                Some(&token),
                json!({ "hashes": [sha("orphan")] }),
            )
            .await
            .expect(200);
        assert_eq!(r.body["missing"], json!([sha("orphan")]), "{vault}");
    }
}

// R-3.9.9: GC removes blobs no revision needs and keeps the ones it does.
pub async fn gc_keeps_what_history_needs(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, vault, editor, _) = team(&app).await;
    app.write(&editor, &vault, "kept.md", "kept", None)
        .await
        .expect(201);
    app.upload(&editor, &vault, "orphan").await;
    // The default policy (30 days retention, 24 h grace) keeps everything this young.
    let config = allmend_server::config::GcConfig::default();
    allmend_server::server::gc_once(&app.state, &config).await;
    let check = json!({ "hashes": [sha("kept"), sha("orphan")] });
    let r = app
        .post(
            &format!("/vaults/{vault}/blobs/missing"),
            Some(&editor),
            check.clone(),
        )
        .await
        .expect(200);
    assert_eq!(r.body["missing"], json!([]));
    // An hour later, with no grace and no retention window: the orphan goes, the head's blob stays.
    let policy = vault_store::GcPolicy {
        retention: jiff::SignedDuration::ZERO,
        grace: jiff::SignedDuration::ZERO,
        lease_ttl: jiff::SignedDuration::from_mins(5),
    };
    let later = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(1);
    let report = app
        .state
        .sync()
        .gc_vault(&vault, policy, later)
        .await
        .unwrap()
        .expect("the lease was free");
    assert_eq!(report.trashed.len(), 1);
    let r = app
        .post(
            &format!("/vaults/{vault}/blobs/missing"),
            Some(&editor),
            check,
        )
        .await
        .expect(200);
    assert_eq!(r.body["missing"], json!([sha("orphan")]));
    app.get(&format!("/vaults/{vault}/blobs/{}", sha("kept")), &editor)
        .await
        .expect(200);
    // R-3.9.11 against R-3.9.9: regression, `verify` checked every blob the whole log ever
    // referred to, so each old version GC was allowed to remove was reported as damage. It now
    // checks what GC keeps (docs/decisions/2026-11-27-vaultd-verify-checks-the-blobs-gc-keeps.md).
    app.write(&editor, &vault, "kept.md", "kept again", Some("kept"))
        .await
        .expect(201);
    let later = later + jiff::SignedDuration::from_hours(1);
    let report = app
        .state
        .sync()
        .gc_vault(&vault, policy, later)
        .await
        .unwrap()
        .expect("the lease was free");
    assert_eq!(report.trashed.len(), 1, "the old version of kept.md");
    // The next pass purges it from the trash, which still served it.
    let later = later + jiff::SignedDuration::from_hours(1);
    let report = app
        .state
        .sync()
        .gc_vault(&vault, policy, later)
        .await
        .unwrap()
        .expect("the lease was free");
    assert_eq!(report.purged, vec![sha("kept").parse().unwrap()]);
    let verified = app
        .state
        .sync()
        .verify(&vault, later, policy.retention)
        .await
        .unwrap();
    assert_eq!(verified.problems, Vec::<String>::new());
    assert_eq!(verified.blobs_checked, 1);
    // Inside a window that still holds the old version, its absence is a problem.
    let wide = app
        .state
        .sync()
        .verify(&vault, later, jiff::SignedDuration::from_hours(30 * 24))
        .await
        .unwrap();
    assert_eq!(wide.problems.len(), 1, "{:?}", wide.problems);
    assert!(
        wide.problems[0].contains(&sha("kept")),
        "{:?}",
        wide.problems
    );
}

// R-3.9.13: a push retried with its client change id (its response was lost) is committed once
// and answers with the original revision, on any replica.
pub async fn retried_pushes_are_committed_once(ctx: Ctx) {
    let one = ctx.app("").await;
    let (_, vault, editor, _) = team(&one).await;
    one.upload(&editor, &vault, "hello").await;
    let push = json!({ "ops": [put("a.md", "hello", None)], "client_change_id": "laptop:42" });
    let path = format!("/vaults/{vault}/changes");
    let first = one
        .post(&path, Some(&editor), push.clone())
        .await
        .expect(201);
    assert_eq!(first.body, json!({ "rev": 1, "replayed": false }));
    // The response was lost; the client retries the same push.
    let again = one
        .post(&path, Some(&editor), push.clone())
        .await
        .expect(200);
    assert_eq!(again.body, json!({ "rev": 1, "replayed": true }));
    // Another replica, whose cache is empty or stale, recognises it too.
    one.write(&editor, &vault, "b.md", "b", None)
        .await
        .expect(201);
    let two = one.replica().await;
    let elsewhere = two
        .post(&path, Some(&editor), push.clone())
        .await
        .expect(200);
    assert_eq!(elsewhere.body["rev"], 1);
    one.upload(&editor, &vault, "c").await;
    two.write(&editor, &vault, "c.md", "c", None)
        .await
        .expect(201);
    let stale = one.post(&path, Some(&editor), push).await.expect(200);
    assert_eq!(stale.body["rev"], 1);
    // The log holds it once, with its id.
    let log = one
        .get(&format!("{path}?since=0"), &editor)
        .await
        .expect(200);
    let ids: Vec<_> = log.body["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["client_change_id"].clone())
        .collect();
    assert_eq!(ids, [json!("laptop:42"), Value::Null, Value::Null]);
    // The same id for other ops is refused; a malformed id too.
    one.upload(&editor, &vault, "other").await;
    let reused =
        json!({ "ops": [put("other.md", "other", None)], "client_change_id": "laptop:42" });
    let r = one
        .post(&path, Some(&editor), reused)
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(r.body["field"], "client_change_id");
    for bad in ["", "has space", &"x".repeat(129)] {
        let body = json!({ "ops": [put("other.md", "other", None)], "client_change_id": bad });
        one.post(&path, Some(&editor), body)
            .await
            .expect_err(422, "validation_failed");
    }
}

// R-3.9.7: with Postgres, a revision committed on one replica reaches event streams on another.
pub async fn events_reach_other_replicas(ctx: Ctx) {
    let one = ctx.app("").await;
    let two = one.replica().await;
    let (_, vault, editor, viewer) = team(&one).await;
    two.state.sync().relay_listening().await;
    let mut stream = tokio::net::TcpStream::connect(two.addr).await.unwrap();
    let request = format!(
        "GET /vaults/{vault}/events HTTP/1.1\r\nHost: t\r\nAuthorization: Bearer {viewer}\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    assert!(
        lines
            .next_line()
            .await
            .unwrap()
            .unwrap()
            .starts_with("HTTP/1.1 200")
    );
    assert_eq!(read_event(&mut lines).await.0, "head");
    one.write(&editor, &vault, "a.md", "a", None)
        .await
        .expect(201);
    if ctx.backend == allmend_server::db::Backend::Postgres {
        assert_eq!(
            read_event(&mut lines).await,
            ("rev".to_owned(), "{\"rev\":1}".to_owned())
        );
    } else {
        // SQLite serves one process: nothing is relayed, so a second process hears nothing.
        let quiet = tokio::time::timeout(Duration::from_millis(500), lines.next_line()).await;
        assert!(
            quiet.is_err()
                || quiet
                    .unwrap()
                    .unwrap()
                    .is_some_and(|l| l.starts_with(':') || l.is_empty())
        );
    }
}

// R-3.9.6: a snapshot that cannot be written is logged once, with the push's trace id; the push
// it follows is still acknowledged and in the log.
pub async fn a_failed_snapshot_does_not_fail_the_push(ctx: Ctx) {
    let fault = Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx
        .app_via("[sync]\nsnapshot_every = 1", &fault.endpoint)
        .await;
    let (_, vault, editor, _) = team(&app).await;
    fault.fail_requests_to(Some("/snapshots/"));
    let pushed = app
        .write(&editor, &vault, "a.md", "v1", None)
        .await
        .expect(201);
    let errors = logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].text.contains("snapshot failed"), "{errors:#?}");
    assert_eq!(errors[0].trace_id.as_deref(), pushed.header("x-trace-id"));
    fault.fail_requests_to(None);
    let log = app
        .get(&format!("/vaults/{vault}/changes?since=0"), &editor)
        .await
        .expect(200);
    let changes = log.body["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{}", log.body);
    assert_eq!(changes[0]["rev"], pushed.body["rev"]);
}

// R-3.8.11: a query string or path segment the endpoint can't take is a problem+json with a
// code and the trace id, not the framework's plain text.
pub async fn malformed_requests_are_problems(ctx: Ctx) {
    let (app, vault, editor, viewer) = with_one_file(&ctx).await;
    for bad in ["limit=abc", "since=-1", "since=5&_=123"] {
        let r = app
            .get(&format!("/vaults/{vault}/changes?{bad}"), &viewer)
            .await
            .expect_err(422, "validation_failed");
        assert_eq!(r.body["field"], "query", "{bad}");
    }
    app.get(&format!("/vaults/{vault}/manifest?rev=x"), &viewer)
        .await
        .expect_err(422, "validation_failed");
    app.send("DELETE", "/me/devices/%FF", Some(&editor), None)
        .await
        .expect_err(404, "not_found");
    app.send(
        "GET",
        &format!("/vaults/{vault}/blobs/%FF"),
        Some(&viewer),
        None,
    )
    .await
    .expect_err(404, "not_found");
    // An OAuth endpoint answers a body over its limit in OAuth's shape.
    let big = format!("grant_type=refresh_token&pad={}", "x".repeat(70 * 1024));
    let r = app
        .send_with(
            "POST",
            "/oauth/token",
            None,
            Some(&big),
            &[("Content-Type", "application/x-www-form-urlencoded")],
        )
        .await;
    assert_eq!(r.status, 413, "{}", r.text);
    assert_eq!(r.body["error"], "invalid_request", "{}", r.text);
    let r = app
        .send_with(
            "POST",
            "/oauth/register",
            None,
            Some(&format!(
                "{{\"client_name\":\"{}\"}}",
                "x".repeat(70 * 1024)
            )),
            &[],
        )
        .await;
    assert_eq!(r.status, 413, "{}", r.text);
    assert!(r.body["error"].is_string(), "{}", r.text);
}

// Head cache: a path refusal is made against the store's real head, never a stale cache. Here
// replica one's cache still holds `Notes.md`, which replica two has deleted, so `notes.md` is
// no case twin. (Regression: one refused it with 422 and kept refusing every retry.)
pub async fn a_stale_cache_never_refuses_a_path(ctx: Ctx) {
    let one = ctx.app("").await;
    let two = one.replica().await;
    let (_, vault, editor, _) = team(&one).await;
    one.write(&editor, &vault, "Notes.md", "n", None)
        .await
        .expect(201);
    two.push(
        &editor,
        &vault,
        json!([{ "op": "delete", "path": "Notes.md", "base_hash": sha("n") }]),
    )
    .await
    .expect(201);
    one.write(&editor, &vault, "notes.md", "lower", None)
        .await
        .expect(201);
    // Against the real head the clash is still refused.
    two.write(&editor, &vault, "NOTES.md", "upper", None)
        .await
        .expect_err(422, "invalid_path");
}

// R-3.9.13: a retry is recognised by its id within the last 1000 revisions, also when the head
// is loaded cold and the id is older than the latest snapshot (the ids before it are read
// only then).
pub async fn a_retry_older_than_the_snapshot_is_recognised_cold(ctx: Ctx) {
    let one = ctx.app("[sync]\nsnapshot_every = 2").await;
    let (_, vault, editor, _) = team(&one).await;
    one.upload(&editor, &vault, "hello").await;
    let push = json!({ "ops": [put("a.md", "hello", None)], "client_change_id": "laptop:7" });
    let path = format!("/vaults/{vault}/changes");
    one.post(&path, Some(&editor), push.clone())
        .await
        .expect(201);
    for i in 0..5 {
        one.write(&editor, &vault, &format!("n{i}.md"), "x", None)
            .await
            .expect(201);
    }
    // A replica loads the head cold: snapshot at 6, ids of the last 2 changes only.
    let two = one.replica().await;
    let again = two.post(&path, Some(&editor), push).await.expect(200);
    assert_eq!(again.body, json!({ "rev": 1, "replayed": true }));
    // A new id goes through as usual.
    one.upload(&editor, &vault, "fresh").await;
    let fresh = json!({ "ops": [put("fresh.md", "fresh", None)], "client_change_id": "laptop:8" });
    let r = two.post(&path, Some(&editor), fresh).await.expect(201);
    assert_eq!(r.body["rev"], 7);
}

// R-3.9.13: a cold head takes the client change ids from the latest snapshot and the changes
// after it, so a client's first push after a restart or an eviction reads no more of the log
// than the manifest needs; a retry of an id from before the snapshot reads only that change.
// Behind a snapshot written before snapshots carried ids, the rest of the window is read once.
pub async fn a_cold_push_reads_only_the_log_after_the_snapshot(ctx: Ctx) {
    use object_store::ObjectStoreExt as _;
    let proxy = Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let one = ctx
        .app_via("[sync]\nsnapshot_every = 5", &proxy.endpoint)
        .await;
    let (_, vault, editor, _) = team(&one).await;
    one.upload(&editor, &vault, "x").await;
    let path = format!("/vaults/{vault}/changes");
    let push = |n: u64| json!({ "ops": [put(&format!("n{n}.md"), "x", None)], "client_change_id": format!("laptop:{n}") });
    for n in 1..=12 {
        one.post(&path, Some(&editor), push(n)).await.expect(201);
    }
    // The log objects a request read (not the listings, whose keys are encoded).
    let log_reads = |requests: &[String]| -> Vec<String> {
        requests
            .iter()
            .filter(|line| Proxy::count(std::slice::from_ref(*line), "GET */log/0") == 1)
            .cloned()
            .collect()
    };
    // Cold, with the snapshot at 10: changes 11 and 12, and the new id goes through.
    let two = one.replica().await;
    proxy.take_requests();
    let r = two.post(&path, Some(&editor), push(13)).await.expect(201);
    assert_eq!(r.body["rev"], 13);
    let reads = log_reads(&proxy.take_requests());
    assert_eq!(reads.len(), 2, "{reads:#?}");
    // Cold again: a retry of revision 1 reads that one change besides 11 to 13.
    let three = one.replica().await;
    proxy.take_requests();
    let again = three.post(&path, Some(&editor), push(1)).await.expect(200);
    assert_eq!(again.body, json!({ "rev": 1, "replayed": true }));
    let reads = log_reads(&proxy.take_requests());
    assert_eq!(reads.len(), 4, "{reads:#?}");
    assert!(
        reads.iter().any(|l| l.contains("/log/000000000001.json")),
        "{reads:#?}"
    );
    // The same id with other ops is still refused.
    let other = json!({ "ops": [put("other.md", "x", None)], "client_change_id": "laptop:2" });
    let r = one
        .replica()
        .await
        .post(&path, Some(&editor), other)
        .await
        .expect_err(422, "validation_failed");
    assert_eq!(r.body["field"], "client_change_id");

    // A snapshot from before ids were recorded: the first push with a new id reads the window.
    let (raw, key) = one.raw_object(&vault, "snapshots/000000000010.json");
    let bytes = raw.get(&key).await.unwrap().bytes().await.unwrap();
    let mut old: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(old.as_object_mut().unwrap().remove("ids").is_some());
    raw.put(&key, serde_json::to_vec(&old).unwrap().into())
        .await
        .unwrap();
    let four = one.replica().await;
    proxy.take_requests();
    let again = four.post(&path, Some(&editor), push(2)).await.expect(200);
    assert_eq!(again.body, json!({ "rev": 2, "replayed": true }));
    let reads = log_reads(&proxy.take_requests());
    assert_eq!(reads.len(), 13, "{reads:#?}");
}

// R-3.9.7: when the relay's Postgres connection is lost, revisions announced meanwhile are lost
// with it, so once it listens again every stream on that replica hears `resync`; the loss is
// logged once per relay.
pub async fn a_relay_that_lost_its_connection_says_resync(ctx: Ctx) {
    if ctx.backend != allmend_server::db::Backend::Postgres {
        return;
    }
    let one = ctx.app("").await;
    let two = one.replica().await;
    let (_, vault, editor, viewer) = team(&one).await;
    one.state.sync().relay_listening().await;
    two.state.sync().relay_listening().await;
    let mut events = open_events(&two, &vault, &viewer).await;
    assert_eq!(read_event(&mut events).await.0, "head");
    let killed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = current_database() AND query LIKE 'LISTEN%' AND pid <> pg_backend_pid()) t",
    )
    .fetch_one(one.db.pool())
    .await
    .unwrap();
    assert_eq!(killed, 2, "both replicas' listeners");
    assert_eq!(read_event(&mut events).await.0, "resync");
    // Listening again: the next revision from the other replica arrives as usual.
    two.state.sync().relay_listening().await;
    one.write(&editor, &vault, "a.md", "a", None)
        .await
        .expect(201);
    assert_eq!(
        read_event(&mut events).await,
        ("rev".to_owned(), "{\"rev\":1}".to_owned())
    );
    // Each relay notices on its own time: wait for both.
    let mut errors = Vec::new();
    for _ in 0..100 {
        errors.extend(logs::take_where(|c| c.text.contains("lost the listener")));
        if errors.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(errors.len(), 2, "{errors:#?}");
}
