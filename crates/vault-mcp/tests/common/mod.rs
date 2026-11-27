//! Shared by the MCP tests: an in-process client connected to a server over a pipe.

use rmcp::model::{ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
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
