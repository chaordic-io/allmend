// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared by the MCP tests: an in-process client connected to a server over a pipe.

use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;
use vault_core::ids::SeededIdGen;
use vault_core::vault::{ManualClock, VaultEnv};
use vault_mcp::McpServer;

/// A connected client.
pub type Client = RunningService<RoleClient, ClientConfig>;

/// Serves `server` over an in-memory pipe and connects a client calling itself `client_name`.
pub async fn connect_to(server: McpServer, client_name: &str) -> Client {
    let (server_io, client_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let running = server.serve(server_io).await.unwrap();
        let _ = running.waiting().await;
    });
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(client_name, "1.0"),
    )
    .serve(client_io)
    .await
    .unwrap()
}

/// Calls a tool; returns whether it failed and its structured result.
#[allow(dead_code)] // every test binary includes this module; not every one calls each helper
pub async fn call(client: &Client, name: &str, args: Value) -> (bool, Value) {
    let Value::Object(map) = args else {
        panic!("arguments must be an object")
    };
    let r = client
        .call_tool(CallToolRequestParams::new(name.to_owned()).with_arguments(map))
        .await
        .unwrap();
    (
        r.is_error == Some(true),
        r.structured_content.unwrap_or(Value::Null),
    )
}

/// Calls a tool that must succeed; its result.
#[allow(dead_code)] // every test binary includes this module; not every one calls each helper
pub async fn ok(client: &Client, name: &str, args: Value) -> Value {
    let (failed, v) = call(client, name, args).await;
    assert!(!failed, "{name} failed: {v}");
    v
}

/// Calls a tool that must fail; its `error`.
#[allow(dead_code)] // every test binary includes this module; not every one calls each helper
pub async fn err(client: &Client, name: &str, args: Value) -> Value {
    let (failed, v) = call(client, name, args).await;
    assert!(failed, "{name} should fail: {v}");
    v["error"].clone()
}

/// A vault's environment for a test: a clock standing at `now` (RFC 3339) and ids from `seed`.
#[allow(dead_code)] // every test binary includes this module; not every one calls each helper
pub fn env_at(now: &str, seed: u64) -> VaultEnv {
    VaultEnv {
        clock: std::sync::Arc::new(ManualClock::new(now.parse::<jiff::Timestamp>().unwrap())),
        id_gen: Box::new(SeededIdGen::new(seed)),
    }
}
