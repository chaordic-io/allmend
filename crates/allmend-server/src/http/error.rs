// SPDX-License-Identifier: AGPL-3.0-or-later
//! API errors as problem+json (RFC 9457) with a stable `code` and the request's `trace_id`
//! (docs/SPEC.md section 5 "Error shapes", R-3.8.11).
//!
//! `code` is the contract: clients branch on it and show their own localised text. `title` and
//! `detail` are English hints for developers.

use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::authz::{Denied, InviteRefusal};
use crate::db::{DbError, StoreError};
use crate::password::HashError;
use crate::telemetry::current_trace_id;

/// The media type of error bodies.
pub const PROBLEM_JSON: &str = "application/problem+json";

/// Everything a request can fail with.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    /// No valid token was presented.
    #[error("unauthenticated")]
    Unauthenticated,
    /// An agent or invite token was presented where a signed-in user is required.
    #[error("user token required")]
    UserTokenRequired,
    /// A state-changing request signed in by the session cookie without the
    /// `X-Allmend-Client: web` header (R-3.8.17): a guard against cross-site requests.
    #[error("client header required")]
    ClientHeaderRequired,
    /// The caller may see the vault but not do this.
    #[error("forbidden")]
    Forbidden,
    /// No such resource, or one the caller may not know about.
    #[error("not found")]
    NotFound,
    /// The method is not allowed on this path.
    #[error("method not allowed")]
    MethodNotAllowed,
    /// A field is invalid.
    #[error("validation failed: {field}")]
    Validation {
        /// The field.
        field: &'static str,
        /// What is wrong, in English.
        detail: &'static str,
    },
    /// The body is not the JSON this endpoint takes.
    #[error("invalid body: {0}")]
    InvalidBody(String),
    /// A history archive is malformed (R-3.8.24): what, and the line when it is about one.
    #[error("invalid archive: {detail}")]
    InvalidArchive {
        /// The line (1-based), if the problem is in one.
        line: Option<u64>,
        /// What is wrong, in English.
        detail: String,
    },
    /// A history archive lacks the current content of these files (R-3.8.24).
    #[error("archive incomplete: {} file(s)", .0.len())]
    ArchiveIncomplete(Vec<String>),
    /// Sign-up is closed on this server.
    #[error("sign-up closed")]
    SignupClosed,
    /// The email belongs to another account.
    #[error("email taken")]
    EmailTaken,
    /// Wrong email or password (the two are never told apart).
    #[error("invalid credentials")]
    InvalidCredentials,
    /// The handle is taken in this vault.
    #[error("handle taken")]
    HandleTaken,
    /// The caller has an active agent token with this name.
    #[error("token name taken")]
    TokenNameTaken,
    /// The change would leave the vault without an owner.
    #[error("last owner")]
    LastOwner,
    /// The change would leave the server without an operator (R-3.8.23).
    #[error("last operator")]
    LastOperator,
    /// The member is the vault's account owner: transfer the vault first (R-3.8.15).
    #[error("account owner")]
    AccountOwner,
    /// Already a member.
    #[error("already a member")]
    AlreadyMember,
    /// An open invite exists for this address.
    #[error("invite pending")]
    InvitePending,
    /// The invite is unknown, used or revoked.
    #[error("invite not found")]
    InviteNotFound,
    /// The invite has expired.
    #[error("invite expired")]
    InviteExpired,
    /// The invite is for another email address.
    #[error("invite for another account")]
    InviteWrongAccount,
    /// A quota of `[hosted]` would be passed (R-3.8.21): which, and its limit.
    #[error("quota exceeded")]
    QuotaExceeded(crate::db::Quota, u64),
    /// Too many requests; retry after the duration.
    #[error("rate limited")]
    RateLimited(Duration),
    /// A dependency is not ready (`/readyz`).
    #[error("not ready")]
    NotReady,
    /// Some ops' base hashes do not match the head; `conflicts` lists them (R-3.9.3).
    #[error("{} conflicting op(s)", .0.len())]
    CasConflict(Vec<vault_store::OpConflict>),
    /// The change writes blobs that are not uploaded; `missing` lists them.
    #[error("{} blob(s) missing", .0.len())]
    BlobsMissing(Vec<vault_store::BlobHash>),
    /// The uploaded content does not hash to the address it was sent to.
    #[error("blob hash mismatch")]
    BlobHashMismatch,
    /// A path the change creates is not allowed (`path` names it, `detail` the rule).
    #[error("invalid path {path}")]
    InvalidPath {
        /// The path.
        path: String,
        /// The rule it breaks.
        reason: String,
    },
    /// The vault store cannot be reached: a failed dependency, logged at error level once.
    #[error("vault store unavailable: {0}")]
    StoreUnavailable(String),
    /// The body is larger than this endpoint takes.
    #[error("payload too large")]
    PayloadTooLarge,
    /// Other writers kept taking the next revision; retry.
    #[error("vault store contended")]
    StoreContended,
    /// A real failure: logged at error level once, here, and answered with a generic body.
    #[error("internal error: {0}")]
    Internal(String),
}

