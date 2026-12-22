// SPDX-License-Identifier: AGPL-3.0-or-later
//! Server-side vault sessions for remote MCP (docs/SPEC.md 3.13), on the real store.

use std::sync::Arc;

use allmend_server::db::AgentPrincipal;
use allmend_server::ids::VaultId;
use allmend_server::mcp::fs::{Mirror, StoreFs};
use allmend_server::mcp::{McpAuthError, OpenError, Sessions};
use serde_json::json;
use vault_core::history::Actor;
use vault_core::paths::VaultPath;
use vault_core::session::WriteMode;
use vault_core::vault::{CONFIG_PATH, ContentHash, Fs, SwapOutcome};

use crate::support::{App, Ctx, put, sha};

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

/// A team vault with a synced `.allmend/config.toml` and a note, and an agent token of `role`.
pub async fn synced(app: &App, role: &str) -> (VaultId, String, String, AgentPrincipal) {
    let (owner, vault, editor, _) = app.team().await;
    app.write(&editor, &vault, CONFIG_PATH, "name = \"Team\"\n", None)
        .await
        .expect(201);
    app.write(&editor, &vault, "notes/a.md", "# A\n\n- [ ] one\n", None)
        .await
        .expect(201);
    let token = app
        .agent_token(&owner, "claude", role, &[&vault])
        .await
        .expect(201);
    let secret = token.body["token"].as_str().unwrap().to_owned();
    let (_, hash) = allmend_server::token::parse(&secret).unwrap();
    let agent = app
        .db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    (vault, editor, secret, agent)
}

/// An editor agent token named `name` created by `owner` on `vault`, as its principal.
async fn editor_agent(app: &App, owner: &str, name: &str, vault: &VaultId) -> AgentPrincipal {
    agent_on(app, owner, name, &[vault]).await
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

// R-3.13.2 R-3.13.3: a session reads the vault's head and writes through pushes as the agent;
// sync clients see its writes, and it sees theirs.
pub async fn sessions_read_and_write_through_the_store(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, _, agent) = synced(&app, "editor").await;
    let sessions = Arc::new(Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    ));
    let entry = sessions.session(&agent, &vault).await.unwrap();
    {
        let guard = entry.lock().unwrap();
        let doc = guard.read_note(&p("notes/a.md")).unwrap();
        assert_eq!(doc.text, "# A\n\n- [ ] one\n");
    }
    // A write through the session is a push as `agent:claude`, seen by sync clients.
    let entry2 = Arc::clone(&entry);
    blocking(move || {
        let mut guard = entry2.lock().unwrap();
        let actor = Actor::agent("claude").unwrap();
        guard
            .write_note(&p("notes/b.md"), None, "# B\n", &actor, WriteMode::Strict)
            .unwrap();
    })
    .await;
    let log = app
        .get(&format!("/vaults/{vault}/changes?since=2"), &editor)
        .await
        .expect(200);
    let change = &log.body["changes"][0];
    assert_eq!(change["actor"], "agent:claude");
    assert_eq!(change["ops"][0]["path"], "notes/b.md");
    let blob = app
        .send(
            "GET",
            &format!("/vaults/{vault}/blobs/{}", sha("# B\n")),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(blob.text, "# B\n");
    // Its history stays on the server: nothing under .allmend/local reached the store.
    let manifest = app
        .get(&format!("/vaults/{vault}/manifest"), &editor)
        .await
        .expect(200);
    let files: Vec<&String> = manifest.body["files"].as_object().unwrap().keys().collect();
    assert!(
        files.iter().all(|f| !f.starts_with(".allmend/local")),
        "{files:?}"
    );
    // A sync client's write reaches the session the next time it is handed out.
    app.write(
        &editor,
        &vault,
        "notes/a.md",
        "# A\n\n- [x] one\n",
        Some("# A\n\n- [ ] one\n"),
    )
    .await
    .expect(201);
    let entry = sessions.session(&agent, &vault).await.unwrap();
    let text = entry
        .lock()
        .unwrap()
        .read_note(&p("notes/a.md"))
        .unwrap()
        .text;
    assert_eq!(text, "# A\n\n- [x] one\n");
    // A client's change to the settings reaches it too (R-3.13.3): they are read when a session
    // opens, so the next one handed out is opened afresh.
    let before = entry.lock().unwrap().config().timezone.clone();
    assert_ne!(before, "Europe/Zurich");
    app.write(
        &editor,
        &vault,
        CONFIG_PATH,
        "name = \"Team\"\ntimezone = \"Europe/Zurich\"\n",
        Some("name = \"Team\"\n"),
    )
    .await
    .expect(201);
    let entry = sessions.session(&agent, &vault).await.unwrap();
    assert_eq!(entry.lock().unwrap().config().timezone, "Europe/Zurich");
    // The notes are still there, and the new session reads them.
    assert_eq!(
        entry
            .lock()
            .unwrap()
            .read_note(&p("notes/a.md"))
            .unwrap()
            .text,
        "# A\n\n- [x] one\n"
    );
}

