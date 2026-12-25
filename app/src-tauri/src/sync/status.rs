// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the UI hears about a vault's sync (R-3.4.35; docs/proposals/app-sync.md §3.3, §3.4): the
//! state per vault as the `syncStatus` core event carries it, the most urgent one across the open
//! vaults for the sidebar, and telling a wake of the computer from a timer that merely ran late.

use std::time::Duration;

use serde::Serialize;
use vault_core::sync::{SyncReport, SyncStatus};

/// Why a vault on a server does not sync while its edits wait, other than the server being out
/// of reach: both keep every file and edit and are no errors (R-3.4.26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Pause {
    /// The server no longer takes this computer's sign-in (or there is none): sign in again.
    SignedOut,
    /// The server vault was removed, or is no longer shared with the account.
    AccessLost,
}

/// A vault's sync state, as `app/src/core/types.ts` `SyncStatus` reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum State {
    /// On this device only: no server.
    Local,
    /// Everything is on the server.
    Synced,
    /// A round runs.
    Syncing,
    /// Not syncing now, with the changes that wait: the server is out of reach, or (`reason`)
    /// the sign-in or the access is gone.
    Offline {
        /// The local changes waiting to be pushed.
        pending: usize,
        /// Why, when the server can be reached.
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<Pause>,
    },
    /// The last round failed for another reason: the only state shown as a problem.
    Error {
        /// What failed, in English (the UI words it by `code` where there is one).
        message: String,
        /// `certificate` when the server's certificate is refused (R-3.4.33), `remote` when the
        /// vault's `remote.json` cannot be read, `agentSignIn` when the server refused a local
        /// agent's own token (R-3.4.36), `quota` when it refused an upload past a quota of the
        /// account (R-3.8.21, R-3.6.169).
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'static str>,
    },
}

/// `agentSignIn` for a round the server refused because of a local agent's own token
/// (R-3.4.36): its sign-in needs renewing in Settings → Agents. The client's status keeps only
/// the error's words, which name the refusal's code.
fn agent_sign_in(message: &str) -> Option<&'static str> {
    message
        .contains(&format!(
            "`{}`",
            vault_core::sync::account::AGENT_TOKEN_REFUSED
        ))
        .then_some("agentSignIn")
}

/// `quota` for a round the server refused as past a quota of the account (403
/// `quota_exceeded`, R-3.8.21): said as that limit of the account, never as read-only or access
/// lost (R-3.6.169). As for [`agent_sign_in`], the client's status keeps only the error's words,
/// which name the code.
fn quota(message: &str) -> Option<&'static str> {
    message
        .contains(&format!("`{}`", vault_core::sync::QUOTA_EXCEEDED))
        .then_some("quota")
}

/// How far a first upload's push has got (R-3.4.34, R-3.6.170: "Uploading N of M files").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// The files pushed so far.
    pub done: usize,
    /// The files to push, those pushed among them.
    pub total: usize,
}

/// One vault's sync as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncView {
    /// The state.
    #[serde(flatten)]
    pub state: State,
    /// The server, for a vault that has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// Files the last round left out (R-3.4.22), with those too large also in `too_large`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    /// Files the server refused as too large.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub too_large: Vec<String>,
    /// When the last round finished well, in milliseconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync: Option<i64>,
    /// While Upload's first round pushes the vault: how far it has got.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

impl SyncView {
    /// A vault on this device only.
    #[must_use]
    pub fn local() -> Self {
        Self::of(State::Local, None)
    }

    /// `state` for a vault on `server`.
    #[must_use]
    pub fn of(state: State, server: Option<String>) -> Self {
        Self {
            state,
            server,
            skipped: Vec::new(),
            too_large: Vec::new(),
            last_sync: None,
            progress: None,
        }
    }

    /// A vault being uploaded to `server`, `done` of its `total` files pushed (R-3.4.34).
    #[must_use]
    pub fn uploading(server: &str, done: usize, total: usize) -> Self {
        Self {
            progress: Some(Progress { done, total }),
            ..Self::of(State::Syncing, Some(server.to_owned()))
        }
    }

