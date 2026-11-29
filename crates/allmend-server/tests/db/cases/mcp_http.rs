//! Remote MCP end to end: an rmcp client over streamable HTTP against `/mcp`, on the real
//! database and store (docs/SPEC.md 3.13).

use allmend_server::ids::VaultId;
use rmcp::model::{
    CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation,
    ReadResourceRequestParams,
};
use rmcp::service::RunningService;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceExt as _};
use serde_json::{Value, json};

use crate::support::{App, Ctx};

type Client = RunningService<RoleClient, ClientConfig>;

async fn connect(app: &App, token: &str) -> Client {
    connect_with(app, token, std::collections::HashMap::new()).await
}

async fn connect_with(
    app: &App,
    token: &str,
    headers: std::collections::HashMap<axum::http::HeaderName, axum::http::HeaderValue>,
) -> Client {
    let config = StreamableHttpClientTransportConfig::with_uri(format!("http://{}/mcp", app.addr))
        .auth_header(token)
        .custom_headers(headers);
    let transport = StreamableHttpClientTransport::from_config(config);
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("test-client", "1"),
    )
    .serve(transport)
    .await
    .expect("an MCP session over HTTP")
}

/// Calls a tool: (is it an error, its structured content).
/// A client whose requests carry `trace` in their `traceparent`.
async fn connect_traced(app: &App, token: &str, trace: &str) -> Client {
    let mut headers = std::collections::HashMap::new();
    headers.insert(
        axum::http::HeaderName::from_static("traceparent"),
        axum::http::HeaderValue::from_str(&format!("00-{trace}-00f067aa0ba902b7-01")).unwrap(),
    );
    connect_with(app, token, headers).await
}

async fn call(c: &Client, name: &str, args: Value) -> (bool, Value) {
    let Value::Object(map) = args else {
        panic!("object args")
    };
    let r = c
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
        .await
        .unwrap();
    (
        r.is_error == Some(true),
        r.structured_content.unwrap_or(Value::Null),
    )
}

#[track_caller]
fn ok((failed, value): (bool, Value)) -> Value {
    assert!(!failed, "tool failed: {value}");
    value
}

/// A team vault synced by a client (config, inbox, a note), and an agent token of `role` on it.
async fn synced(app: &App, role: &str) -> (VaultId, String, String) {
    let (owner, vault, editor, _) = app.team().await;
    app.write(
        &editor,
        &vault,
        ".allmend/config.toml",
        "name = \"Team\"\ntimezone = \"UTC\"\n",
        None,
    )
    .await
    .expect(201);
    app.write(&editor, &vault, "Inbox.md", "# Inbox\n", None)
        .await
        .expect(201);
    app.write(
        &editor,
        &vault,
        "notes/a.md",
        "# A\n\nSee [[Inbox]].\n",
        None,
    )
    .await
    .expect(201);
    let token = app
        .agent_token(&owner, "claude", role, &[&vault])
        .await
        .expect(201);
    (
        vault,
        editor,
        token.body["token"].as_str().unwrap().to_owned(),
    )
}

/// What a sync client sees of the agent's writes, and the agent of the client's.
async fn sync_side(app: &App, c: &Client, vault: &VaultId, editor: &str) {
    // A sync client sees the agent's writes, attributed to its token.
    let manifest = app
        .get(&format!("/vaults/{vault}/manifest"), editor)
        .await
        .expect(200);
    let fresh_hash = manifest.body["files"]["notes/fresh.md"]
        .as_str()
        .unwrap()
        .to_owned();
    let blob = app
        .send(
            "GET",
            &format!("/vaults/{vault}/blobs/{fresh_hash}"),
            Some(editor),
            None,
        )
        .await;
    assert!(
        blob.text.starts_with("# Fresher\n") && blob.text.contains("Met Sam."),
        "{}",
        blob.text
    );
    let log = app
        .get(
            &format!("/vaults/{vault}/changes?since=3&limit=1000"),
            editor,
        )
        .await
        .expect(200);
    let changes = log.body["changes"].as_array().unwrap();
    assert_ne!(changes.len(), 0);
    assert!(
        changes.iter().all(|c| c["actor"] == "agent:claude"),
        "{changes:?}"
    );
    let manifest_files = manifest.body["files"].as_object().unwrap();
    assert!(
        manifest_files
            .keys()
            .all(|k| !k.starts_with(".allmend/local"))
    );
    // A sync client's write reaches the next tool call.
    let current = app
        .get(&format!("/vaults/{vault}/manifest"), editor)
        .await
        .body["files"]["notes/fresh.md"]
        .clone();
    assert_eq!(current, fresh_hash);
    let before = blob.text.clone();
    app.write(
        editor,
        vault,
        "notes/fresh.md",
        "# Rewritten by a client\n",
        Some(&before),
    )
    .await
    .expect(201);
    let again = ok(call(c, "read_note", json!({ "path": "notes/fresh.md" })).await);
    assert!(
        again.to_string().contains("Rewritten by a client"),
        "{again}"
    );
}

