// SPDX-License-Identifier: AGPL-3.0-or-later
//! The watcher on a real folder (R-3.3.13).

use std::fs;
use std::time::{Duration, Instant};

use vault_core::history::{Actor, ChangeOp};
use vault_core::vault::{NewContent, WatchEvent, WatchOptions, Watcher};

use super::{h, native_vault, p};

fn options(actor: Actor) -> WatchOptions {
    WatchOptions {
        debounce: Duration::from_millis(60),
        actor,
    }
}

/// Collects events until none arrived for `quiet`, or `limit` passed.
fn settle(watcher: &Watcher, quiet: Duration, limit: Duration) -> Vec<WatchEvent> {
    let start = Instant::now();
    let mut out = Vec::new();
    while start.elapsed() < limit {
        match watcher.events().recv_timeout(quiet) {
            Ok(event) => out.push(event),
            Err(_) => break,
        }
    }
    out
}

/// The changes the watcher recorded itself (made outside any vault).
fn changed(events: &[WatchEvent]) -> Vec<(String, ChangeOp, Actor)> {
    events
        .iter()
        .filter_map(|e| match e {
            WatchEvent::FileChanged {
                path,
                change: Some(change),
                new_hash,
            } => {
                assert_eq!(*new_hash, change.after);
                Some((path.to_string(), change.op, change.actor.clone()))
            }
            WatchEvent::FileChanged { change: None, .. } | WatchEvent::Probe { .. } => None,
            WatchEvent::Error(e) => panic!("watch error: {e}"),
        })
        .collect()
}

/// Every file reported, with its new hash, once each, sorted.
fn reported(events: &[WatchEvent]) -> Vec<(String, Option<vault_core::vault::ContentHash>)> {
    let mut out: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            WatchEvent::FileChanged { path, new_hash, .. } => Some((path.to_string(), *new_hash)),
            WatchEvent::Probe { .. } => None,
            WatchEvent::Error(e) => panic!("watch error: {e}"),
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Waits until the watcher is live: a probe file's event arrives.
fn start(vault: &vault_core::vault::Vault, root: &std::path::Path, actor: Actor) -> Watcher {
    let watcher = Watcher::start(vault.clone(), root, options(actor)).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    watcher
}

const QUIET: Duration = Duration::from_millis(600);
const LIMIT: Duration = Duration::from_secs(10);

#[test]
fn r_3_3_13_outside_edit_is_recorded_as_external() {
    // R-3.3.13
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    fs::write(dir.path().join("Inbox.md"), "# Inbox\n- [ ] from vim\n").unwrap();
    fs::write(dir.path().join("new.md"), "new\n").unwrap();
    let events = settle(&watcher, QUIET, LIMIT);
    let mut got = changed(&events);
    got.sort();
    assert_eq!(
        got,
        [
            ("Inbox.md".to_owned(), ChangeOp::Modify, Actor::External),
            ("new.md".to_owned(), ChangeOp::Create, Actor::External),
        ]
    );
    let last = vault.history().records().unwrap();
    assert!(last.iter().any(|r| r.path == p("Inbox.md")
        && r.actor == Actor::External
        && r.after == Some(h("# Inbox\n- [ ] from vim\n"))));
    // Removing a file is a delete.
    fs::remove_file(dir.path().join("new.md")).unwrap();
    assert_eq!(
        changed(&settle(&watcher, QUIET, LIMIT)),
        [("new.md".to_owned(), ChangeOp::Delete, Actor::External)]
    );
}

#[test]
fn r_3_10_1_writes_through_a_vault_are_reported_not_recorded() {
    // R-3.3.13, R-3.10.1: writes through this vault, and through another vault on the same
    // folder (another Allmend process: the CLI, `allmend mcp`), are already in history, so the
    // watcher records nothing; it still reports both files, with their new hashes, as the
    // other process's write is new to this process's readers. (Until 2026-11-30 they were not
    // reported at all; decision 2026-11-30-the-watcher-reports-what-changed-on-disk.)
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    let base = vault.read(&p("Inbox.md")).unwrap().unwrap();
    vault
        .write(
            &p("Inbox.md"),
            Some(&base.hash),
            &NewContent::Text("mine\n".into()),
            &Actor::Cli,
        )
        .unwrap();
    let other: std::sync::Arc<dyn vault_core::vault::Fs> =
        std::sync::Arc::new(vault_core::vault::NativeFs::new(dir.path()));
    let other =
        vault_core::vault::Vault::open(other, vault_core::vault::VaultEnv::system().unwrap())
            .unwrap();
    let mcp = |expected, content| {
        other
            .write(
                &p("other.md"),
                expected,
                &content,
                &Actor::Agent("mcp".into()),
            )
            .unwrap();
        let events = settle(&watcher, QUIET, LIMIT);
        assert_eq!(changed(&events), Vec::new());
        reported(&events)
    };
    assert_eq!(
        mcp(None, NewContent::Text("x\n".into())),
        [
            ("Inbox.md".to_owned(), Some(h("mine\n"))),
            ("other.md".to_owned(), Some(h("x\n"))),
        ]
    );
    // The other process removes a file: reported as gone, still not recorded twice.
    let gone = h("x\n");
    assert_eq!(
        mcp(Some(&gone), NewContent::Delete),
        [("other.md".to_owned(), None)]
    );
    let deletes = vault
        .history()
        .records()
        .unwrap()
        .into_iter()
        .filter(|r| r.path == p("other.md") && r.op == ChangeOp::Delete)
        .count();
    assert_eq!(deletes, 1);
}

#[test]
fn r_3_3_13_rename_saves_are_one_change() {
    // R-3.3.13: an editor writes a temporary file and renames it over the target.
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    for (i, temp) in ["Inbox.md.tmp.4913", ".Inbox.md.swx", "Inbox.md~"]
        .iter()
        .enumerate()
    {
        let temp = dir.path().join(temp);
        fs::write(&temp, format!("save {i}\n")).unwrap();
        fs::rename(&temp, dir.path().join("Inbox.md")).unwrap();
        let got = changed(&settle(&watcher, QUIET, LIMIT));
        assert_eq!(
            got,
            [("Inbox.md".to_owned(), ChangeOp::Modify, Actor::External)],
            "save {i}"
        );
    }
    // A backup file that stays (`~`) and a swap file that stays are not reported.
    fs::write(dir.path().join("Inbox.md~"), "backup").unwrap();
    fs::write(dir.path().join(".Inbox.md.swp"), "swap").unwrap();
    assert_eq!(changed(&settle(&watcher, QUIET, LIMIT)), Vec::new());
}

#[test]
fn r_3_3_13_vault_local_and_hidden_folders_are_ignored() {
    // R-3.3.13
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    fs::write(dir.path().join(".allmend/local/index.cache"), "cache").unwrap();
    fs::create_dir_all(dir.path().join(".git/objects")).unwrap();
    fs::write(dir.path().join(".git/objects/ab"), "obj").unwrap();
    assert_eq!(changed(&settle(&watcher, QUIET, LIMIT)), Vec::new());
    // `.allmend/config.toml` is watched.
    let config = dir.path().join(".allmend/config.toml");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, format!("{text}extra = 1\n")).unwrap();
    assert_eq!(
        changed(&settle(&watcher, QUIET, LIMIT)),
        [(
            ".allmend/config.toml".to_owned(),
            ChangeOp::Modify,
            Actor::External
        )]
    );
}