/// Every `Fs` operation on a mirror whose `notes/a.md` a client changed behind it.
fn exercise(fs: &StoreFs) {
    let old = ContentHash::of(b"# A\n\n- [ ] one\n");
    // Stale expectation: the swap catches up with the store and refuses with what is there.
    match fs
        .swap(&p("notes/a.md"), Some(&old), Some(b"mine"))
        .unwrap()
    {
        SwapOutcome::Mismatch { current, .. } => {
            assert_eq!(current.as_deref(), Some(&b"changed by a client\n"[..]));
        }
        SwapOutcome::Swapped { .. } => panic!("a stale swap must not write"),
    }
    let now = ContentHash::of(b"changed by a client\n");
    assert!(matches!(
        fs.swap(&p("notes/a.md"), Some(&now), Some(b"mine\n"))
            .unwrap(),
        SwapOutcome::Swapped { .. }
    ));
    assert!(matches!(
        fs.swap(&p("notes/new.md"), None, Some(b"new\n")).unwrap(),
        SwapOutcome::Swapped { replaced: None }
    ));
    assert!(matches!(
        fs.swap(&p("never.md"), None, None).unwrap(),
        SwapOutcome::Swapped { replaced: None }
    ));
    fs.write_atomic(&p("notes/w.md"), b"w\n").unwrap();
    fs.write_atomic(&p("notes/w.md"), b"w\n").unwrap();
    fs.append(&p("notes/w.md"), b"more\n").unwrap();
    assert_eq!(
        fs.read(&p("notes/w.md")).unwrap().as_deref(),
        Some(&b"w\nmore\n"[..])
    );
    assert_eq!(
        fs.read_from(&p("notes/w.md"), 2).unwrap().as_deref(),
        Some(&b"more\n"[..])
    );
    assert_eq!(fs.len(&p("notes/w.md")).unwrap(), Some(7));
    assert_eq!(fs.len(&p("notes/none.md")).unwrap(), None);
    fs.rename(&p("notes/w.md"), &p("notes/w2.md")).unwrap();
    assert!(matches!(
        fs.rename(&p("notes/w.md"), &p("x.md")),
        Err(vault_core::vault::FsError::NotFound(_))
    ));
    assert!(matches!(
        fs.rename(&p("notes/w2.md"), &p("notes/new.md")),
        Err(vault_core::vault::FsError::AlreadyExists(_))
    ));
    fs.remove(&p("notes/w2.md")).unwrap();
    assert!(matches!(
        fs.remove(&p("notes/w2.md")),
        Err(vault_core::vault::FsError::NotFound(_))
    ));
    // Local files: kept in memory, never listed or pushed.
    let (log, x) = (p(".allmend/local/history/log.jsonl"), p(".allmend/local/x"));
    fs.write_atomic(&log, b"a").unwrap();
    fs.append(&log, b"b").unwrap();
    assert_eq!(fs.read(&log).unwrap().as_deref(), Some(&b"ab"[..]));
    fs.rename(&log, &x).unwrap();
    assert!(matches!(
        fs.swap(&x, None, Some(b"z")).unwrap(),
        SwapOutcome::Mismatch { .. }
    ));
    assert!(matches!(
        fs.swap(&x, Some(&ContentHash::of(b"ab")), None).unwrap(),
        SwapOutcome::Swapped { .. }
    ));
    assert!(fs.remove(&x).is_err());
    assert!(
        fs.rename(&p("notes/new.md"), &p(".allmend/local/y"))
            .is_err()
    );
    let listed: Vec<String> = fs
        .list()
        .unwrap()
        .files
        .iter()
        .map(|f| f.as_str().to_owned())
        .collect();
    assert!(
        listed.contains(&"notes/new.md".to_owned())
            && !listed.iter().any(|f| f.starts_with(".allmend/local"))
    );
    let mut ran = false;
    fs.with_lock(&mut || {
        ran = true;
        Ok(())
    })
    .unwrap();
    assert!(ran);
}

