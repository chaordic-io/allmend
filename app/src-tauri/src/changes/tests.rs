// SPDX-License-Identifier: AGPL-3.0-or-later
//! "Check for changes by other programs" (R-3.6.87) and the owner's requirement that editing a
//! note in any other editor never loses an edit, even when no change is noticed (R-3.6.20).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use vault_core::history::{Actor, ChangeRecord};
use vault_core::paths::VaultPath;
use vault_core::session::api::Op;
use vault_core::vault::{NativeFs, NewContent, Vault, VaultEnv};

use super::{ChangeCheck, DEFAULT_SECS, MAX_BACKOFF, Poller, SAFETY_NET};
use crate::core::{OpenVault, take_in, watch};

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap_or_else(|e| panic!("{e}"))
}

/// A vault folder with one note, opened as the app opens one, with no watcher.
fn opened(text: &str) -> (tempfile::TempDir, OpenVault) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(dir.path().join("Plan.md"), text).unwrap_or_else(|e| panic!("{e}"));
    let open = OpenVault::for_tests(dir.path());
    (dir, open)
}

/// Another Allmend process on the same folder (the CLI, `allmend mcp`).
fn other_process(root: &Path) -> Vault {
    let env = VaultEnv::system().unwrap_or_else(|e| panic!("{e}"));
    Vault::open(Arc::new(NativeFs::new(root)), env).unwrap_or_else(|e| panic!("{e}"))
}

fn text_in_app(open: &OpenVault, path: &str) -> String {
    open.session()
        .read_note(&p(path))
        .unwrap_or_else(|e| panic!("{e:?}"))
        .text
}

fn records(open: &OpenVault, path: &str) -> Vec<ChangeRecord> {
    open.session()
        .vault()
        .history()
        .records()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .filter(|r| r.path.as_str() == path)
        .collect()
}

/// A file's modification time moved on, so a scan sees the next write even on a file system
/// with coarse times.
fn later() {
    std::thread::sleep(Duration::from_millis(20));
}