#[test]
fn r_3_3_13_folders_moved_in_and_removed() {
    // R-3.3.13
    let (dir, vault) = native_vault();
    let outside = tempfile::tempdir_in(dir.path().parent().unwrap()).unwrap();
    fs::create_dir_all(outside.path().join("proj/sub")).unwrap();
    fs::write(outside.path().join("proj/a.md"), "a").unwrap();
    fs::write(outside.path().join("proj/sub/b.md"), "b").unwrap();
    let actor = Actor::Agent("sandbox".into());
    let watcher = start(&vault, dir.path(), actor.clone());
    fs::rename(outside.path().join("proj"), dir.path().join("proj")).unwrap();
    let mut got = changed(&settle(&watcher, QUIET, LIMIT));
    got.sort();
    assert_eq!(
        got,
        [
            ("proj/a.md".to_owned(), ChangeOp::Create, actor.clone()),
            ("proj/sub/b.md".to_owned(), ChangeOp::Create, actor.clone())
        ]
    );
    fs::remove_dir_all(dir.path().join("proj")).unwrap();
    let mut got = changed(&settle(&watcher, QUIET, LIMIT));
    got.sort();
    assert_eq!(
        got,
        [
            ("proj/a.md".to_owned(), ChangeOp::Delete, actor.clone()),
            ("proj/sub/b.md".to_owned(), ChangeOp::Delete, actor)
        ]
    );
}

#[test]
fn r_3_3_13_watcher_stops_when_dropped_and_rejects_missing_folders() {
    // R-3.3.13
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    assert!(format!("{watcher:?}").contains("Watcher"));
    drop(watcher);
    assert!(Watcher::start(vault, &dir.path().join("missing"), WatchOptions::default()).is_err());
    assert_eq!(WatchOptions::default().actor, Actor::External);
    assert_eq!(WatchOptions::default().debounce, Duration::from_millis(150));
}

#[test]
fn r_3_3_13_the_watchers_own_reads_are_not_changes() {
    // R-3.3.13: checking a change reads the file and lists folders; on Linux those opens are
    // events too. Taken as changes, they were checked again every debounce interval, forever,
    // and with every checked file reported (R-3.10.1) the same files arrived in a loop
    // (2026-11-30). After one outside change the watcher falls quiet.
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    fs::create_dir_all(dir.path().join("proj")).unwrap();
    fs::write(dir.path().join("proj/a.md"), "a\n").unwrap();
    let first = settle(&watcher, QUIET, LIMIT);
    assert_eq!(
        changed(&first),
        [("proj/a.md".to_owned(), ChangeOp::Create, Actor::External)]
    );
    assert_eq!(reported(&settle(&watcher, QUIET, LIMIT)), Vec::new());
}

#[test]
fn r_3_3_93_a_sandbox_check_s_event_is_a_probe_and_no_change() {
    // R-3.3.93: `allmend check` creates and removes `.allmend-tmp-probe-<code>` in the root;
    // the watcher names the code, records nothing and reports no file.
    let (dir, vault) = native_vault();
    let watcher = start(&vault, dir.path(), Actor::External);
    let code = "K7Q2XM";
    let name = format!("{}{code}", vault_core::vault::probe::EVENT_PREFIX);
    fs::write(dir.path().join(&name), code).unwrap();
    fs::remove_file(dir.path().join(&name)).unwrap();
    let events = settle(&watcher, QUIET, LIMIT);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WatchEvent::Probe { code: c } if c == code)),
        "{events:?}"
    );
    assert!(reported(&events).is_empty(), "{events:?}");
    let history = vault.history().records().unwrap();
    assert!(
        history.iter().all(|r| !r.path.as_str().contains("probe")),
        "{history:?}"
    );
}
