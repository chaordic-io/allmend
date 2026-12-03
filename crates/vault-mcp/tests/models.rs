// SPDX-License-Identifier: AGPL-3.0-or-later
//! The agent's client and model on its writes (R-3.3.111, R-3.3.112; docs/proposals/agent-models.md):
//! the client's `clientInfo` name and version recorded on every agent write, the model the
//! agent states with `set_model` (or the server's `--model` default), and scorecards by model
//! through `vault_stats` (R-3.2.47, R-3.3.114).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod common;

use std::{path::Path, sync::Arc};

use common::{err, ok};
use rmcp::model::Implementation;
use serde_json::{Value, json};
use vault_core::{
    history::{Actor, AgentDetails},
    ids::SeededIdGen,
    vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv},
};
use vault_mcp::{MODEL_META_KEY, McpServer, VaultService, agent_details, meta_model, set_model};

fn env(seed: u64) -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-12-02T10:00:00Z".parse::<jiff::Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(seed)),
    }
}

fn server(dir: &Path, read_only: bool) -> McpServer {
    Vault::init(
        Arc::new(NativeFs::new(dir)),
        VaultConfig::new("Models", "UTC"),
        &Actor::System,
        env(1),
    )
    .unwrap();
    let vault = Vault::open(Arc::new(NativeFs::new(dir)), env(2)).unwrap();
    McpServer::new(VaultService::new(vault), read_only)
}