impl ApiError {
    /// The HTTP status.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Unauthenticated | Self::InvalidCredentials => StatusCode::UNAUTHORIZED,
            Self::UserTokenRequired
            | Self::ClientHeaderRequired
            | Self::Forbidden
            | Self::SignupClosed
            | Self::InviteWrongAccount
            | Self::QuotaExceeded(..) => StatusCode::FORBIDDEN,
            Self::NotFound | Self::InviteNotFound => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::InvalidBody(_) => StatusCode::BAD_REQUEST,
            Self::EmailTaken
            | Self::HandleTaken
            | Self::TokenNameTaken
            | Self::LastOwner
            | Self::LastOperator
            | Self::AccountOwner
            | Self::AlreadyMember
            | Self::InvitePending
            | Self::CasConflict(_) => StatusCode::CONFLICT,
            Self::InviteExpired => StatusCode::GONE,
            Self::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,

            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Validation { .. }
            | Self::InvalidArchive { .. }
            | Self::ArchiveIncomplete(_)
            | Self::BlobsMissing(_)
            | Self::BlobHashMismatch
            | Self::InvalidPath { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            Self::NotReady | Self::StoreUnavailable(_) | Self::StoreContended => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// The stable, language-neutral code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthenticated => "unauthenticated",
            Self::UserTokenRequired => "user_token_required",
            Self::ClientHeaderRequired => "client_header_required",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::Validation { .. } => "validation_failed",
            Self::InvalidBody(_) => "invalid_body",
            Self::InvalidArchive { .. } => "invalid_archive",
            Self::ArchiveIncomplete(_) => "archive_incomplete",
            Self::SignupClosed => "signup_closed",
            Self::EmailTaken => "email_taken",
            Self::InvalidCredentials => "invalid_credentials",
            Self::HandleTaken => "handle_taken",
            Self::TokenNameTaken => "token_name_taken",
            Self::LastOwner => "last_owner",
            Self::LastOperator => "last_operator",
            Self::AccountOwner => "account_owner",
            Self::AlreadyMember => "already_member",
            Self::InvitePending => "invite_pending",
            Self::InviteNotFound => "invite_not_found",
            Self::InviteExpired => "invite_expired",
            Self::InviteWrongAccount => "invite_wrong_account",
            Self::QuotaExceeded(..) => "quota_exceeded",
            Self::RateLimited(_) => "rate_limited",
            Self::NotReady => "not_ready",
            Self::CasConflict(_) => "cas_conflict",
            Self::PayloadTooLarge => "payload_too_large",
            Self::BlobsMissing(_) => "blobs_missing",
            Self::BlobHashMismatch => "blob_hash_mismatch",
            Self::InvalidPath { .. } => "invalid_path",
            Self::StoreUnavailable(_) => "store_unavailable",
            Self::StoreContended => "store_contended",
            Self::Internal(_) => "internal",
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Self::Unauthenticated => "A valid device token is required.",
            Self::UserTokenRequired => "This endpoint needs a signed-in user, not an agent token.",
            Self::ClientHeaderRequired => {
                "A request signed in by the session cookie needs the X-Allmend-Client header."
            }
            Self::Forbidden => "Your role in this vault does not allow this.",
            Self::NotFound => "Not found.",
            Self::MethodNotAllowed => "Method not allowed.",
            Self::Validation { .. } => "A field is invalid.",
            Self::InvalidBody(_) => "The request body is not valid JSON for this endpoint.",
            Self::InvalidArchive { .. } => "This is not a history archive this server reads.",
            Self::ArchiveIncomplete(_) => {
                "The archive lacks the current content of some files; export it again."
            }
            Self::SignupClosed => "Sign-up is closed on this server.",
            Self::EmailTaken => "An account with this email exists.",
            Self::InvalidCredentials => "Wrong email or password.",
            Self::HandleTaken => "This handle is taken in this vault.",
            Self::TokenNameTaken => "You already have an active agent token with this name.",
            Self::LastOwner => "A vault needs at least one owner.",
            Self::LastOperator => "The server needs at least one operator.",
            Self::AccountOwner => {
                "This owner holds the vault's account; transfer the vault to another owner first."
            }
            Self::AlreadyMember => "Already a member of this vault.",
            Self::InvitePending => "An open invite for this email exists.",
            Self::InviteNotFound => "This invite does not exist, was used or was revoked.",
            Self::InviteExpired => "This invite has expired.",
            Self::InviteWrongAccount => "This invite is for another email address.",
            Self::QuotaExceeded(..) => "This would pass a quota of this server.",
            Self::RateLimited(_) => "Too many requests.",
            Self::NotReady => "Not ready.",
            Self::PayloadTooLarge => "The body is too large.",
            Self::CasConflict(_) => {
                "Some files changed since your base; pull, merge and push again."
            }
            Self::BlobsMissing(_) => "Upload the missing blobs first.",
            Self::BlobHashMismatch => "The content does not match its hash.",
            Self::InvalidPath { .. } => "A path is not allowed in a vault.",
            Self::StoreUnavailable(_) => "The vault store is unavailable; retry later.",
            Self::StoreContended => "The vault is busy; retry.",
            Self::Internal(_) => "Something went wrong on the server.",
        }
    }
}

