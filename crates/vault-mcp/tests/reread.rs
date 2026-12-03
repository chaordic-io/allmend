// SPDX-License-Identifier: AGPL-3.0-or-later
//! A re-read failure that persists across requests is logged as an error once (E9).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::vault::{ManualClock, NativeFs, Vault, VaultConfig, VaultEnv};
use vault_mcp::VaultService;

/// Records the level of every event.
#[derive(Clone, Default)]
struct Levels(Arc<Mutex<Vec<Level>>>);

impl<S: Subscriber> Layer<S> for Levels {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        self.0.lock().unwrap().push(*event.metadata().level());
    }
}

impl Levels {
    fn count(&self, level: Level) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|l| **l == level)
            .count()
    }
}

fn env() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-11-25T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(3)),
    }
}

#[test]
fn an_unreadable_note_is_logged_as_an_error_once_across_requests() {
    let dir = tempfile::tempdir().unwrap();
    // The note cannot be read while a folder stands in its place: a read failure that does not
    // depend on who runs the test (root ignores file permissions).
    let note = dir.path().join("Plan.md");
    let set_failing = |on: bool| {
        if on {
            std::fs::remove_file(&note).unwrap();
            std::fs::create_dir(&note).unwrap();
        } else {
            std::fs::remove_dir(&note).unwrap();
            std::fs::write(&note, "# Plan\n- [ ] Buy milk\n").unwrap();
        }
    };
    let vault = Vault::init(
        Arc::new(NativeFs::new(dir.path())),
        VaultConfig::new("Test vault", "UTC"),
        &Actor::System,
        env(),
    )
    .unwrap();
    std::fs::write(&note, "# Plan\n- [ ] Buy milk\n").unwrap();
    let service = VaultService::new(vault);
    drop(service.refreshed());

    let levels = Levels::default();
    let subscriber = tracing_subscriber::registry().with(levels.clone());
    tracing::subscriber::with_default(subscriber, || {
        set_failing(true);
        drop(service.refreshed());
        drop(service.refreshed());
        assert_eq!(levels.count(Level::ERROR), 1, "one error for one outage");
        assert!(
            levels.count(Level::DEBUG) >= 1,
            "the repeat is logged at debug level"
        );

        set_failing(false);
        drop(service.refreshed());
        assert_eq!(levels.count(Level::INFO), 1, "the recovery is logged once");

        set_failing(true);
        drop(service.refreshed());
        set_failing(false);
        assert_eq!(
            levels.count(Level::ERROR),
            2,
            "a new outage is reported again"
        );
    });
}