// R-3.13.7 R-3.13.2 R-3.13.3: every tool over HTTP; writes are pushes by `agent:claude` that a
// sync client sees, and a sync client's writes reach the tools.
pub async fn every_tool_works_over_http(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, token) = synced(&app, "editor").await;
    let c = connect(&app, &token).await;
    let tools = c.list_all_tools().await.unwrap();
    assert_eq!(tools.len(), vault_mcp::TOOLS.len());
    let listed = ok(call(&c, "list_vaults", json!({})).await);
    assert_eq!(listed["vaults"][0]["id"], vault.to_string(), "{listed}");
    assert_eq!(listed["vaults"][0]["read_only"], false);
    let created = ok(call(&c, "create_task", json!({ "text": "Draft copy #writing" })).await);
    let id = created["task_id"].as_str().expect("a task id").to_owned();
    ok(call(&c, "query_tasks", json!({ "query": "is:open" })).await);
    ok(call(&c, "get_task", json!({ "id": id })).await);
    ok(call(&c, "capture", json!({ "text": "Call Bob tomorrow" })).await);
    ok(call(
        &c,
        "update_task",
        json!({ "id": id, "title": "Draft copy v2" }),
    )
    .await);
    ok(call(&c, "move_task", json!({ "id": id, "note": "notes/a.md" })).await);
    ok(call(&c, "complete_task", json!({ "id": id })).await);
    ok(call(&c, "search", json!({ "query": "Bob" })).await);
    let note = ok(call(&c, "read_note", json!({ "path": "notes/a.md" })).await);
    assert!(note.to_string().contains("Draft copy v2"), "{note}");
    ok(call(
        &c,
        "write_note",
        json!({ "path": "notes/fresh.md", "content": "# Fresh\n" }),
    )
    .await);
    let fresh = ok(call(&c, "read_note", json!({ "path": "notes/fresh.md" })).await);
    let rev = fresh["rev"].as_str().unwrap().to_owned();
    ok(call(&c, "edit_note", json!({ "path": "notes/fresh.md", "edits": [{ "find": "# Fresh", "replace": "# Fresher" }], "expected_rev": rev })).await);
    ok(call(
        &c,
        "append_to_note",
        json!({ "path": "notes/fresh.md", "content": "Met Sam.", "heading": "Log" }),
    )
    .await);
    ok(call(&c, "get_backlinks", json!({ "path": "Inbox.md" })).await);
    ok(call(&c, "agenda", json!({})).await);
    let recent = ok(call(&c, "recent_changes", json!({ "limit": 50 })).await);
    assert!(recent.to_string().contains("agent:claude"), "{recent}");
    // Resources name notes by vault id.
    let uri = format!("vault://{vault}/notes/fresh.md");
    let read = c
        .read_resource(ReadResourceRequestParams::new(uri))
        .await
        .unwrap();
    assert!(format!("{read:?}").contains("Fresher"));
    sync_side(&app, &c, &vault, &editor).await;
    let _ = c.cancel().await;
}

// R-3.13.7 R-3.13.5: a viewer token gets the read tools only, and writes are refused.
pub async fn viewer_tokens_get_read_only_tools(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, token) = synced(&app, "viewer").await;
    let c = connect(&app, &token).await;
    let tools = c.list_all_tools().await.unwrap();
    let read_only: Vec<&str> = vault_mcp::TOOLS
        .iter()
        .filter(|t| t.read_only)
        .map(|t| t.name)
        .collect();
    let names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
    assert_eq!(names.len(), read_only.len(), "{names:?}");
    assert!(names.iter().all(|n| read_only.contains(&n.as_str())));
    let listed = ok(call(&c, "list_vaults", json!({})).await);
    assert_eq!(listed["vaults"][0]["read_only"], true);
    ok(call(&c, "read_note", json!({ "path": "notes/a.md" })).await);
    let (failed, refused) = call(&c, "write_note", json!({ "path": "x.md", "content": "x" })).await;
    assert!(failed, "{refused}");
    assert_eq!(refused["error"]["code"], "read_only");
    assert_eq!(
        app.get(&format!("/vaults/{vault}/head"), &editor)
            .await
            .body["rev"],
        3
    );
    let _ = c.cancel().await;
}