#[derive(Serialize)]
struct Problem<'a> {
    #[serde(rename = "type")]
    kind: String,
    title: &'a str,
    status: u16,
    code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace_id: Option<String>,
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let code = self.code();
        if let Self::Internal(error) | Self::StoreUnavailable(error) = &self {
            // The one place a request failure is logged at error level.
            tracing::error!(code, error = %error, "request failed");
        } else {
            tracing::debug!(code, status = status.as_u16(), "request refused");
        }
        let (detail, field) = match &self {
            Self::Validation { field, detail } => (Some((*detail).to_owned()), Some(*field)),
            Self::InvalidBody(detail) | Self::InvalidArchive { detail, .. } => {
                (Some(detail.clone()), None)
            }
            Self::InvalidPath { reason, .. } => (Some(reason.clone()), None),
            _ => (None, None),
        };
        let extra = self.extra();
        let problem = Problem {
            kind: format!("urn:allmend:problem:{code}"),
            title: self.title(),
            status: status.as_u16(),
            code,
            detail,
            field,
            trace_id: current_trace_id().map(|t| t.to_string()),
            extra,
        };
        let body = serde_json::to_vec(&problem).unwrap_or_default();
        let mut response = (status, body).into_response();
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        match &self {
            Self::Unauthenticated => {
                headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            Self::StoreContended => {
                headers.insert(header::RETRY_AFTER, HeaderValue::from(1_u64));
            }
            Self::RateLimited(wait) => {
                let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
                headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds.max(1)));
            }
            _ => {}
        }
        response
    }
}

