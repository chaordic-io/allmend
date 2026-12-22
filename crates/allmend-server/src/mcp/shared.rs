// SPDX-License-Identifier: AGPL-3.0-or-later
//! MCP sessions any replica takes over (R-3.13.9, docs/proposals/app-sync.md §3.18): rmcp keeps
//! a session's handler in the memory of the replica that runs it, and asks this store for the
//! session's `initialize` parameters when a request names a session it does not have (another
//! replica made it, or this one restarted or let it idle out), then replays the handshake. So
//! `/mcp` needs no sticky routing, and a session ends only when its client ends it or it goes
//! unused for [`crate::db::MCP_SESSION_KEEP_SECS`].

use std::future::Future;
use std::pin::Pin;

use rmcp::transport::streamable_http_server::session::{
    SessionState, SessionStore, SessionStoreError,
};

use crate::http::AppState;

/// The account database as rmcp's session store.
#[derive(Debug, Clone)]
pub struct DbSessionStore {
    state: AppState,
}

impl DbSessionStore {
    /// The store of this server's account database.
    #[must_use]
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    /// A session's state, when it is known (and marks it used).
    ///
    /// # Errors
    /// Database failures, and stored parameters that are not `initialize` parameters. Not
    /// logged here: rmcp logs a failed restore once, where it answers it.
    pub async fn load_state(&self, id: &str) -> Result<Option<SessionState>, SessionStoreError> {
        let Some(init) = self
            .state
            .database()
            .take_mcp_session(id, self.state.now_secs())
            .await?
        else {
            return Ok(None);
        };
        Ok(Some(SessionState::new(serde_json::from_str(&init)?)))
    }

    /// Keeps a new session's state.
    ///
    /// # Errors
    /// Database failures, logged here (rmcp only warns): a session the other replicas cannot
    /// take over is a failed dependency, though this replica goes on serving it.
    pub async fn store_state(
        &self,
        id: &str,
        state: &SessionState,
    ) -> Result<(), SessionStoreError> {
        let init = serde_json::to_string(&state.initialize_params)?;
        self.state
            .database()
            .put_mcp_session(id, &init, self.state.now_secs())
            .await
            .inspect_err(|e| tracing::error!(error = %e, "keeping an MCP session failed"))?;
        Ok(())
    }

    /// Forgets a session its client ended.
    ///
    /// # Errors
    /// Database failures, logged here (rmcp only warns).
    pub async fn delete_state(&self, id: &str) -> Result<(), SessionStoreError> {
        self.state
            .database()
            .delete_mcp_session(id)
            .await
            .inspect_err(|e| tracing::error!(error = %e, "forgetting an MCP session failed"))?;
        Ok(())
    }
}

/// A boxed future, as rmcp's `async_trait` trait has its methods return.
type Boxed<'a, T> = Pin<Box<dyn Future<Output = Result<T, SessionStoreError>> + Send + 'a>>;

// rmcp declares the trait with `async_trait`; its methods are written out here as the boxed
// futures that macro makes, so this crate needs no dependency on it.
impl SessionStore for DbSessionStore {
    fn load<'a, 'b, 'f>(&'a self, session_id: &'b str) -> Boxed<'f, Option<SessionState>>
    where
        'a: 'f,
        'b: 'f,
        Self: 'f,
    {
        Box::pin(self.load_state(session_id))
    }

    fn store<'a, 'b, 'c, 'f>(
        &'a self,
        session_id: &'b str,
        state: &'c SessionState,
    ) -> Boxed<'f, ()>
    where
        'a: 'f,
        'b: 'f,
        'c: 'f,
        Self: 'f,
    {
        Box::pin(self.store_state(session_id, state))
    }

    fn delete<'a, 'b, 'f>(&'a self, session_id: &'b str) -> Boxed<'f, ()>
    where
        'a: 'f,
        'b: 'f,
        Self: 'f,
    {
        Box::pin(self.delete_state(session_id))
    }
}