// R-3.13.5 R-3.13.4: a token reaches its own vaults only; an unsynced vault is refused.
pub async fn mcp_never_crosses_vaults(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, _, token) = synced(&app, "editor").await;
    let (_, stranger) = app.user("stranger@example.com").await;
    let other = app.vault(&stranger, "Other").await;
    app.write(
        &stranger,
        &other,
        ".allmend/config.toml",
        "name = \"Other\"\n",
        None,
    )
    .await
    .expect(201);
    app.write(&stranger, &other, "secret.md", "secret\n", None)
        .await
        .expect(201);
    let c = connect(&app, &token).await;
    let listed = ok(call(&c, "list_vaults", json!({})).await);
    assert_eq!(listed["vaults"].as_array().unwrap().len(), 1);
    assert_eq!(listed["vaults"][0]["id"], vault.to_string());
    let (failed, v) = call(
        &c,
        "read_note",
        json!({ "vault": other.to_string(), "path": "secret.md" }),
    )
    .await;
    assert!(failed);
    assert_eq!(v["error"]["code"], "not_found");
    let (failed, v) = call(
        &c,
        "write_note",
        json!({ "vault": other.to_string(), "path": "x.md", "content": "x" }),
    )
    .await;
    assert!(failed);
    assert_eq!(v["error"]["code"], "not_found");
    let _ = c.cancel().await;
    // A token whose only vault was never synced gets `vault_not_initialised`.
    let (_, solo) = app.user("solo@example.com").await;
    let empty = app.vault(&solo, "Empty").await;
    let token = app
        .agent_token(&solo, "bot", "editor", &[&empty])
        .await
        .expect(201);
    let c = connect(&app, token.body["token"].as_str().unwrap()).await;
    let (failed, v) = call(&c, "query_tasks", json!({})).await;
    assert!(failed);
    assert_eq!(v["error"]["code"], "vault_not_initialised");
    let _ = c.cancel().await;
}

// R-3.13.1 R-3.11.8: unauthenticated requests get the challenge; preflight needs no token.
pub async fn mcp_requires_a_bearer(ctx: Ctx) {
    let app = ctx
        .app("[cors]\nallowed_origins = [\"http://localhost:6274\"]")
        .await;
    let (_, _, token) = synced(&app, "editor").await;
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let json = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
    ];
    let r = app.send_with("POST", "/mcp", None, Some(body), &json).await;
    assert_eq!(r.status, 401);
    assert!(r.header("www-authenticate").unwrap().starts_with(
        "Bearer resource_metadata=\"http://localhost/.well-known/oauth-protected-resource/mcp\""
    ));
    let (_, device) = app.user("me@example.com").await;
    let r = app
        .send_with("POST", "/mcp", Some(&device), Some(body), &json)
        .await;
    assert_eq!(r.status, 401);
    assert!(
        r.header("www-authenticate")
            .unwrap()
            .contains("error=\"invalid_token\"")
    );
    let preflight = app
        .send_with(
            "OPTIONS",
            "/mcp",
            None,
            None,
            &[
                ("Origin", "http://localhost:6274"),
                ("Access-Control-Request-Method", "POST"),
                (
                    "Access-Control-Request-Headers",
                    "authorization, content-type, mcp-protocol-version",
                ),
            ],
        )
        .await;
    assert_eq!(preflight.status, 200, "{}", preflight.text);
    assert_eq!(
        preflight.header("access-control-allow-origin"),
        Some("http://localhost:6274")
    );
    // An origin that is not allowed is refused even with a token.
    let r = app
        .send_with(
            "POST",
            "/mcp",
            Some(&token),
            Some(body),
            &[json[0], json[1], ("Origin", "https://evil.example")],
        )
        .await;
    assert!(r.status >= 400, "{}", r.status);
    assert!(r.header("access-control-allow-origin").is_none());
}

