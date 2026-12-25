// SPDX-License-Identifier: AGPL-3.0-or-later
//! MCP tools over `vault-core` (`docs/spec/03-agents-mcp-cli.md`, `docs/SPEC.md` 3.3.2).
//!
//! [`VaultService`] holds the tools over one open vault and knows nothing of MCP; [`McpServer`]
//! is the rmcp `ServerHandler` that exposes them, with resources and prompts, over any rmcp
//! transport: stdio here ([`serve_stdio`]), streamable HTTP when `allmend-server` mounts it. Every write
//! is attributed to `agent:<clientInfo.name>` (R-3.3.41).

mod args;
mod guide;
mod server;
mod service;

pub use guide::{GUIDE_CLI, GUIDE_URI, full_guide};
pub use server::{
    Caller, CallerVault, MODEL_META_KEY, McpServer, PROMPTS, Resolver, SharedSession, WORK_ON_TASK,
    actor_for, agent_details, dispatch, dispatch_with, meta_model, serve_stdio, set_model,
    tools_for, uri,
};
pub use service::{
    Confirm, Explain, TOOLS, ToolSpec, VaultService, claim, claim_at, claim_json, context_json,
    refused, release, release_json,
};

use serde::Serialize;
use serde_json::{Value, json};
use vault_core::paths::VaultPath;
use vault_core::vault::ContentHash;

/// A tool failure, returned to the agent as a tool error result with a stable `code`.
#[derive(Debug, Clone, PartialEq, Serialize, thiserror::Error)]
#[error("{code}: {message}")]
pub struct ToolError {
    /// `invalid_input`, `invalid_query`, `not_found`, `rev_mismatch`, `conflict`,
    /// `partial_write`, `read_only`, `unknown_tool` or `vault_error`; for claims
    /// `claim_refused` (R-3.3.79), `offline` and `sync_error` (R-3.4.30); `not_permitted` (an
    /// agent's undo or restore of another actor's change, R-3.10.42, or an edit or deletion of
    /// another author's comment, R-3.3.123) and `unavailable` (a
    /// version whose text history no longer has, R-3.10.41) (R-3.3.40).
    pub code: &'static str,
    /// What went wrong, in English.
    pub message: String,
    /// Details: for `rev_mismatch`, the note's `path`, current `rev` and `content`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl ToolError {
    /// An error with a code and message.
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// The same error with details.
    #[must_use]
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    /// The note changed since the agent read it (R-3.3.43): the current rev (`null` if the note
    /// does not exist) and content, so the agent can retry against them.
    #[must_use]
    pub fn rev_mismatch(
        path: &VaultPath,
        current: Option<&ContentHash>,
        content: Option<&str>,
    ) -> Self {
        Self::new(
            "rev_mismatch",
            format!("`{path}` changed since that rev; here is the current rev and content"),
        )
        .with_data(
            json!({ "path": path, "rev": current.map(ContentHash::to_hex), "content": content }),
        )
    }
}