impl ApiError {
    /// The machine-readable details some problems carry.
    fn extra(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut extra = serde_json::Map::new();
        match self {
            Self::CasConflict(conflicts) => {
                let list = conflicts
                    .iter()
                    .map(|c| {
                        serde_json::json!({
                            "path": c.path.as_str(),
                            "expected": c.expected.map(|h| h.to_string()),
                            "found": c.found.map(|h| h.to_string()),
                        })
                    })
                    .collect();
                extra.insert("conflicts".to_owned(), serde_json::Value::Array(list));
            }
            Self::BlobsMissing(hashes) => {
                let list = hashes
                    .iter()
                    .map(|h| serde_json::Value::String(h.to_string()))
                    .collect();
                extra.insert("missing".to_owned(), serde_json::Value::Array(list));
            }
            Self::InvalidPath { path, .. } => {
                extra.insert("path".to_owned(), serde_json::Value::String(path.clone()));
            }
            Self::InvalidArchive {
                line: Some(line), ..
            } => {
                extra.insert("line".to_owned(), (*line).into());
            }
            Self::ArchiveIncomplete(paths) => {
                let list = paths.iter().map(|p| p.as_str().into()).collect();
                extra.insert("paths".to_owned(), serde_json::Value::Array(list));
            }
            Self::QuotaExceeded(quota, limit) => {
                extra.insert("quota".to_owned(), quota.as_str().into());
                extra.insert("limit".to_owned(), (*limit).into());
            }
            _ => {}
        }
        extra
    }
}

impl From<vault_store::StoreError> for ApiError {
    fn from(e: vault_store::StoreError) -> Self {
        use vault_store::StoreError as S;
        match e {
            S::Backend(_) => Self::StoreUnavailable(e.to_string()),
            S::BlobNotFound { .. } | S::RevNotFound { .. } => Self::NotFound,
            S::MissingBlobs { hashes } => Self::BlobsMissing(hashes),
            S::BlobHashMismatch { .. } => Self::BlobHashMismatch,
            // Anything else is a broken invariant (a vault without its store data, corruption).
            e => Self::Internal(e.to_string()),
        }
    }
}

impl From<crate::sync::SyncError> for ApiError {
    fn from(e: crate::sync::SyncError) -> Self {
        match e {
            crate::sync::SyncError::Store(e) => e.into(),
            crate::sync::SyncError::WrongGrant(e) => Self::Internal(e.to_string()),
            crate::sync::SyncError::Account(e) => e.into(),
        }
    }
}

impl From<crate::sync::PushError> for ApiError {
    fn from(e: crate::sync::PushError) -> Self {
        use crate::sync::PushError as P;
        match e {
            P::Conflicts(c) => Self::CasConflict(c),
            P::MissingBlobs(h) => Self::BlobsMissing(h),
            P::InvalidPath { path, reason } => Self::InvalidPath { path, reason },
            P::Invalid(detail) => Self::InvalidBody(detail),
            P::IdReused => Self::Validation {
                field: "client_change_id",
                detail: "a recent change has this id but other ops",
            },
            P::Busy => Self::StoreContended,
            P::Store(e) => e.into(),
            P::WrongGrant(a) => Self::Internal(format!("grant for {a:?} used to push")),
        }
    }
}

impl From<Denied> for ApiError {
    fn from(d: Denied) -> Self {
        match d {
            Denied::NotFound => Self::NotFound,
            Denied::Forbidden => Self::Forbidden,
        }
    }
}

