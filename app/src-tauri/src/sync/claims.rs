// SPDX-License-Identifier: AGPL-3.0-or-later
//! "Take this" and "Release claim" in a vault on a server (R-3.4.30, R-3.6.70;
//! docs/proposals/app-sync.md §3.6): they count only once the server has committed them. The
//! claim op goes through [`SyncClient::confirmed`] on the client of the vault's runner (its
//! round lock keeps rounds and claims one at a time), as the CLI and MCP do: pull, decide on the
//! server's version, write, push that one file alone; another device's claim committed first
//! is a refusal naming who holds the task; offline or signed out, nothing is written. Each
//! decision is the session's own ([`vault_core::session::Session::decide_claim_for_server`]),
//! as the session's claim op and the CLI's and MCP's claims make it.
//!
//! Signed in, the app's person is the account's member handle in the vault (§Q7,
//! [`super::people`]), so a claim assigns it. A vault on this device only keeps the local claim
//! (`Session::apply_ops`, R-3.6.70).

use std::sync::Arc;

use vault_core::history::Actor;
use vault_core::session::ApiError;
use vault_core::session::api::{ApplyResult, Op};
use vault_core::sync::account::AccountStore;
use vault_core::sync::{ConfirmError, Remote, SyncClient, SyncError, TransportError};

use crate::core::OpenVault;

/// The field of an `unavailable` error that says the vault's server could not be reached (or
/// this computer is signed out of it), so nothing was claimed or released: the app words it
/// "Can't take or release this task while offline".
pub const OFFLINE_FIELD: &str = "server";

/// The field of an `unavailable` error that says the server did not confirm the claim or
/// release for another reason (it refused the push, or the file kept moving).
pub const UNCONFIRMED_FIELD: &str = "sync";

/// The one claim op of `ops`, when the ops are one.
fn claim_op(ops: &[Op]) -> Option<&Op> {
    match ops {
        [op @ (Op::ClaimTask { .. } | Op::ReleaseClaim { .. })] => Some(op),
        _ => None,
    }
}

/// Offline, or signed out: nothing was claimed or released.
fn offline(why: &str) -> ApiError {
    ApiError::unavailable(format!(
        "can't claim while offline: {why}; nothing was claimed or released"
    ))
    .with_field(OFFLINE_FIELD)
}

/// A confirmed claim or release that did not count, as the app words it.
fn unconfirmed(e: ConfirmError<ApiError>) -> ApiError {
    match e {
        ConfirmError::Write(e) => e,
        ConfirmError::Sync(SyncError::Transport(TransportError::Unauthorized)) => {
            offline("this computer is signed out of the vault's sync server")
        }
        ConfirmError::Sync(e) if vault_core::sync::is_offline(&e) => {
            offline(&format!("the vault's sync server cannot be reached ({e})"))
        }
        ConfirmError::Sync(e) => ApiError::unavailable(format!(
            "the vault's sync server did not confirm it ({e}); nothing was claimed or released"
        ))
        .with_field(UNCONFIRMED_FIELD),
    }
}

/// Runs the claim op of `ops` in `open` as `actor` through its server (R-3.4.30), when `ops` is
/// one claim op and the vault has a server; `None` otherwise (the session applies them).
/// Several ops with a claim among them, in a vault on a server, are refused: a claim is
/// confirmed alone.
#[must_use]
pub fn apply(
    open: &OpenVault,
    store: &AccountStore,
    ops: &[Op],
    actor: &Actor,
) -> Option<Result<ApplyResult, ApiError>> {
    let has_claim = ops
        .iter()
        .any(|op| matches!(op, Op::ClaimTask { .. } | Op::ReleaseClaim { .. }));
    if !has_claim {
        return None;
    }
    let remote = match Remote::load(open.session().vault().fs().as_ref()) {
        Ok(Some(remote)) => remote,
        Ok(None) => return None,
        Err(e) => return Some(Err(ApiError::io(e.to_string()))),
    };
    let Some(op) = claim_op(ops) else {
        return Some(Err(ApiError::invalid(
            "in a vault on a sync server, a claim or release is confirmed alone: send it as the only op",
        )));
    };
    let client = open.sync_slot().as_ref().and_then(super::Link::client);
    Some(confirm(open, store, &remote, client, op, actor))
}