// R-3.11.8 R-3.13.7: with a Host the server accepts, a browser request from an origin that is
// not allowed is refused for its Origin, and the allowed origin with a token gets the tools.
pub async fn mcp_refuses_a_disallowed_origin_for_its_origin(ctx: Ctx) {
    let app = ctx
        .app("[cors]\nallowed_origins = [\"http://localhost:6274\"]")
        .await;
    let (_, _, token) = synced(&app, "editor").await;
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
    let headers = |origin: &'static str| {
        [
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Host", "localhost"),
            ("Origin", origin),
        ]
    };
    let evil = app
        .send_with(
            "POST",
            "/mcp",
            Some(&token),
            Some(body),
            &headers("https://evil.example"),
        )
        .await;
    assert_eq!(evil.status, 403, "{}", evil.text);
    assert!(evil.text.to_lowercase().contains("origin"), "{}", evil.text);
    assert!(evil.header("access-control-allow-origin").is_none());
    let allowed = app
        .send_with(
            "POST",
            "/mcp",
            Some(&token),
            Some(body),
            &headers("http://localhost:6274"),
        )
        .await;
    assert_eq!(allowed.status, 200, "{}", allowed.text);
    assert_eq!(
        allowed.header("access-control-allow-origin"),
        Some("http://localhost:6274")
    );
}

// R-3.13.1: when the token cannot be checked (the account database is down), the answer is a
// 503 with Retry-After, not an invalid_token challenge that makes clients drop a valid token;
// the failure is logged once, with the request's trace id.
pub async fn mcp_answers_a_database_outage_with_503(ctx: Ctx) {
    let app = ctx.app("").await;
    let (_, _, token) = synced(&app, "editor").await;
    app.db.close().await;
    let r = app
        .send_with(
            "POST",
            "/mcp",
            Some(&token),
            Some(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#),
            &[
                ("Content-Type", "application/json"),
                ("Accept", "application/json, text/event-stream"),
            ],
        )
        .await;
    assert_eq!(r.status, 503, "{}", r.text);
    assert!(r.header("retry-after").is_some());
    assert!(
        r.header("www-authenticate").is_none(),
        "no invalid_token challenge"
    );
    let errors = crate::support::logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0]
            .text
            .contains("authenticating an MCP caller failed"),
        "{errors:#?}"
    );
    assert_eq!(errors[0].trace_id.as_deref(), r.header("x-trace-id"));
}

// E9: a store failure during an MCP tool call is logged once, with the trace id of the `/mcp`
// request that carried the call (tools run outside the request's task).
pub async fn mcp_store_failures_carry_the_request_s_trace_id(ctx: Ctx) {
    let fault = test_support::Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (_, _, token) = synced(&app, "editor").await;
    let trace = format!("{}{}", ctx.prefix, "a1".repeat(12));
    let c = connect_traced(&app, &token, &trace).await;
    ok(call(&c, "read_note", json!({ "path": "notes/a.md" })).await);
    fault.set_failing(true);
    let (failed, _) = call(
        &c,
        "write_note",
        json!({ "path": "late.md", "content": "x" }),
    )
    .await;
    fault.set_failing(false);
    assert!(failed, "the write fails while the store does");
    let errors = crate::support::logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(
        errors[0].trace_id.as_deref(),
        Some(trace.as_str()),
        "{errors:#?}"
    );
    let _ = c.cancel().await;
}

/// Asserts that exactly one error was logged since the last take, carrying `trace` and saying
/// `what`.
#[track_caller]
fn one_error(ctx: &Ctx, trace: &str, what: &str) {
    let errors = crate::support::logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].trace_id.as_deref(), Some(trace), "{errors:#?}");
    assert!(errors[0].text.contains(what), "{errors:#?}");
}

// E9: `list_vaults` reads each vault's settings from the store; a store failure there fails the
// call with `vault_error`, logged once with the request's trace id. So does a failure of the
// check whether the caller's vault is synced yet, before any tool runs.
pub async fn mcp_list_vaults_store_failures_are_logged_once(ctx: Ctx) {
    let fault = test_support::Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (_, _, token) = synced(&app, "editor").await;
    // First not checked yet (the store fails while the caller is resolved), then known to be
    // synced (it fails while the settings are read).
    let trace = format!("{}{}", ctx.prefix, "c3".repeat(12));
    let c = connect_traced(&app, &token, &trace).await;
    for _ in ["not checked yet", "known to be synced"] {
        fault.set_failing(true);
        let (failed, v) = call(&c, "list_vaults", json!({})).await;
        fault.set_failing(false);
        assert!(failed, "{v}");
        assert_eq!(v["error"]["code"], "vault_error", "{v}");
        one_error(&ctx, &trace, "reading the vault manifest for MCP failed");
        // Now known to be synced: next time the store fails while the settings are read.
        ok(call(&c, "list_vaults", json!({})).await);
    }
    let _ = c.cancel().await;
}