// R-3.13.2: the Fs contract on the store: compare-and-swap against the real head, renames and
// removals as pushes, local files in memory only.
pub async fn store_fs_follows_the_fs_contract(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, _, agent) = synced(&app, "editor").await;
    let sessions = Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    );
    // Load the mirror through a session, then let a sync client change a file behind it.
    sessions.session(&agent, &vault).await.unwrap();
    let mirror = Arc::new(Mirror::new(vault.clone()));
    let grant = {
        let subject = app.db.agent_subject(&agent, &vault).await.unwrap();
        allmend_server::authz::authorize(&subject, &vault, allmend_server::authz::Action::Read)
            .unwrap()
    };
    mirror.refresh(&app.state, &grant, None).await.unwrap();
    let fs = Arc::new(StoreFs::new(
        Arc::clone(&mirror),
        app.state.clone(),
        agent.id.clone(),
    ));
    app.write(
        &editor,
        &vault,
        "notes/a.md",
        "changed by a client\n",
        Some("# A\n\n- [ ] one\n"),
    )
    .await
    .expect(201);
    let check = Arc::clone(&fs);
    blocking(move || exercise(&check)).await;
    let manifest = app
        .get(&format!("/vaults/{vault}/manifest"), &editor)
        .await
        .expect(200);
    let files = manifest.body["files"].as_object().unwrap();
    assert_eq!(files["notes/a.md"], sha("mine\n"));
    assert_eq!(files["notes/new.md"], sha("new\n"));
    assert!(!files.contains_key("notes/w.md") && !files.contains_key("notes/w2.md"));
    let log = app
        .get(
            &format!("/vaults/{vault}/changes?since=3&limit=1000"),
            &editor,
        )
        .await
        .expect(200);
    assert!(
        log.body["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["actor"] == "agent:claude")
    );
}

// R-3.13.4 R-3.13.5: unsynced vaults are refused; scope, role and revocation are enforced on
// every write.
pub async fn sessions_respect_scope_role_and_revocation(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, _, reader) = synced(&app, "viewer").await;
    let sessions = Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    );
    let listed = sessions.vaults(&reader).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].read_only);
    assert_eq!(listed[0].name, "Team");
    let entry = sessions.session(&reader, &vault).await.unwrap();
    let denied = blocking(move || {
        let mut guard = entry.lock().unwrap();
        guard
            .write_note(
                &p("x.md"),
                None,
                "x",
                &Actor::agent("reader").unwrap(),
                WriteMode::Strict,
            )
            .is_err()
    })
    .await;
    assert!(denied, "a viewer token cannot write");
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &editor)
            .await
            .body["rev"],
        2
    );
    // An unsynced vault in scope is refused; one outside the scope is not found.
    let (_, outsider) = app.user("other@example.com").await;
    let other = app.vault(&outsider, "Other").await;
    assert!(matches!(
        sessions.session(&reader, &other).await,
        Err(OpenError::NotFound)
    ));
    let (_, solo) = app.user("solo@example.com").await;
    let empty = app.vault(&solo, "Empty").await;
    let bot = editor_agent(&app, &solo, "bot", &empty).await;
    assert!(matches!(
        sessions.session(&bot, &empty).await,
        Err(OpenError::NotInitialised)
    ));
    assert!(!sessions.vaults(&bot).await.unwrap()[0].read_only);
    revoked_tokens_stop_writing(&app, &sessions, &vault, &editor).await;
    demoted_and_removed_creators_stop_writing(&app, &sessions, &vault).await;
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &editor)
            .await
            .body["rev"],
        2
    );
    let none = app
        .push(&editor, &vault, json!([put("ok.md", "ok", None)]))
        .await;
    assert_eq!(
        none.status, 422,
        "the blob was never uploaded: nothing of the refused writes leaked"
    );
}