/// Why the app's person in the vault could not be known, as a claim's error: signed out or out
/// of reach is offline; anything else (a certificate no longer trusted, a refusal) is a claim
/// the server did not confirm. Nothing was claimed or released either way.
fn unknown_me(e: crate::accounts::AccountsError) -> ApiError {
    match e.code {
        "notSignedIn" | "signedOut" => {
            offline("this computer is signed out of the vault's sync server")
        }
        "unavailable" => offline("the vault's sync server cannot be reached"),
        _ => ApiError::unavailable(e.message).with_field(UNCONFIRMED_FIELD),
    }
}

/// [`apply`] for the one claim op `op` of a vault on `remote`, through `client` (none: the
/// vault's sync is not running, signed out or not started).
fn confirm(
    open: &OpenVault,
    store: &AccountStore,
    remote: &Remote,
    client: Option<Arc<SyncClient>>,
    op: &Op,
    actor: &Actor,
) -> Result<ApplyResult, ApiError> {
    let Some(client) = client else {
        return Err(offline(&format!(
            "this computer is not signed in to {} or its sync has not started",
            remote.server
        )));
    };
    let handle = super::people::me(store, remote).map_err(unknown_me)?;
    // A task named by its place alone is claimed only while that place, once the server's
    // version is pulled, still holds a task of the title the app showed (another device may
    // have added a task above it).
    let place = open.session().claim_place(op)?;
    let decided = client
        .confirmed(&mut || {
            let mut s = open.session();
            s.refresh()?;
            s.decide_claim_for_server(op, actor, handle.as_deref(), place.as_deref())
        })
        .map_err(unconfirmed)?;
    decided.map_err(ApiError::claim_refused)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests: a panic is the failure report

    use vault_core::ids::TaskId;
    use vault_core::paths::VaultPath;
    use vault_core::session::api::TaskAddress;

    use super::*;

    fn address(line: u32, id: Option<&str>) -> TaskAddress {
        TaskAddress {
            vault: "v".to_owned(),
            path: VaultPath::new("Inbox.md").unwrap(),
            line,
            id: id.map(|i| TaskId::parse(i).unwrap()),
        }
    }

    #[test]
    fn r_3_4_30_only_one_claim_op_alone_is_confirmed() {
        let claim = Op::ClaimTask {
            task: address(3, None),
            force: false,
        };
        let release = Op::ReleaseClaim {
            task: address(3, None),
        };
        let other = Op::EnsureId {
            task: address(3, None),
        };
        assert!(claim_op(std::slice::from_ref(&claim)).is_some());
        assert!(claim_op(std::slice::from_ref(&release)).is_some());
        assert!(claim_op(std::slice::from_ref(&other)).is_none());
        assert!(claim_op(&[claim, release]).is_none());
        assert!(claim_op(&[]).is_none());
    }

    #[test]
    fn r_3_4_30_offline_and_unconfirmed_carry_the_field_the_app_words() {
        let off = unconfirmed(ConfirmError::Sync(SyncError::Transport(
            TransportError::Unauthorized,
        )));
        assert_eq!((off.code, off.field), ("unavailable", Some(OFFLINE_FIELD)));
        let busy = unconfirmed(ConfirmError::Sync(SyncError::Busy("Inbox.md".into())));
        assert_eq!(
            (busy.code, busy.field),
            ("unavailable", Some(UNCONFIRMED_FIELD))
        );
        for (code, field) in [
            ("notSignedIn", OFFLINE_FIELD),
            ("signedOut", OFFLINE_FIELD),
            ("unavailable", OFFLINE_FIELD),
            ("certificate", UNCONFIRMED_FIELD),
            ("refused", UNCONFIRMED_FIELD),
        ] {
            let e = unknown_me(crate::accounts::AccountsError::new(code, "why"));
            assert_eq!((e.code, e.field), ("unavailable", Some(field)), "{code}");
        }
        let own = unconfirmed(ConfirmError::Write(ApiError::not_found("no task")));
        assert_eq!(own.code, "notFound");
    }
}