impl From<InviteRefusal> for ApiError {
    fn from(r: InviteRefusal) -> Self {
        match r {
            InviteRefusal::Closed => Self::InviteNotFound,
            InviteRefusal::Expired => Self::InviteExpired,
            InviteRefusal::WrongAccount => Self::InviteWrongAccount,
            InviteRefusal::AlreadyMember => Self::AlreadyMember,
        }
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<HashError> for ApiError {
    fn from(e: HashError) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::EmailTaken => Self::EmailTaken,
            StoreError::HandleTaken => Self::HandleTaken,
            StoreError::TokenNameTaken => Self::TokenNameTaken,
            StoreError::NotFound | StoreError::CodeReplayed => Self::NotFound,
            StoreError::LastOwner => Self::LastOwner,
            StoreError::LastOperator => Self::LastOperator,
            StoreError::AccountOwner => Self::AccountOwner,
            StoreError::OwnAccount => Self::Forbidden,
            StoreError::NotAnOwner => Self::Validation {
                field: "user_id",
                detail: "an owner of the vault",
            },
            StoreError::AlreadyMember => Self::AlreadyMember,
            StoreError::InvitePending => Self::InvitePending,
            StoreError::QuotaExceeded { quota, limit } => Self::QuotaExceeded(quota, limit),
            StoreError::Denied(d) => d.into(),
            StoreError::Db(e) => e.into(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    // R-3.8.11: every code is distinct and every status is a client or server error.
    #[test]
    fn codes_are_unique_and_statuses_are_errors() {
        let all = [
            ApiError::Unauthenticated,
            ApiError::UserTokenRequired,
            ApiError::ClientHeaderRequired,
            ApiError::Forbidden,
            ApiError::NotFound,
            ApiError::MethodNotAllowed,
            ApiError::Validation {
                field: "f",
                detail: "d",
            },
            ApiError::InvalidBody(String::new()),
            ApiError::SignupClosed,
            ApiError::EmailTaken,
            ApiError::InvalidCredentials,
            ApiError::HandleTaken,
            ApiError::TokenNameTaken,
            ApiError::LastOwner,
            ApiError::LastOperator,
            ApiError::AccountOwner,
            ApiError::AlreadyMember,
            ApiError::InvitePending,
            ApiError::InviteNotFound,
            ApiError::InviteExpired,
            ApiError::InviteWrongAccount,
            ApiError::QuotaExceeded(crate::db::Quota::MembersPerVault, 1),
            ApiError::RateLimited(Duration::from_millis(1500)),
            ApiError::CasConflict(Vec::new()),
            ApiError::BlobsMissing(Vec::new()),
            ApiError::BlobHashMismatch,
            ApiError::InvalidPath {
                path: String::new(),
                reason: String::new(),
            },
            ApiError::StoreUnavailable(String::new()),
            ApiError::StoreContended,
            ApiError::PayloadTooLarge,
            ApiError::NotReady,
            ApiError::Internal(String::new()),
        ];
        let mut codes: Vec<_> = all.iter().map(ApiError::code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        for e in &all {
            assert!(e.status().is_client_error() || e.status().is_server_error());
            assert_ne!(e.title(), "");
        }
    }

    #[test]
    fn rate_limits_round_retry_after_up() {
        let response = ApiError::RateLimited(Duration::from_millis(1500)).into_response();
        assert_eq!(response.headers()[header::RETRY_AFTER], "2");
        let response = ApiError::RateLimited(Duration::ZERO).into_response();
        assert_eq!(response.headers()[header::RETRY_AFTER], "1");
    }

    #[test]
    fn maps_store_and_authz_outcomes() {
        assert_eq!(ApiError::from(Denied::NotFound).code(), "not_found");
        assert_eq!(ApiError::from(Denied::Forbidden).code(), "forbidden");
        assert_eq!(
            ApiError::from(InviteRefusal::Closed).code(),
            "invite_not_found"
        );
        assert_eq!(
            ApiError::from(InviteRefusal::Expired).code(),
            "invite_expired"
        );
        assert_eq!(
            ApiError::from(InviteRefusal::WrongAccount).code(),
            "invite_wrong_account"
        );
        assert_eq!(
            ApiError::from(InviteRefusal::AlreadyMember).code(),
            "already_member"
        );
        for (e, code) in [
            (StoreError::EmailTaken, "email_taken"),
            (StoreError::HandleTaken, "handle_taken"),
            (StoreError::TokenNameTaken, "token_name_taken"),
            (StoreError::NotFound, "not_found"),
            (StoreError::LastOwner, "last_owner"),
            (StoreError::LastOperator, "last_operator"),
            (StoreError::AccountOwner, "account_owner"),
            (StoreError::OwnAccount, "forbidden"),
            (StoreError::NotAnOwner, "validation_failed"),
            (StoreError::AlreadyMember, "already_member"),
            (StoreError::InvitePending, "invite_pending"),
            (
                StoreError::QuotaExceeded {
                    quota: crate::db::Quota::VaultsPerAccount,
                    limit: 2,
                },
                "quota_exceeded",
            ),
            (StoreError::Denied(Denied::Forbidden), "forbidden"),
            (StoreError::Db(DbError::Corrupt("x")), "internal"),
        ] {
            assert_eq!(ApiError::from(e).code(), code);
        }
    }
}