/// An editor's token revoked after its session opened cannot write any more (R-3.13.2).
async fn revoked_tokens_stop_writing(
    app: &App,
    sessions: &Sessions,
    vault: &VaultId,
    editor: &str,
) {
    // An editor's token revoked after its session opened cannot write any more.
    let token = app
        .agent_token(editor, "writer", "editor", &[vault])
        .await
        .expect(201);
    let token_id = token.body["agent_token"]["id"].as_str().unwrap().to_owned();
    let (_, hash) = allmend_server::token::parse(token.body["token"].as_str().unwrap()).unwrap();
    let writer = app
        .db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    let entry = sessions.session(&writer, vault).await.unwrap();
    app.delete(&format!("/agent-tokens/{token_id}"), editor)
        .await
        .expect(204);
    let refused = blocking(move || {
        let mut guard = entry.lock().unwrap();
        guard
            .write_note(
                &p("late.md"),
                None,
                "x",
                &Actor::agent("writer").unwrap(),
                WriteMode::Strict,
            )
            .is_err()
    })
    .await;
    assert!(
        refused,
        "a revoked token cannot write through an open session"
    );
}

/// An editor token whose creator is demoted to viewer, or removed, after its session opened
/// cannot write any more (R-3.13.2: the right to write is decided again for every write).
async fn demoted_and_removed_creators_stop_writing(
    app: &App,
    sessions: &Sessions,
    vault: &VaultId,
) {
    let (_, team_owner) = app.user_token_for("owner@example.com").await;
    for (email, change) in [
        ("demoted@example.com", "demote"),
        ("removed@example.com", "remove"),
    ] {
        let (member_id, member) = app.member(&team_owner, vault, email, "editor").await;
        let writer = editor_agent(app, &member, &format!("w-{change}"), vault).await;
        let entry = sessions.session(&writer, vault).await.unwrap();
        let head = |r: crate::support::Resp| r.body["rev"].clone();
        let before = head(app.get(&format!("/vaults/{vault}/head"), &team_owner).await);
        let path = format!("/vaults/{vault}/members/{member_id}");
        if change == "demote" {
            app.patch(&path, &team_owner, json!({ "role": "viewer" }))
                .await
                .expect(200);
        } else {
            app.delete(&path, &team_owner).await.expect(204);
        }
        let name = format!("w-{change}");
        let refused = blocking(move || {
            let mut guard = entry.lock().unwrap();
            guard
                .write_note(
                    &p("late.md"),
                    None,
                    "x",
                    &Actor::agent(&name).unwrap(),
                    WriteMode::Strict,
                )
                .is_err()
        })
        .await;
        assert!(refused, "a token whose creator was {change}d cannot write");
        assert_eq!(
            head(app.get(&format!("/vaults/{vault}/head"), &team_owner).await),
            before
        );
    }
}