    /// The view of a client's `status`, with what the last good round (`report`, at `at`)
    /// left out, and `waiting` changes for the states the status has no count for.
    #[must_use]
    pub fn from_client(
        status: &SyncStatus,
        server: &str,
        report: Option<&SyncReport>,
        at: Option<i64>,
        waiting: impl FnOnce() -> usize,
    ) -> Self {
        let state = match status {
            SyncStatus::Idle | SyncStatus::Syncing => State::Syncing,
            SyncStatus::Synced { .. } => State::Synced,
            SyncStatus::Offline { pending } => State::Offline {
                pending: *pending,
                reason: None,
            },
            SyncStatus::SignedOut => State::Offline {
                pending: waiting(),
                reason: Some(Pause::SignedOut),
            },
            SyncStatus::AccessLost => State::Offline {
                pending: waiting(),
                reason: Some(Pause::AccessLost),
            },
            SyncStatus::Error { message } => State::Error {
                message: message.clone(),
                code: agent_sign_in(message).or_else(|| quota(message)),
            },
        };
        let mut view = Self::of(state, Some(server.to_owned()));
        if let Some(report) = report {
            view.skipped.clone_from(&report.skipped);
            view.too_large.clone_from(&report.too_large);
        }
        view.last_sync = at;
        view
    }

    /// How urgent the state is for the sidebar's one indicator (§3.4, §Q8): error, access lost,
    /// signed out, offline, syncing, synced, then on this device only.
    #[must_use]
    pub fn urgency(&self) -> u8 {
        match &self.state {
            State::Error { .. } => 6,
            State::Offline {
                reason: Some(Pause::AccessLost),
                ..
            } => 5,
            State::Offline {
                reason: Some(Pause::SignedOut),
                ..
            } => 4,
            State::Offline { reason: None, .. } => 3,
            State::Syncing => 2,
            State::Synced => 1,
            State::Local => 0,
        }
    }
}

/// One vault's sync, named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultSync {
    /// The vault's id.
    pub vault: String,
    /// Its sync.
    #[serde(flatten)]
    pub view: SyncView,
}

/// What `core_sync_status` answers: the most urgent state across the open vaults (that vault
/// named; `local` with none on a server), and every open vault's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    /// The most urgent state.
    #[serde(flatten)]
    pub view: SyncView,
    /// The vault it is, when one is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vault: Option<String>,
    /// Every open vault's.
    pub vaults: Vec<VaultSync>,
}

/// The summary of `vaults` (in the order they were opened): the first of the most urgent.
#[must_use]
pub fn summary(vaults: Vec<VaultSync>) -> SyncSummary {
    let mut top: Option<&VaultSync> = None;
    for v in &vaults {
        if top.is_none_or(|t| v.view.urgency() > t.view.urgency()) {
            top = Some(v);
        }
    }
    let (view, vault) = match top {
        Some(v) if v.view.state != State::Local => (v.view.clone(), Some(v.vault.clone())),
        _ => (SyncView::local(), None),
    };
    SyncSummary {
        view,
        vault,
        vaults,
    }
}

/// How much longer than its tick the wake watch may find passed before it takes it for a wake.
pub const WAKE_SLACK: Duration = Duration::from_secs(30);

