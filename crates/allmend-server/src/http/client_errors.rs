// SPDX-License-Identifier: AGPL-3.0-or-later
//! `POST /client-errors` (R-3.8.18): an app's internal errors, reported to the server it syncs
//! with so they reach the operator's logs and metrics (E9; decision
//! 2026-11-27-internal-client-errors-are-reported-through-a-platform-port).

use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;

use super::extract::{DeviceAuth, Json};
use super::{ApiError, AppState};

/// The longest `detail` kept, in characters (as the desktop log keeps it); the rest is cut.
pub const DETAIL_MAX_CHARS: usize = 2000;

/// The platforms an app reports from; anything else is refused, so the metric's `platform`
/// label has these values only.
pub const PLATFORMS: [&str; 6] = ["linux", "macos", "windows", "web", "ios", "android"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ClientErrorRequest {
    code: String,
    operation: String,
    detail: String,
    app_version: String,
    platform: String,
}

/// The error codes an app reports (R-3.6.35: only `internal`); the metric's `code` label has
/// these values and `other` only, so a client cannot make new metric series (assumed
/// 2026-12-22, not confirmed).
pub const KNOWN_CODES: [&str; 1] = ["internal"];

/// The `code` label a reported code is counted under: itself when known, else `other` (the
/// exact code is in the log line).
fn metric_code(code: &str) -> &'static str {
    KNOWN_CODES
        .iter()
        .find(|known| **known == code)
        .copied()
        .unwrap_or("other")
}

/// A short identifier: 1 to 64 ASCII letters, digits, `_`, `.`, `:` or `-`.
fn is_identifier(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
}

/// `detail` without control characters other than newlines and tabs, cut to
/// [`DETAIL_MAX_CHARS`] characters.
fn clean_detail(detail: &str) -> String {
    detail
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(DETAIL_MAX_CHARS)
        .collect()
}

/// `POST /client-errors` `{code, operation, detail, app_version, platform}` → 204. Signed in as
/// a device (token or the web app's cookie); limited per device. Logged once at error level with
/// the request's trace id, and counted by platform and code.
pub(super) async fn report(
    State(state): State<AppState>,
    auth: DeviceAuth,
    Json(body): Json<ClientErrorRequest>,
) -> Result<StatusCode, ApiError> {
    AppState::limit(
        &state.inner.limits.client_errors,
        &format!("device:{}", auth.0.device_id),
    )
    .await?;
    let invalid = |field| ApiError::Validation {
        field,
        detail: "must be 1 to 64 letters, digits or _ . : -",
    };
    if !is_identifier(&body.code) {
        return Err(invalid("code"));
    }
    if !is_identifier(&body.operation) {
        return Err(invalid("operation"));
    }
    if !is_identifier(&body.app_version) {
        return Err(invalid("app_version"));
    }
    let Some(platform) = PLATFORMS.iter().find(|p| **p == body.platform) else {
        return Err(ApiError::Validation {
            field: "platform",
            detail: "must be linux, macos, windows, web, ios or android",
        });
    };
    let detail = clean_detail(&body.detail);
    // A failure in an app, reported where it was handled: the one error log for it (E9). Its
    // free text can name the user's notes, so it is logged at debug only, off unless the
    // operator turns it on; the trace id links the report to the app's own log, which keeps
    // the full detail (assumed 2026-12-22, not confirmed).
    tracing::error!(
        code = %body.code,
        operation = %body.operation,
        platform = %platform,
        app_version = %body.app_version,
        device_id = %auth.0.device_id,
        "client error reported"
    );
    tracing::debug!(detail = %detail, "client error detail");
    state
        .inner
        .metrics
        .client_error(platform, metric_code(&body.code));
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn identifiers_are_short_and_plain() {
        for ok in ["internal", "queryTasks", "0.1.6", "sync:round", "a-b_c"] {
            assert!(is_identifier(ok), "{ok}");
        }
        for bad in ["", "two words", "naïve", "a/b", &"x".repeat(65), "a\nb"] {
            assert!(!is_identifier(bad), "{bad:?}");
        }
    }

    // R-3.8.18 (assumed 2026-12-22, not confirmed): known codes are counted as themselves,
    // every other one as `other`.
    #[test]
    fn only_known_codes_become_metric_labels() {
        assert_eq!(metric_code("internal"), "internal");
        for other in ["queryTasks", "Internal", "other", "x"] {
            assert_eq!(metric_code(other), "other", "{other}");
        }
    }

    #[test]
    fn a_detail_is_cut_and_loses_control_characters() {
        assert_eq!(
            clean_detail("line\none\ttab\u{1b}[31m"),
            "line\none\ttab[31m"
        );
        assert_eq!(
            clean_detail(&"é".repeat(3000)).chars().count(),
            DETAIL_MAX_CHARS
        );
    }

    proptest! {
        // R-3.8.18: whatever an app sends, the logged detail is at most 2,000 characters, with
        // no control character but newline and tab, and a prefix of what was sent otherwise.
        #[test]
        fn a_cleaned_detail_is_short_and_plain(detail in any::<String>()) {
            let clean = clean_detail(&detail);
            prop_assert!(clean.chars().count() <= DETAIL_MAX_CHARS);
            prop_assert!(clean.chars().all(|c| !c.is_control() || c == '\n' || c == '\t'));
            let kept: String = detail
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .collect();
            prop_assert!(kept.starts_with(&clean));
        }

        // Whatever code an app sends, the metric's label is one of a fixed few.
        #[test]
        fn a_metric_code_is_from_a_closed_set(code in "[A-Za-z0-9_.:-]{1,64}") {
            let label = metric_code(&code);
            prop_assert!(label == "other" || KNOWN_CODES.contains(&label));
            prop_assert_eq!(label == "other", !KNOWN_CODES.contains(&code.as_str()));
        }
    }
}