// R-3.13.1: `/mcp` takes agent and OAuth access tokens as bearers; anything else gets the
// challenge that points at the protected resource metadata.
pub async fn mcp_callers_are_agent_tokens(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, _, secret, agent) = synced(&app, "editor").await;
    let headers = |value: Option<&str>| {
        let mut h = axum::http::HeaderMap::new();
        if let Some(v) = value {
            h.insert(axum::http::header::AUTHORIZATION, v.parse().unwrap());
        }
        h
    };
    let found =
        allmend_server::mcp::authenticate(&app.state, &headers(Some(&format!("Bearer {secret}"))))
            .await
            .unwrap();
    assert_eq!(found.id, agent.id);
    assert_eq!(
        allmend_server::mcp::authenticate(&app.state, &headers(None)).await,
        Err(McpAuthError::Missing)
    );
    let (_, device) = app.user("me@example.com").await;
    for bad in [
        format!("Bearer {device}"),
        "Bearer nonsense".to_owned(),
        format!("Bearer vlt_agt_{}", "a".repeat(64)),
    ] {
        assert_eq!(
            allmend_server::mcp::authenticate(&app.state, &headers(Some(&bad))).await,
            Err(McpAuthError::Invalid),
            "{bad}"
        );
    }
    // Without the Bearer scheme the token is not presented at all.
    assert_eq!(
        allmend_server::mcp::authenticate(&app.state, &headers(Some(&secret))).await,
        Err(McpAuthError::Missing)
    );
    let challenge = allmend_server::mcp::challenge("https://vault.example/", McpAuthError::Missing);
    assert_eq!(challenge.status(), 401);
    let value = challenge.headers()["www-authenticate"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        value,
        "Bearer resource_metadata=\"https://vault.example/.well-known/oauth-protected-resource/mcp\", scope=\"vault.read vault.write\""
    );
    let invalid = allmend_server::mcp::challenge("https://vault.example", McpAuthError::Invalid);
    assert!(
        invalid.headers()["www-authenticate"]
            .to_str()
            .unwrap()
            .ends_with(", error=\"invalid_token\"")
    );
}

// R-3.13.6: idle sessions close, at most `max_sessions` stay open, and a vault's mirror goes
// with its last session.
pub async fn idle_sessions_and_mirrors_are_evicted(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, _, agent) = synced(&app, "editor").await;
    let (_, other_owner) = app.user("second@example.com").await;
    let second = app.vault(&other_owner, "Second").await;
    app.write(
        &other_owner,
        &second,
        CONFIG_PATH,
        "name = \"Second\"\n",
        None,
    )
    .await
    .expect(201);
    let bot = editor_agent(&app, &other_owner, "bot", &second).await;
    let limits = allmend_server::config::McpConfig {
        idle_secs: 60,
        max_sessions: 1,
    };
    let sessions = Sessions::new(app.state.clone(), limits);
    sessions.session(&agent, &vault).await.unwrap();
    assert_eq!(sessions.counts(), (1, 1));
    // A second session pushes the least recently used one out, and its mirror with it.
    app.clock.advance(1);
    sessions.session(&bot, &second).await.unwrap();
    assert_eq!(sessions.counts(), (1, 1));
    // Idle too long: everything goes.
    app.clock.advance(61);
    sessions.evict(app.clock.now());
    assert_eq!(sessions.counts(), (0, 0));
    // A session handed out again is fresh and still sees the vault.
    app.write(&editor, &vault, "notes/c.md", "c\n", None)
        .await
        .expect(201);
    let entry = sessions.session(&agent, &vault).await.unwrap();
    assert_eq!(
        entry
            .lock()
            .unwrap()
            .read_note(&p("notes/c.md"))
            .unwrap()
            .text,
        "c\n"
    );
    // A refused open leaves no mirror behind.
    let (_, solo) = app.user("solo@example.com").await;
    let empty = app.vault(&solo, "Empty").await;
    let e = editor_agent(&app, &solo, "e", &empty).await;
    assert!(matches!(
        sessions.session(&e, &empty).await,
        Err(OpenError::NotInitialised)
    ));
    sessions.evict(app.clock.now());
    assert_eq!(sessions.counts(), (1, 1));
}

/// The principal of an editor agent token on `vaults`.
async fn agent_on(app: &App, owner: &str, name: &str, vaults: &[&VaultId]) -> AgentPrincipal {
    let token = app
        .agent_token(owner, name, "editor", vaults)
        .await
        .expect(201);
    let (_, hash) = allmend_server::token::parse(token.body["token"].as_str().unwrap()).unwrap();
    app.db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap()
}