// E9: a synced `.allmend/config.toml` that does not parse fails `list_vaults` with
// `vault_error`, logged once; one deleted after the vault was known to be synced answers
// `vault_not_initialised`, which is no failure and logs nothing.
pub async fn mcp_list_vaults_reports_an_unreadable_or_missing_config(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, token) = synced(&app, "editor").await;
    let trace = format!("{}{}", ctx.prefix, "d4".repeat(12));
    let c = connect_traced(&app, &token, &trace).await;
    ok(call(&c, "list_vaults", json!({})).await);
    let good = "name = \"Team\"\ntimezone = \"UTC\"\n";
    let bad = "name = [unclosed\n";
    app.write(&editor, &vault, ".allmend/config.toml", bad, Some(good))
        .await
        .expect(201);
    let (failed, v) = call(&c, "list_vaults", json!({})).await;
    assert!(failed, "{v}");
    assert_eq!(v["error"]["code"], "vault_error", "{v}");
    one_error(&ctx, &trace, "the vault config cannot be read");
    app.push(
        &editor,
        &vault,
        json!([{ "op": "delete", "path": ".allmend/config.toml", "base_hash": crate::support::sha(bad) }]),
    )
    .await
    .expect(201);
    let (failed, v) = call(&c, "list_vaults", json!({})).await;
    assert!(failed, "{v}");
    assert_eq!(v["error"]["code"], "vault_not_initialised", "{v}");
    let errors = crate::support::logs::take(&ctx.prefix);
    assert!(errors.is_empty(), "{errors:#?}");
    let _ = c.cancel().await;
}

// A write the store committed is reported as done even when the mirror can't catch up right
// after it (a store read failing), so an agent never retries it and writes it twice.
pub async fn a_committed_write_succeeds_when_the_refresh_after_it_fails(ctx: Ctx) {
    let fault = test_support::Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx.app_via("", &fault.endpoint).await;
    let (vault, editor, token) = synced(&app, "editor").await;
    let trace = format!("{}{}", ctx.prefix, "b2".repeat(12));
    let c = connect_traced(&app, &token, &trace).await;
    ok(call(&c, "read_note", json!({ "path": "notes/a.md" })).await);
    let head = app
        .get(&format!("/vaults/{vault}/head"), &editor)
        .await
        .expect(200);
    // Reading the revision the write commits fails: the push writes it, the mirror's refresh
    // after the push can't read it.
    let next = head.body["rev"].as_u64().unwrap() + 1;
    fault.fail_requests_to(Some(&format!("GET *{next:012}.json")));
    ok(call(
        &c,
        "append_to_note",
        json!({ "path": "notes/a.md", "content": "- [ ] once" }),
    )
    .await);
    fault.fail_requests_to(None);
    let errors = crate::support::logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0].text.contains("refreshing the MCP mirror"),
        "{errors:#?}"
    );
    // Committed once, and the session sees it once the store answers again.
    let log = app
        .get(
            &format!("/vaults/{vault}/changes?since={}", head.body["rev"]),
            &editor,
        )
        .await
        .expect(200);
    assert_eq!(
        log.body["changes"].as_array().unwrap().len(),
        1,
        "{}",
        log.body
    );
    let text = ok(call(&c, "read_note", json!({ "path": "notes/a.md" })).await);
    assert_eq!(text.to_string().matches("once").count(), 1, "{text}");
    let _ = c.cancel().await;
}