/// Whether the computer slept during a tick of `tick`: more than [`WAKE_SLACK`] longer passed, by
/// the monotonic clock (which runs on during sleep on some systems) or by the wall clock (which
/// does on all, but also moves when the user sets it; a round too many then is harmless). Tauri
/// has no sleep or wake event (docs/proposals/app-sync.md §2).
#[must_use]
pub fn woke(tick: Duration, monotonic: Duration, wall: Option<Duration>) -> bool {
    let passed = monotonic.max(wall.unwrap_or_default());
    passed > tick + WAKE_SLACK
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use vault_core::sync::TransportError;
    use vault_core::sync::wire::Rev;

    fn named(vault: &str, state: State) -> VaultSync {
        VaultSync {
            vault: vault.to_owned(),
            view: SyncView::of(state, Some("https://s.example".to_owned())),
        }
    }

    fn offline(pending: usize, reason: Option<Pause>) -> State {
        State::Offline { pending, reason }
    }

    /// R-3.4.35: the state per vault as the UI reads it.
    #[test]
    fn r_3_4_35_a_vault_s_sync_crosses_the_bridge_as_the_ui_reads_it() {
        let json = |v: &VaultSync| serde_json::to_value(v).unwrap();
        assert_eq!(
            json(&named("a", offline(3, Some(Pause::SignedOut)))),
            serde_json::json!({"vault": "a", "state": "offline", "pending": 3,
                "reason": "signedOut", "server": "https://s.example"})
        );
        assert_eq!(
            json(&VaultSync {
                vault: "b".into(),
                view: SyncView::local()
            }),
            serde_json::json!({"vault": "b", "state": "local"})
        );
        let mut view = SyncView::of(
            State::Error {
                message: "m".into(),
                code: Some("certificate"),
            },
            None,
        );
        view.too_large = vec!["Big.pdf".into()];
        view.skipped = vec!["Big.pdf".into()];
        view.last_sync = Some(7);
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            serde_json::json!({"state": "error", "message": "m", "code": "certificate",
                "skipped": ["Big.pdf"], "tooLarge": ["Big.pdf"], "lastSync": 7})
        );
    }

    /// R-3.4.34, R-3.6.170: an Upload's progress reaches the page as `types.ts` reads it.
    #[test]
    fn r_3_4_34_an_uploads_progress_crosses_the_bridge() {
        assert_eq!(
            serde_json::to_value(SyncView::uploading("https://s.example", 1000, 1006)).unwrap(),
            serde_json::json!({"state": "syncing", "server": "https://s.example",
                "progress": {"done": 1000, "total": 1006}})
        );
    }

    /// R-3.4.35: the client's states, the waiting count asked only where the status has none.
    #[test]
    fn r_3_4_35_each_client_status_has_its_view() {
        let report = SyncReport {
            skipped: vec!["a:b.md".into()],
            ..SyncReport::default()
        };
        let view = |status: SyncStatus| {
            SyncView::from_client(&status, "https://s", Some(&report), Some(1), || 9).state
        };
        assert_eq!(view(SyncStatus::Idle), State::Syncing);
        assert_eq!(view(SyncStatus::Syncing), State::Syncing);
        assert_eq!(
            view(SyncStatus::Synced {
                rev: Rev::default()
            }),
            State::Synced
        );
        assert_eq!(view(SyncStatus::Offline { pending: 2 }), offline(2, None));
        assert_eq!(
            view(SyncStatus::SignedOut),
            offline(9, Some(Pause::SignedOut))
        );
        assert_eq!(
            view(SyncStatus::AccessLost),
            offline(9, Some(Pause::AccessLost))
        );
        let full = SyncView::from_client(
            &SyncStatus::Offline { pending: 1 },
            "https://s",
            Some(&report),
            Some(5),
            || unreachable!("offline has its count"),
        );
        assert_eq!(full.skipped, vec!["a:b.md".to_owned()]);
        assert_eq!(full.last_sync, Some(5));
    }

    /// R-3.4.36: a round the server refused for a local agent's own token is an error the UI
    /// words as that agent's sign-in to renew, one past a quota as the quota (R-3.6.169); any
    /// other error has no code.
    #[test]
    fn r_3_4_36_a_refused_agent_token_is_the_agent_s_sign_in() {
        let refused = vault_core::sync::SyncError::Transport(TransportError::Server {
            status: 401,
            code: vault_core::sync::account::AGENT_TOKEN_REFUSED.to_owned(),
        });
        let view = |message: String| {
            SyncView::from_client(
                &SyncStatus::Error { message },
                "https://s",
                None,
                None,
                || 0,
            )
            .state
        };
        assert!(matches!(
            view(refused.to_string()),
            State::Error {
                code: Some("agentSignIn"),
                ..
            }
        ));
        assert!(matches!(
            view("the server answered 422 `invalid_path`".to_owned()),
            State::Error { code: None, .. }
        ));
        // R-3.8.21, R-3.6.169 (task app-sync/42): a round past the account's storage quota is
        // the quota, never read-only or access lost.
        assert!(matches!(
            view(vault_core::sync::SyncError::Quota.to_string()),
            State::Error {
                code: Some("quota"),
                ..
            }
        ));
    }

    /// §3.4, §Q8: one indicator, the most urgent state across the vaults.
    #[test]
    fn r_3_4_35_the_sidebar_shows_the_most_urgent_vault() {
        let error = State::Error {
            message: "x".into(),
            code: None,
        };
        let order = [
            error,
            offline(0, Some(Pause::AccessLost)),
            offline(0, Some(Pause::SignedOut)),
            offline(4, None),
            State::Syncing,
            State::Synced,
        ];
        for (i, most) in order.iter().enumerate() {
            let mut vaults: Vec<VaultSync> = order[i..]
                .iter()
                .rev()
                .enumerate()
                .map(|(n, s)| named(&format!("v{n}"), s.clone()))
                .collect();
            vaults.push(VaultSync {
                vault: "local".into(),
                view: SyncView::local(),
            });
            let summary = summary(vaults);
            assert_eq!(&summary.view.state, most);
            assert_eq!(summary.vaults.len(), order.len() - i + 1);
        }
        let none = summary(vec![VaultSync {
            vault: "l".into(),
            view: SyncView::local(),
        }]);
        assert_eq!(none.view.state, State::Local);
        assert_eq!(none.vault, None);
        assert_eq!(summary(Vec::new()).view.state, State::Local);
    }

    /// R-3.4.35: a 15 s timer whose wall clock moved more than 30 s further than it waited is a
    /// wake; one that moved no more is not.
    #[test]
    fn r_3_4_35_a_wake_is_the_spec_s_15_s_tick_late_by_more_than_30_s() {
        let secs = Duration::from_secs;
        let tick = secs(15);
        assert!(!woke(tick, secs(15), Some(secs(45))));
        assert!(woke(tick, secs(15), Some(secs(46))));
        assert!(!woke(tick, secs(15), None));
        assert!(!woke(tick, secs(45), None));
        assert!(woke(tick, secs(46), None));
        assert!(woke(tick, secs(120), None));
        assert!(woke(tick, secs(120), Some(secs(15))));
        assert!(!woke(tick, Duration::ZERO, Some(Duration::ZERO)));
    }

    proptest::proptest! {
        /// R-3.4.35: a tick that took at most its length and the slack by both clocks is never a
        /// wake, and one that took more by either clock always is.
        #[test]
        fn r_3_4_35_no_wake_within_the_slack_and_always_beyond_it(
            tick in 1u64..120,
            within in 0u64..=150,
            beyond in 1u64..1000,
            wall_first in proptest::bool::ANY,
        ) {
            let secs = Duration::from_secs;
            let bound = tick + 30;
            let near = within.min(bound);
            proptest::prop_assert!(!woke(secs(tick), secs(near), Some(secs(bound - near))));
            proptest::prop_assert!(!woke(secs(tick), secs(near), None));
            let (mono, wall) = if wall_first {
                (secs(near), secs(bound + beyond))
            } else {
                (secs(bound + beyond), secs(near))
            };
            proptest::prop_assert!(woke(secs(tick), mono, Some(wall)));
        }

        /// R-3.4.35: more time passed, by either clock, never turns a wake into none.
        #[test]
        fn r_3_4_35_more_time_passed_never_undoes_a_wake(
            tick in 1u64..120,
            mono in 0u64..1000,
            wall in proptest::option::of(0u64..1000),
            more in 0u64..1000,
            on_wall in proptest::bool::ANY,
        ) {
            let secs = Duration::from_secs;
            let before = woke(secs(tick), secs(mono), wall.map(secs));
            let after = if on_wall {
                woke(secs(tick), secs(mono), Some(secs(wall.unwrap_or(0) + more)))
            } else {
                woke(secs(tick), secs(mono + more), wall.map(secs))
            };
            proptest::prop_assert!(!before || after);
        }

        /// §3.3: a tick that took no more than its length and the slack is no wake; one that took
        /// longer by either clock is.
        #[test]
        fn r_3_4_26_a_wake_is_a_tick_that_took_far_longer(
            tick in 1u64..120,
            mono in 0u64..1000,
            wall in proptest::option::of(0u64..1000),
        ) {
            let secs = Duration::from_secs;
            let late = mono.max(wall.unwrap_or(0)) > tick + WAKE_SLACK.as_secs();
            proptest::prop_assert_eq!(woke(secs(tick), secs(mono), wall.map(secs)), late);
        }
    }
}