// R-3.3.48 R-3.13.3 R-3.13.4 (docs/decisions/2026-11-27-mcp-opens-only-the-vault-a-call-uses.md):
// a tool call opens and refreshes only the vault it uses; `list_vaults` opens none and lists
// what the open sessions would; an unsynced vault is left out, as before, until it is synced.
pub async fn a_call_opens_only_the_vault_it_uses(ctx: Ctx) {
    use allmend_server::mcp::StoreResolver;
    let app = ctx.app("").await;
    let (owner, a, editor, _) = app.team().await;
    app.write(&editor, &a, CONFIG_PATH, "name = \"Team\"\n", None)
        .await
        .expect(201);
    app.write(&editor, &a, "notes/a.md", "# A\n", None)
        .await
        .expect(201);
    let b = app.vault(&owner, "Second").await;
    app.write(
        &owner,
        &b,
        CONFIG_PATH,
        "name = \"Second\"\ntimezone = \"Europe/Zurich\"\ninbox = \"In.md\"\n",
        None,
    )
    .await
    .expect(201);
    let unsynced = app.vault(&owner, "Empty").await;
    let agent = agent_on(&app, &owner, "claude", &[&a, &b, &unsynced]).await;
    let sessions = Arc::new(Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    ));
    let resolver = StoreResolver::new(Arc::clone(&sessions));

    let caller = resolver.caller_for(&agent).await.unwrap();
    let mut ids: Vec<String> = caller.vaults.iter().map(|v| v.id.clone()).collect();
    ids.sort();
    let mut expected = [a.to_string(), b.to_string()];
    expected.sort();
    assert_eq!(ids, expected);
    let at = |id: &VaultId| {
        caller
            .vaults
            .iter()
            .position(|v| v.id == id.to_string())
            .unwrap()
    };
    let (ia, ib) = (at(&a), at(&b));
    assert_eq!(sessions.counts(), (0, 0), "resolving opens no session");

    let listed = {
        let caller = caller.clone();
        blocking(move || vault_mcp::dispatch(&caller, "list_vaults", json!({}))).await
    }
    .unwrap();
    assert_eq!(sessions.counts(), (0, 0), "list_vaults opens no session");
    assert_eq!(
        listed["vaults"][ib],
        json!({ "id": b.to_string(), "name": "Second", "read_only": false,
                "inbox": "In.md", "timezone": "Europe/Zurich" })
    );

    let read = {
        let caller = caller.clone();
        let a = a.to_string();
        blocking(move || {
            vault_mcp::dispatch(
                &caller,
                "read_note",
                json!({ "vault": a, "path": "notes/a.md" }),
            )
        })
        .await
    };
    assert!(read.unwrap().to_string().contains("# A"));
    assert_eq!(sessions.counts(), (1, 1), "only the vault the call used");
    assert!(caller.vaults[ia].is_opened() && !caller.vaults[ib].is_opened());

    // The same listing as from open sessions (what every call opened before).
    let mut vaults = Vec::new();
    for v in &caller.vaults {
        let id = VaultId::parse(&v.id).unwrap();
        let session = sessions.session(&agent, &id).await.unwrap();
        vaults.push(vault_mcp::CallerVault::open(
            v.id.clone(),
            v.name.clone(),
            v.read_only,
            session,
        ));
    }
    let eager = vault_mcp::Caller {
        actor: caller.actor.clone(),
        instance: None,
        vaults,
    };
    let again = blocking(move || vault_mcp::dispatch(&eager, "list_vaults", json!({}))).await;
    assert_eq!(again.unwrap(), listed);

    // Without `vault`, a call with one initialised vault in scope uses it; the unsynced one
    // does not count (R-3.13.4).
    let solo = agent_on(&app, &owner, "solo", &[&a, &unsynced]).await;
    let caller = resolver.caller_for(&solo).await.unwrap();
    let found = blocking(move || vault_mcp::dispatch(&caller, "query_tasks", json!({}))).await;
    assert_eq!(found.unwrap()["total"], 0);

    // Once a client syncs it, the next request has it.
    app.write(&owner, &unsynced, CONFIG_PATH, "name = \"E\"\n", None)
        .await
        .expect(201);
    assert_eq!(resolver.caller_for(&agent).await.unwrap().vaults.len(), 3);
}