// E9: a database failure while opening an MCP session (after the request was authenticated)
// is logged at error level once, where it becomes the tool error, with the request's trace id;
// so is a failure to list the caller's vaults.
pub async fn mcp_session_database_failures_are_logged_once(ctx: Ctx) {
    use allmend_server::mcp::{OpenError, Sessions};
    let app = ctx.app("").await;
    let (vault, _, token) = synced(&app, "editor").await;
    let Ok((allmend_server::token::TokenKind::Agent, hash)) = allmend_server::token::parse(&token)
    else {
        panic!("an agent token")
    };
    let agent = app
        .db
        .authenticate_agent(&hash, app.clock.now())
        .await
        .unwrap()
        .unwrap();
    let sessions = Sessions::new(
        app.state.clone(),
        allmend_server::config::McpConfig::default(),
    );
    // E9: a failed read of the vault itself is a failure, never a vault silently left out.
    sqlx::query("ALTER TABLE vaults RENAME COLUMN name TO name_gone")
        .execute(app.db.pool())
        .await
        .unwrap();
    assert!(sessions.vaults(&agent).await.is_err());
    sqlx::query("ALTER TABLE vaults RENAME COLUMN name_gone TO name")
        .execute(app.db.pool())
        .await
        .unwrap();
    assert_eq!(sessions.vaults(&agent).await.unwrap().len(), 1);
    app.db.close().await;
    assert!(matches!(
        sessions.session(&agent, &vault).await,
        Err(OpenError::Failed(_))
    ));
    let errors = crate::support::logs::take(&ctx.prefix);
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        errors[0]
            .text
            .contains("loading the MCP caller's role failed"),
        "{errors:#?}"
    );
}

// R-3.13.8 R-3.3.79: each MCP session is its own claim instance: one token's second session is
// refused a task the first claimed, a re-claim by the first is a no-op, and the server's copy
// commits the claim itself (no sync client to confirm with). The vault's `[agents.claude]
// claim` is not read on the server: the default `assigned` mode stands.
pub async fn mcp_sessions_are_claim_instances(ctx: Ctx) {
    let app = ctx.app("").await;
    let (vault, editor, token) = synced(&app, "editor").await;
    app.write(
        &editor,
        &vault,
        "Tasks.md",
        "# Tasks\n- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n- [ ] Free @id(t-free)\n",
        None,
    )
    .await
    .expect(201);
    let one = connect(&app, &token).await;
    let two = connect(&app, &token).await;
    let v = ok(call(&one, "claim_task", json!({ "id": "t-bugs" })).await);
    assert_eq!(v["claimed"], true, "{v}");
    assert_eq!(v["already"], false, "{v}");
    let v = ok(call(&one, "claim_task", json!({ "id": "t-bugs" })).await);
    assert_eq!(v["already"], true, "{v}");
    let (failed, e) = call(&two, "claim_task", json!({ "id": "t-bugs" })).await;
    assert!(failed, "{e}");
    let e = &e["error"];
    assert_eq!(e["code"], "claim_refused", "{e}");
    assert_eq!(e["data"]["hold"]["by"], json!(["agent:claude"]), "{e}");
    let instance = e["data"]["hold"]["instance"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(instance.starts_with("mcp-"), "{e}");
    // The instance is not the session id: ending "its" session as another session's caller
    // does not end session one, which still holds the task (R-3.13.8).
    let _ = app
        .send_with(
            "DELETE",
            "/mcp",
            Some(&token),
            None,
            &[
                ("Host", "127.0.0.1"),
                ("Mcp-Session-Id", &instance["mcp-".len()..]),
            ],
        )
        .await;
    let v = ok(call(&one, "claim_task", json!({ "id": "t-bugs" })).await);
    assert_eq!(v["already"], true, "{v}");
    let (_, e) = call(&two, "claim_task", json!({ "id": "t-bugs" })).await;
    assert_eq!(
        e["error"]["data"]["hold"]["instance"],
        json!(instance),
        "{e}"
    );
    let note = ok(call(&one, "read_note", json!({ "path": "Tasks.md" })).await);
    assert!(
        note["content"]
            .as_str()
            .unwrap()
            .contains("- [ ] Fix bug @status(In progress) @assign(agent:claude) @id(t-bugs)"),
        "{note}"
    );
    let (failed, e) = call(&two, "release_task", json!({ "id": "t-bugs" })).await;
    assert!(failed && e["error"]["code"] == "claim_refused", "{e}");
    let v = ok(call(&one, "release_task", json!({ "id": "t-bugs" })).await);
    assert_eq!(v["released"], true, "{v}");
    let (failed, e) = call(&one, "claim_task", json!({ "id": "t-free" })).await;
    assert!(
        failed && e["error"]["data"]["reason"] == "not_assigned",
        "{e}"
    );
    let _ = one.cancel().await;
    let _ = two.cancel().await;
}