/// The `agent` object of each record history has of `actor`, oldest first.
fn details_of(dir: &Path, actor: &str) -> Vec<Value> {
    std::fs::read_to_string(dir.join(".allmend/local/history/log.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["actor"] == actor)
        .map(|r| r.get("agent").cloned().unwrap_or(Value::Null))
        .collect()
}

/// The model each record history has of `actor` names, oldest first.
fn models_of(dir: &Path, actor: &str) -> Vec<Value> {
    details_of(dir, actor)
        .iter()
        .map(|d| d["model"].clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_112_the_client_is_recorded_and_the_model_once_stated() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let client = common::connect_to(server(dir, false), "claude-code").await;
    // Not stated yet: the client and its version only.
    ok(&client, "create_task", json!({ "text": "First" })).await;
    let v = ok(
        &client,
        "set_model",
        json!({ "model": "  claude-opus-4-5 " }),
    )
    .await;
    assert_eq!(
        v,
        json!({ "model": "claude-opus-4-5", "client": "claude-code", "client_version": "1.0" })
    );
    ok(&client, "create_task", json!({ "text": "Second" })).await;
    // Stated again: the newest holds.
    ok(
        &client,
        "set_model",
        json!({ "model": "claude-sonnet-4-5" }),
    )
    .await;
    ok(&client, "create_task", json!({ "text": "Third" })).await;
    assert_eq!(
        details_of(dir, "agent:claude-code"),
        [
            json!({ "client": "claude-code", "client_version": "1.0" }),
            json!({ "client": "claude-code", "client_version": "1.0", "model": "claude-opus-4-5" }),
            json!({ "client": "claude-code", "client_version": "1.0", "model": "claude-sonnet-4-5" }),
        ]
    );
    // Refused: no model, an empty one, another argument.
    for args in [
        json!({}),
        json!({ "model": " \t " }),
        json!({ "model": "m", "vault": "x" }),
    ] {
        assert_eq!(
            err(&client, "set_model", args).await["code"],
            "invalid_input"
        );
    }
    assert_eq!(
        err(&client, "set_model", json!({ "model": "" })).await["data"]["field"],
        "model"
    );
    client.cancel().await.unwrap();
}

/// A client `codex` of a server over `dir` whose default model is `configured`.
async fn configured_codex(dir: &Path) -> common::Client {
    let server = server(dir, false).with_model(Some("configured".into()));
    common::connect_to(server, "codex").await
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_112_the_server_s_model_holds_until_the_agent_states_its_own() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let client = configured_codex(dir).await;
    ok(&client, "create_task", json!({ "text": "One" })).await;
    ok(&client, "set_model", json!({ "model": "stated" })).await;
    ok(&client, "create_task", json!({ "text": "Two" })).await;
    let models = models_of(dir, "agent:codex");
    assert_eq!(models, [json!("configured"), json!("stated")]);
    client.cancel().await.unwrap();
}

/// A tool call whose request `_meta` carries `meta`.
async fn call_with_meta(client: &common::Client, name: &str, args: Value, meta: Value) -> Value {
    use rmcp::model::{CallToolRequestParams, MetaObject, RequestMetaObject};
    let (Value::Object(args), Value::Object(meta)) = (args, meta) else {
        panic!("objects")
    };
    let mut params = CallToolRequestParams::new(name.to_owned()).with_arguments(args);
    params.meta = Some(RequestMetaObject(MetaObject(meta)));
    let r = client.call_tool(params).await.unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
    r.structured_content.unwrap_or(Value::Null)
}

// R-3.3.112 (review question vault-mcp#1, assumed 2026-12-02, not confirmed): a request's `_meta`
// `app.allmend/model` is the model for that request only, over `set_model` and the default; a
// value that is not a string, or empty, counts as none.
#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_112_a_request_s_meta_model_wins_for_that_request() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let client = configured_codex(dir).await;
    let one = json!({ "text": "One" });
    call_with_meta(
        &client,
        "create_task",
        one,
        json!({ MODEL_META_KEY: " per-request " }),
    )
    .await;
    ok(&client, "create_task", json!({ "text": "Two" })).await;
    ok(&client, "set_model", json!({ "model": "stated" })).await;
    let three = json!({ "text": "Three" });
    call_with_meta(
        &client,
        "create_task",
        three,
        json!({ MODEL_META_KEY: "again" }),
    )
    .await;
    let four = json!({ "text": "Four" });
    call_with_meta(&client, "create_task", four, json!({ MODEL_META_KEY: 7 })).await;
    let five = json!({ "text": "Five" });
    call_with_meta(
        &client,
        "create_task",
        five,
        json!({ MODEL_META_KEY: "  " }),
    )
    .await;
    let models = models_of(dir, "agent:codex");
    assert_eq!(
        models,
        [
            json!("per-request"),
            json!("configured"),
            json!("again"),
            json!("stated"),
            json!("stated")
        ]
    );
    client.cancel().await.unwrap();
}

proptest::proptest! {
    // R-3.3.111, R-3.3.112: a `_meta` model is cleaned as any part: what comes out is what
    // `AgentDetails::part` makes of a string, and nothing of any other value.
    #[test]
    fn r_3_3_112_a_meta_model_is_a_cleaned_part(raw in ".{0,200}", n in proptest::num::i64::ANY) {
        let mut meta = serde_json::Map::new();
        meta.insert(MODEL_META_KEY.to_owned(), json!(raw));
        proptest::prop_assert_eq!(meta_model(&meta), AgentDetails::part(&raw));
        meta.insert(MODEL_META_KEY.to_owned(), json!(n));
        proptest::prop_assert_eq!(meta_model(&meta), None);
        proptest::prop_assert_eq!(meta_model(&serde_json::Map::new()), None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_112_set_model_is_offered_read_only_and_takes_no_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let client = common::connect_to(server(tmp.path(), true), "viewer").await;
    let tools = client.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "set_model").unwrap();
    assert_eq!(
        tool.annotations.as_ref().and_then(|a| a.read_only_hint),
        Some(true)
    );
    let props = tool.input_schema.get("properties").unwrap();
    assert!(props.get("model").is_some() && props.get("vault").is_none());
    ok(&client, "set_model", json!({ "model": "m" })).await;
    client.cancel().await.unwrap();
}

#[test]
fn r_3_3_111_only_an_agent_gets_details_and_unknown_parts_are_left_out() {
    let client = Implementation::new("claude-code", "2.1.3");
    let agent = Actor::Agent("claude".into());
    assert_eq!(
        agent_details(&agent, Some(&client), Some("opus")),
        Some(AgentDetails {
            client: Some("claude-code".into()),
            client_version: Some("2.1.3".into()),
            model: Some("opus".into()),
        })
    );
    assert_eq!(
        agent_details(&Actor::User("sam".into()), Some(&client), Some("opus")),
        None
    );
    assert_eq!(agent_details(&agent, None, None), None);
    assert_eq!(
        agent_details(&agent, Some(&Implementation::new("", " ")), Some("m")),
        Some(AgentDetails {
            model: Some("m".into()),
            ..AgentDetails::default()
        })
    );
    assert_eq!(set_model(json!({ "model": "x" })).unwrap(), "x");
    assert_eq!(set_model(Value::Null).unwrap_err().code, "invalid_input");
}

#[tokio::test(flavor = "multi_thread")]
async fn r_3_3_114_vault_stats_rows_by_model() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let client = common::connect_to(server(dir, false), "claude-code").await;
    ok(&client, "set_model", json!({ "model": "opus" })).await;
    ok(&client, "create_task", json!({ "text": "One" })).await;
    ok(&client, "set_model", json!({ "model": "sonnet" })).await;
    ok(&client, "create_task", json!({ "text": "Two" })).await;
    let v = ok(&client, "vault_stats", json!({ "kind": "agents" })).await;
    let rows = v["agents"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["models"], json!(["opus", "sonnet"]));
    assert_eq!(rows[0]["model"], Value::Null);
    let v = ok(
        &client,
        "vault_stats",
        json!({ "kind": "agents", "by": "model" }),
    )
    .await;
    let models: Vec<&Value> = v["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["model"])
        .collect();
    assert_eq!(models, [&json!("opus"), &json!("sonnet")]);
    let v = ok(
        &client,
        "vault_stats",
        json!({ "kind": "agents", "by": "client" }),
    )
    .await;
    assert_eq!(v["agents"][0]["client"], "claude-code");
    assert_eq!(v["agents"][0]["client_version"], "1.0");
    let v = ok(
        &client,
        "vault_stats",
        json!({ "kind": "agents", "model": "sonnet" }),
    )
    .await;
    assert_eq!(v["agents"][0]["changes"], 1);
    let e = err(
        &client,
        "vault_stats",
        json!({ "kind": "agents", "by": "vendor" }),
    )
    .await;
    assert_eq!(
        (e["code"].as_str(), e["data"]["field"].as_str()),
        (Some("invalid_input"), Some("by"))
    );
    client.cancel().await.unwrap();
}

#[test]
fn r_3_3_112_set_model_is_the_mcp_server_s_never_a_vault_tool() {
    // R-3.3.112: `set_model` is answered by the MCP server; a vault's service and `dispatch`
    // (allmend-server's tests and callers) refuse it rather than run another tool.
    let tmp = tempfile::tempdir().unwrap();
    let vault = Vault::init(
        Arc::new(NativeFs::new(tmp.path())),
        VaultConfig::new("Models", "UTC"),
        &Actor::System,
        env(1),
    )
    .unwrap();
    let service = VaultService::new(vault.clone());
    let agent = Actor::Agent("claude".into());
    let refused = service
        .call("set_model", json!({ "model": "m" }), &agent, false)
        .unwrap_err();
    assert_eq!(refused.code, "unknown_tool");
    let caller = vault_mcp::Caller {
        actor: agent,
        instance: None,
        vaults: vec![vault_mcp::CallerVault::open(
            "v".into(),
            "Models".into(),
            false,
            Arc::new(std::sync::Mutex::new(
                vault_core::session::Session::from_vault("Models", vault),
            )),
        )],
    };
    let refused = vault_mcp::dispatch(&caller, "set_model", json!({ "model": "m" })).unwrap_err();
    assert_eq!(refused.code, "unknown_tool");
}