#[test]
fn r_3_6_87_another_allmend_process_s_write_reaches_the_app_without_the_watcher() {
    let (dir, open) = opened("# Plan\n- [ ] One\n");
    let mut poller = Poller::new();
    assert!(
        poller.changes(&open).is_empty(),
        "the first check takes stock"
    );
    let other = other_process(dir.path());
    let now = other
        .fs()
        .read(&p("Plan.md"))
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_default();
    later();
    other
        .write(
            &p("Plan.md"),
            Some(&vault_core::vault::ContentHash::of(&now)),
            &NewContent::Text(format!("{}- [ ] Two\n", String::from_utf8_lossy(&now))),
            &Actor::Cli,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let before = records(&open, "Plan.md");
    let events = poller.changes(&open);
    assert_eq!(take_in(&open, events), Some(vec![p("Plan.md")]));
    assert!(text_in_app(&open, "Plan.md").contains("- [ ] Two"));
    // Recorded by the CLI (after the version it found, which no Allmend process had recorded);
    // the check records nothing of its own.
    let after = records(&open, "Plan.md");
    assert_eq!(after, before);
    assert_eq!(after.last().map(|r| &r.actor), Some(&Actor::Cli));
    assert!(poller.changes(&open).is_empty(), "each change once");
}

#[test]
fn r_3_6_87_a_direct_edit_and_a_deletion_are_found_by_the_scan_and_recorded_once() {
    let (dir, open) = opened("# Plan\n- [ ] One\n");
    // Written through the app, so history knows it and its removal is a change to record.
    open.session()
        .apply_ops(
            &[Op::WriteNote {
                vault: "v".into(),
                path: p("Gone.md"),
                expected: None,
                text: "# Gone\n".into(),
            }],
            &Actor::App,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let mut poller = Poller::new();
    assert!(poller.changes(&open).is_empty(), "nothing more");
    later();
    std::fs::write(
        dir.path().join("Plan.md"),
        "# Plan\n- [ ] One\n- [ ] From vim\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    std::fs::remove_file(dir.path().join("Gone.md")).unwrap_or_else(|e| panic!("{e}"));
    let events = poller.changes(&open);
    assert_eq!(
        take_in(&open, events),
        Some(vec![p("Gone.md"), p("Plan.md")])
    );
    assert!(text_in_app(&open, "Plan.md").contains("From vim"));
    assert!(
        open.session().note(&p("Gone.md")).is_none(),
        "gone from the app"
    );
    let external = |path| {
        records(&open, path)
            .into_iter()
            .filter(|r| r.actor == Actor::External)
            .count()
    };
    assert_eq!(external("Plan.md"), 1);
    assert_eq!(external("Gone.md"), 1);
    // The watcher sees the same change afterwards: checked under the lock, it records nothing
    // again (and the next check finds nothing new either).
    let seen = open
        .session()
        .vault()
        .observe(&p("Plan.md"), &Actor::External)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|| panic!("reported"));
    assert!(seen.change.is_none(), "recorded twice: {seen:?}");
    // The next check reads the records just appended: nothing new to record or to tell.
    let again = poller.changes(&open);
    assert!(
        again.iter().all(|e| matches!(
            e,
            vault_core::vault::WatchEvent::FileChanged { change: None, .. }
        )),
        "{again:?}"
    );
    assert_eq!(take_in(&open, again), None);
    assert_eq!(external("Plan.md"), 1);
}

#[test]
fn r_3_6_87_the_setting_defaults_to_two_seconds_and_off_stops_the_checks() {
    let check = ChangeCheck::default();
    assert_eq!(DEFAULT_SECS, 2);
    assert_eq!(check.every(), Some(Duration::from_secs(2)));
    let poller = Poller::new();
    let start = Instant::now();
    assert!(!poller.due(check.every(), start + Duration::from_millis(1_900)));
    assert!(poller.due(check.every(), start + Duration::from_secs(3)));
    check.set(0).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(check.every(), None);
    assert!(
        !poller.due(check.every(), start + Duration::from_secs(3_600)),
        "off: never"
    );
    check.set(5).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!poller.due(check.every(), start + Duration::from_secs(3)));
    assert!(poller.due(check.every(), start + Duration::from_secs(6)));
    for refused in [3, 60, 7] {
        assert!(check.set(refused).is_err(), "{refused}");
    }
    assert_eq!(check.every(), Some(Duration::from_secs(5)), "kept");
}

#[test]
fn r_3_6_87_a_slow_scan_stretches_the_interval_up_to_a_minute_and_back() {
    let every = Duration::from_secs(1);
    let mut poller = Poller::new();
    let now = Instant::now();
    poller.ran(every, Duration::from_millis(100), now);
    assert_eq!(poller.interval(every), every, "a quarter or less: as set");
    let mut seen = Vec::new();
    for _ in 0..8 {
        poller.ran(every, Duration::from_secs(20), now);
        seen.push(poller.interval(every).as_secs());
    }
    assert_eq!(seen, [2, 4, 8, 16, 32, 60, 60, 60]);
    assert!(poller.interval(every) <= MAX_BACKOFF);
    let mut back = Vec::new();
    for _ in 0..7 {
        poller.ran(every, Duration::from_millis(10), now);
        back.push(poller.interval(every).as_secs());
    }
    assert_eq!(back, [30, 15, 7, 3, 1, 1, 1]);
}

#[test]
fn r_3_6_87_the_running_app_applies_a_changed_setting_at_once() {
    let (dir, open) = opened("# Plan\n- [ ] One\n");
    let open = Arc::new(open);
    let check = Arc::new(ChangeCheck::default());
    check.set(0).unwrap_or_else(|e| panic!("{e:?}"));
    let stop = Arc::new(AtomicBool::new(false));
    let thread = std::thread::spawn({
        let (open, check, stop) = (Arc::clone(&open), Arc::clone(&check), Arc::clone(&stop));
        move || watch::<tauri::test::MockRuntime>(&open, None, &check, &stop, None)
    });
    std::thread::sleep(Duration::from_millis(400));
    std::fs::write(
        dir.path().join("Plan.md"),
        "# Plan\n- [ ] Edited elsewhere\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    std::thread::sleep(Duration::from_millis(1_500));
    assert!(
        !text_in_app(&open, "Plan.md").contains("Edited"),
        "off: not checked"
    );
    // On at 1 s: the first check takes stock, so edit again after it.
    check.set(1).unwrap_or_else(|e| panic!("{e:?}"));
    std::thread::sleep(Duration::from_millis(1_500));
    std::fs::write(dir.path().join("Plan.md"), "# Plan\n- [ ] Edited again\n")
        .unwrap_or_else(|e| panic!("{e}"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !text_in_app(&open, "Plan.md").contains("Edited again") {
        assert!(Instant::now() < deadline, "never taken in");
        std::thread::sleep(Duration::from_millis(50));
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    thread
        .join()
        .unwrap_or_else(|_| panic!("the watch thread panicked"));
}

#[test]
fn r_3_6_87_turned_off_and_on_again_the_first_check_only_takes_stock() {
    let (dir, open) = opened("# Plan\n- [ ] One\n");
    let every = Some(Duration::from_secs(1));
    let due = || Instant::now() + Duration::from_secs(5);
    let mut poller = Poller::new();
    assert!(poller.tick(&open, every, due()).is_empty(), "takes stock");
    assert!(poller.tick(&open, None, Instant::now()).is_empty(), "off");
    later();
    std::fs::write(dir.path().join("Plan.md"), "# Plan\n- [ ] While off\n")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        poller.tick(&open, every, due()).is_empty(),
        "on again: the first check only takes stock"
    );
    assert!(!text_in_app(&open, "Plan.md").contains("While off"));
    later();
    std::fs::write(dir.path().join("Plan.md"), "# Plan\n- [ ] After\n")
        .unwrap_or_else(|e| panic!("{e}"));
    let events = poller.tick(&open, every, due());
    assert_eq!(take_in(&open, events), Some(vec![p("Plan.md")]));
    assert!(text_in_app(&open, "Plan.md").contains("After"));
}

#[test]
fn r_3_6_87_where_events_are_known_to_arrive_the_files_are_scanned_only_as_a_safety_net() {
    // The owner, 2026-12-09 (several large vaults open made the app lag at rest): where the
    // watcher reports every change, the files are scanned only every `SAFETY_NET`; another
    // Allmend process's write still arrives at the setting's interval through the log.
    let (dir, open) = opened("# Plan\n- [ ] One\n");
    let every = Some(Duration::from_secs(2));
    let start = Instant::now();
    let at = |secs: u64| start + Duration::from_secs(secs);
    let mut poller = Poller::new().scanning_every(Some(SAFETY_NET));
    assert!(poller.tick(&open, every, at(3)).is_empty(), "takes stock");
    later();
    std::fs::write(
        dir.path().join("Plan.md"),
        "# Plan\n- [ ] Edited elsewhere\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    other_process(dir.path())
        .write(
            &p("Other.md"),
            None,
            &NewContent::Text("# Other\n".into()),
            &Actor::Agent("claude".into()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    // The next check: the log names the other process's write, the edit waits for the scan.
    let events = poller.tick(&open, every, at(6));
    assert_eq!(take_in(&open, events), Some(vec![p("Other.md")]));
    assert!(!text_in_app(&open, "Plan.md").contains("Edited"));
    assert!(poller.tick(&open, every, at(30)).is_empty(), "no scan yet");
    // A safety net's length after the last scan, the edit is found.
    let events = poller.tick(&open, every, at(3 + SAFETY_NET.as_secs()));
    assert_eq!(take_in(&open, events), Some(vec![p("Plan.md")]));
    assert!(text_in_app(&open, "Plan.md").contains("Edited elsewhere"));
    // Off and on again keeps the pace: the first check takes stock, the next scan waits.
    assert!(poller.tick(&open, None, at(200)).is_empty(), "off");
    assert!(poller.tick(&open, every, at(205)).is_empty(), "takes stock");
    later();
    std::fs::write(dir.path().join("Plan.md"), "# Plan\n- [ ] Again\n")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(poller.tick(&open, every, at(210)).is_empty(), "no scan yet");
    let events = poller.tick(&open, every, at(205 + SAFETY_NET.as_secs()));
    assert_eq!(take_in(&open, events), Some(vec![p("Plan.md")]));
}

#[test]
fn r_3_6_87_the_files_are_scanned_at_every_check_unless_events_are_known_to_arrive() {
    // A folder on this computer's disk (the test's temporary folder) needs only the safety net;
    // the checker with no folder (no watcher) scans at every check, as the setting says.
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let paced = Poller::for_folder(dir.path());
    assert_eq!(
        format!("{paced:?}").contains(&format!("scan_every: Some({SAFETY_NET:?})")),
        cfg!(any(target_os = "linux", target_os = "macos"))
    );
    assert!(format!("{:?}", Poller::new()).contains("scan_every: None"));
    let gone = Poller::for_folder(&dir.path().join("no such folder"));
    assert!(
        format!("{gone:?}").contains("scan_every: None"),
        "not known: every check"
    );
}

#[test]
fn r_3_6_87_a_note_no_allmend_process_recorded_deleted_elsewhere_leaves_the_app() {
    // The decision: a note no Allmend process recorded, deleted by another program, "is still
    // passed on, so a session that holds it lets go of it". The watcher drops such a path.
    let (dir, open) = opened("# Plan\n- [ ] One\n");
    assert!(open.session().note(&p("Plan.md")).is_some());
    let mut poller = Poller::new();
    assert!(poller.changes(&open).is_empty(), "takes stock");
    std::fs::remove_file(dir.path().join("Plan.md")).unwrap_or_else(|e| panic!("{e}"));
    let events = poller.changes(&open);
    assert_eq!(take_in(&open, events), Some(vec![p("Plan.md")]));
    assert!(open.session().note(&p("Plan.md")).is_none(), "let go");
}

/// The app's editor save (R-3.6.20): `write_note` against the hash it last read.
fn save(open: &OpenVault, path: &str, read: &vault_core::vault::ContentHash, text: &str) {
    let result = open
        .session()
        .apply_ops(
            &[Op::WriteNote {
                vault: "v".into(),
                path: p(path),
                expected: Some(*read),
                text: text.into(),
            }],
            &Actor::App,
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(result.files.len(), 1, "{result:?}");
}

// The product owner, 2026-11-30: "I should be free to open a note in any markdown editor if I
// want to. So even if we don't catch the changes, at the very least, it should not break
// anything." With no watcher and the check off, another editor's save and the app's are both
// kept (R-3.3.5, R-3.6.20).
#[test]
fn r_3_6_20_an_edit_in_another_editor_the_app_never_noticed_is_kept_with_the_app_s_save() {
    let (dir, open) = opened("# Plan\n\nIntro\n\n- [ ] One\n- [ ] Two\n\nEnd\n");
    let read = open
        .session()
        .read_note(&p("Plan.md"))
        .unwrap_or_else(|e| panic!("{e:?}"));
    // Another editor changes the first lines; the app knows nothing of it.
    std::fs::write(
        dir.path().join("Plan.md"),
        "# Plan\n\nIntro, edited in vim\n\n- [ ] One\n- [ ] Two\n\nEnd\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    // The app saves its own edit of the last lines against the text it read.
    save(
        &open,
        "Plan.md",
        &read.hash,
        "# Plan\n\nIntro\n\n- [ ] One\n- [ ] Two\n\nEnd, edited in the app\n",
    );
    let on_disk =
        std::fs::read_to_string(dir.path().join("Plan.md")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        on_disk,
        "# Plan\n\nIntro, edited in vim\n\n- [ ] One\n- [ ] Two\n\nEnd, edited in the app\n"
    );
    let history = records(&open, "Plan.md");
    let actors: Vec<&Actor> = history.iter().map(|r| &r.actor).collect();
    assert!(
        actors.contains(&&Actor::External),
        "the other editor's version: {actors:?}"
    );
    assert_eq!(actors.last(), Some(&&Actor::App), "{actors:?}");
    // The other editor's version is in history, restorable.
    let outside = history
        .iter()
        .find(|r| r.actor == Actor::External)
        .and_then(|r| r.after)
        .unwrap_or_else(|| panic!("no outside version"));
    let blob = open
        .session()
        .vault()
        .history()
        .blob(&outside)
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_default();
    assert!(String::from_utf8_lossy(&blob).contains("Intro, edited in vim"));
}

#[test]
fn r_3_6_20_overlapping_edits_the_app_never_noticed_keep_both_in_a_conflict_callout() {
    let (dir, open) = opened("# Plan\n\nThe launch is on Monday.\n");
    let read = open
        .session()
        .read_note(&p("Plan.md"))
        .unwrap_or_else(|e| panic!("{e:?}"));
    std::fs::write(
        dir.path().join("Plan.md"),
        "# Plan\n\nThe launch is on Tuesday.\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    save(
        &open,
        "Plan.md",
        &read.hash,
        "# Plan\n\nThe launch is on Friday.\n",
    );
    let on_disk =
        std::fs::read_to_string(dir.path().join("Plan.md")).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        on_disk.contains("Tuesday") && on_disk.contains("Friday"),
        "{on_disk}"
    );
    assert!(on_disk.contains("> [!conflict]"), "{on_disk}");
}
