// SPDX-License-Identifier: AGPL-3.0-or-later
//! Liveness and readiness probes.

use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::response::IntoResponse;

use super::{ApiError, AppState};

/// `GET /healthz` → 200 `{status: "ok"}` while the process runs.
pub(super) async fn healthz() -> impl IntoResponse {
    axum::Json(serde_json::json!({ "status": "ok" }))
}

/// `GET /readyz` → 200 `{status: "ready"}` when the account database answers, else 503
/// `not_ready`. A lost database is logged at error level once, when it is lost, not on every probe.
pub(super) async fn readyz(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    match state.db().ping().await {
        Ok(()) => {
            if !state.inner.ready.swap(true, Ordering::Relaxed) {
                tracing::info!("account database reachable again");
            }
            Ok(axum::Json(serde_json::json!({ "status": "ready" })))
        }
        Err(e) => {
            if state.inner.ready.swap(false, Ordering::Relaxed) {
                tracing::error!(error = %e, "account database unreachable");
            }
            Err(ApiError::NotReady)
        }
    }
}
