// SPDX-License-Identifier: AGPL-3.0-or-later
//! A vault's history archive over HTTP (R-3.8.24): export it from one server, import it into
//! another; and the operator's list of accounts (R-3.8.23).

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use tracing::Instrument as _;

use super::extract::{DeviceAuth, Query, VaultCaller, display_name};
use super::vaults::VaultBody;
use super::{ApiError, AppState};
use crate::authz::{Action, Role};
use crate::clock::rfc3339;
use crate::handle::Handle;
use crate::moving::{ARCHIVE_MEDIA_TYPE, ArchiveError, ImportError, Importer, Limits};

/// `GET /vaults/{vault_id}/export` → the vault's history archive (`application/x-ndjson`,
/// R-3.8.24), streamed, for any member who can read the vault (it holds nothing a pull doesn't).
pub(super) async fn export(
    State(state): State<AppState>,
    caller: VaultCaller,
) -> Result<Response, ApiError> {
    let grant = caller.authorize(Action::Read)?;
    let vault = state.db().vault(&grant).await?;
    let store = state.sync().history(&grant)?;
    let now = jiff::Timestamp::from_second(state.now()).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let lines = crate::moving::export(store, &vault.name, state.public_url(), now, None).await?;
    // A failure once the answer has begun can only cut it short (the importer then refuses
    // the archive as cut short); it is logged here, once (E9).
    let span = tracing::Span::current();
    let body = lines.map(move |line| {
        line.map_err(|e| {
            span.in_scope(|| tracing::error!(error = %e, "streaming an export failed"));
            std::io::Error::other(e)
        })
    });
    let mut response = axum::body::Body::from_stream(body).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(ARCHIVE_MEDIA_TYPE),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(disposition) = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}.allmend-history.jsonl\"",
        file_stem(&vault.name)
    )) {
        headers.insert(header::CONTENT_DISPOSITION, disposition);
    }
    Ok(response)
}

/// A file name's stem from a vault's name: its ASCII letters, digits, `-` and `_`, the rest as
/// `-`, at most 60; `vault` when nothing is left.
fn file_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(60)
        .collect();
    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        "vault".to_owned()
    } else {
        stem.to_owned()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ImportQuery {
    #[serde(default)]
    name: Option<String>,
}

/// `POST /vaults/import?name=` (body: a history archive) → 201 `{vault, head, squashed}`: a new
/// vault of the caller's account with the archive's files and history (R-3.8.24), named `name`
/// or as the archive says. `squashed` is the source revision the opening revisions stand for
/// (0 when every change was kept).
pub(super) async fn import(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Query(query): Query<ImportQuery>,
    body: axum::body::Body,
) -> Result<impl IntoResponse, ApiError> {
    let name = query.name.map(|n| display_name("name", &n)).transpose()?;
    let user = &auth.0.user;
    let who = Importer {
        user: user.id.clone(),
        handle: Handle::from_email(&user.email),
        device: Some(auth.0.device_id.clone()),
    };
    let limits = Limits {
        max_blob_bytes: state.inner.max_blob_bytes,
        snapshot_every: state.sync().snapshot_every(),
        max_history_bytes: state.inner.max_import_history_bytes,
        max_vaults: state.quotas().vaults_per_account,
    };
    // A few at a time: each holds its changes in memory while it reads the archive.
    let turn = std::sync::Arc::clone(&state.inner.imports)
        .acquire_owned()
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    // In a task of its own, so a request dropped part-way (a client gone, a shutdown's drain)
    // never stops the import before it has removed what it made; the body then ends with an
    // error, and the import is refused and cleaned up as any other.
    let task_state = state.clone();
    let span = tracing::Span::current();
    let imported = tokio::spawn(
        async move {
            let _turn = turn;
            crate::moving::import(
                task_state.db(),
                task_state.sync().store(),
                &who,
                name.as_deref(),
                body.into_data_stream(),
                limits,
                &task_state.inner.clock,
            )
            .await
        }
        .instrument(span),
    )
    .await
    .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))?;
    Ok((
        StatusCode::CREATED,
        axum::Json(serde_json::json!({
            "vault": VaultBody::new(&imported.vault, Role::Owner),
            "head": imported.head.get(),
            "squashed": imported.squashed.get(),
        })),
    ))
}

impl From<ImportError> for ApiError {
    fn from(e: ImportError) -> Self {
        match e {
            ImportError::Archive(ArchiveError::Invalid { line, detail }) => {
                Self::InvalidArchive { line, detail }
            }
            ImportError::Archive(ArchiveError::Incomplete(paths)) => Self::ArchiveIncomplete(paths),
            ImportError::HashMismatch(line) => Self::InvalidArchive {
                line: Some(line),
                detail: "a content does not match its hash".to_owned(),
            },
            ImportError::Body(detail) => Self::InvalidBody(detail),
            ImportError::TooLarge => Self::PayloadTooLarge,
            e @ ImportError::Abandoned => Self::Internal(e.to_string()),
            ImportError::Store(e) => e.into(),
            ImportError::Db(e) => e.into(),
        }
    }
}

/// An account as the operator's Server page shows it.
#[derive(Debug, Serialize)]
struct AccountBody {
    id: String,
    email: String,
    created_at: String,
    vaults_owned: i64,
    devices: i64,
    last_used_at: Option<String>,
}

/// `GET /server/accounts` → `{accounts: [{id, email, created_at, vaults_owned, devices,
/// last_used_at}]}`, oldest first, for the operator only (R-3.8.23); anyone else gets 404
/// `not_found`, as for a route that isn't there: an agent token too, rather than the
/// `user_token_required` that would say the route exists.
pub(super) async fn accounts(
    State(state): State<AppState>,
    auth: Result<DeviceAuth, ApiError>,
) -> Result<impl IntoResponse, ApiError> {
    let auth = auth.map_err(|e| match e {
        ApiError::UserTokenRequired => ApiError::NotFound,
        e => e,
    })?;
    if state.db().operator_id().await? != Some(auth.0.user.id.clone()) {
        return Err(ApiError::NotFound);
    }
    let accounts: Vec<AccountBody> = state
        .db()
        .list_accounts()
        .await?
        .into_iter()
        .map(|a| AccountBody {
            id: a.user.id.to_string(),
            email: a.user.email.as_str().to_owned(),
            created_at: rfc3339(a.user.created_at),
            vaults_owned: a.vaults_owned,
            devices: a.devices,
            last_used_at: a.last_used_at.map(rfc3339),
        })
        .collect();
    Ok(axum::Json(serde_json::json!({ "accounts": accounts })))
}

#[cfg(test)]
mod tests {
    use super::file_stem;

    #[test]
    fn a_vault_name_becomes_a_safe_file_stem() {
        assert_eq!(file_stem("Work notes"), "Work-notes");
        assert_eq!(file_stem("Ärger/\"x\""), "rger--x");
        assert_eq!(file_stem("日本"), "vault");
        assert_eq!(file_stem(&"a".repeat(80)).len(), 60);
    }
}
