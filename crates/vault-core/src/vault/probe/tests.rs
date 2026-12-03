#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::vault::{LOCAL_DIR, TEMP_MARKER, is_unlisted, is_watch_ignored};

fn fast() -> Timings {
    Timings {
        poll: Duration::from_millis(5),
        answer: Duration::from_secs(5),
        event: Duration::from_millis(300),
    }
}

fn vault() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(LOCAL_DIR)).unwrap();
    dir
}

/// Runs both sides at once, the sandbox's on `sandbox_fs`; the app's watcher "sees" the event
/// when `event` says so.
fn run(
    app: &NativeFs,
    sandbox_fs: NativeFs,
    event: bool,
) -> (Option<CheckResult>, SandboxOutcome, String) {
    let code = start(app, Timestamp::now()).unwrap();
    let theirs = {
        let code = code.clone();
        std::thread::spawn(move || sandbox(&sandbox_fs, &code, fast()).unwrap())
    };
    let seen = move || event;
    let result = host(app, &code, &seen, fast()).unwrap();
    (result, theirs.join().unwrap(), code)
}

#[test]
fn r_3_3_93_the_names_stay_out_of_listings_history_and_sync() {
    assert!(PROBE_DIR.starts_with(LOCAL_DIR));
    assert!(EVENT_PREFIX.contains(TEMP_MARKER));
    assert!(is_unlisted(&format!("{PROBE_DIR}/ABCDEF.app.json")));
    assert!(is_unlisted(&format!("{EVENT_PREFIX}ABCDEF")));
    assert!(is_watch_ignored(&format!("{EVENT_PREFIX}ABCDEF")));
    assert_eq!(event_code(&format!("{EVENT_PREFIX}K7Q2XM")), Some("K7Q2XM"));
    assert_eq!(event_code(&format!("Sub/{EVENT_PREFIX}K7Q2XM")), None);
    assert_eq!(event_code(&format!("{EVENT_PREFIX}K7Q2XM/x")), None);
    assert_eq!(event_code("K7Q2XM"), None);
}

#[test]
fn r_3_3_93_codes_are_typed_back_forgivingly() {
    assert_eq!(normalise("k7q-2xm").as_deref(), Some("K7Q2XM"));
    assert_eq!(normalise(" K7Q2XM ").as_deref(), Some("K7Q2XM"));
    assert_eq!(normalise("K7Q2X"), None, "too short");
    assert_eq!(normalise("K7Q2X0"), None, "0 is not a code letter");
    for _ in 0..50 {
        let code = new_code();
        assert_eq!(normalise(&code).as_deref(), Some(code.as_str()));
    }
}

#[test]
fn r_3_3_93_a_shared_mount_passes_every_line() {
    let dir = vault();
    let app = NativeFs::new(dir.path());
    let (result, outcome, code) = run(&app, NativeFs::new(dir.path()), true);
    let result = result.unwrap();
    assert_eq!(result.same_vault, Line::Pass);
    assert_eq!(result.writes_reach_app, Line::Pass);
    assert_eq!(result.locks_shared, Line::Pass);
    assert_eq!(result.owned_by_you, Line::Pass);
    assert_eq!(result.kernel_locks_shared, Some(true));
    assert!(result.all_pass());
    if cfg!(target_os = "linux") {
        assert_eq!(result.mount, Some(Mount::Local));
    }
    assert_eq!(
        outcome,
        SandboxOutcome::Checked {
            result: result.clone()
        }
    );
    assert_eq!(status(&app, &code), Status::Done { result });
    // Nothing is left in the vault's root, nothing was listed, and the lock is free again.
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from(".allmend")]);
    assert!(app.list().unwrap().files.is_empty(), "nothing listed");
    assert_eq!(
        app.try_lock_once().unwrap(),
        LockTry {
            kernel_free: true,
            folder_free: true
        }
    );
    assert!(
        !app.exists(&sandbox_path(&code)).unwrap(),
        "the sandbox's file is gone"
    );
}

#[test]
fn r_3_3_93_a_lock_that_does_not_cross_the_mount_fails_its_line() {
    // The sandbox's lock file and lock folder are where the app can't see them (a mount the
    // lock does not cross: a synchronized share).
    let dir = vault();
    let elsewhere = tempfile::tempdir().unwrap();
    let app = NativeFs::new(dir.path());
    let sandbox_fs = NativeFs::new(dir.path()).with_private_locks(elsewhere.path());
    let (result, _, _) = run(&app, sandbox_fs, true);
    let result = result.unwrap();
    assert_eq!(result.locks_shared, Line::Fail);
    assert_eq!(result.kernel_locks_shared, Some(false));
    assert_eq!(result.same_vault, Line::Pass);
    assert!(!result.all_pass());
}

#[test]
fn r_3_3_93_an_event_the_app_never_sees_fails_its_line() {
    let dir = vault();
    let app = NativeFs::new(dir.path());
    let (result, _, _) = run(&app, NativeFs::new(dir.path()), false);
    let result = result.unwrap();
    assert_eq!(result.writes_reach_app, Line::Fail);
    assert_eq!(result.locks_shared, Line::Pass);
}

#[test]
fn r_3_3_93_another_folder_or_an_old_code_is_said_so() {
    let dir = vault();
    let other = vault();
    let app = NativeFs::new(dir.path());
    let code = start(&app, Timestamp::now()).unwrap();
    assert_eq!(
        sandbox(&NativeFs::new(other.path()), &code, fast()).unwrap(),
        SandboxOutcome::NotFound
    );
    assert_eq!(status(&app, &code), Status::Waiting);
    // A code that expires before the sandbox answers.
    let mut file: AppFile = read(&app, &app_path(&code)).unwrap();
    file.expires = Timestamp::now() - SignedDuration::from_secs(1);
    write(&app, &app_path(&code), &file).unwrap();
    assert_eq!(host(&app, &code, &|| true, fast()).unwrap(), None);
    assert_eq!(status(&app, &code), Status::Expired);
    assert_eq!(
        sandbox(&app, &code, fast()).unwrap(),
        SandboxOutcome::Expired
    );
    // The next check sweeps it away.
    let next = start(&app, Timestamp::now()).unwrap();
    assert_eq!(status(&app, &code), Status::Gone);
    assert_eq!(status(&app, &next), Status::Waiting);
}

#[test]
fn r_3_3_93_a_cancelled_check_stops_the_app_s_side() {
    let dir = vault();
    let app = Arc::new(NativeFs::new(dir.path()));
    let code = start(&app, Timestamp::now()).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let waiting = {
        let (app, code, done) = (Arc::clone(&app), code.clone(), Arc::clone(&done));
        std::thread::spawn(move || {
            let r = host(&app, &code, &|| true, fast()).unwrap();
            done.store(true, Ordering::SeqCst);
            r
        })
    };
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !done.load(Ordering::SeqCst),
        "still waiting for the sandbox"
    );
    cancel(&app, &code);
    assert_eq!(waiting.join().unwrap(), None);
    assert_eq!(status(app.as_ref(), &code), Status::Gone);
}

#[test]
fn r_3_3_93_without_the_app_the_sandbox_says_what_it_can() {
    // The app's file is there, but the app isn't running its side (closed meanwhile).
    let dir = vault();
    let app = NativeFs::new(dir.path());
    let code = start(&app, Timestamp::now()).unwrap();
    let timings = Timings {
        answer: Duration::from_millis(100),
        ..fast()
    };
    let SandboxOutcome::NoAnswer { result } = sandbox(&app, &code, timings).unwrap() else {
        panic!("expected no answer")
    };
    assert_eq!(result.same_vault, Line::Pass);
    // R-3.3.93: "files owned by you" includes that the files the sandbox creates belong to the
    // app's user, which only the app's side compares; alone, the sandbox has not checked it.
    assert_eq!(result.owned_by_you, Line::NotChecked);
    assert_eq!(result.locks_shared, Line::NotChecked);
    assert_eq!(result.writes_reach_app, Line::NotChecked);
}

#[cfg(unix)]
#[test]
fn r_3_3_93_a_vault_the_sandbox_may_not_write_is_said_so() {
    use std::os::unix::fs::PermissionsExt as _;
    if rustix::process::geteuid().is_root() {
        return; // root writes anything: there is nothing to refuse
    }
    let dir = vault();
    let app = NativeFs::new(dir.path());
    let code = start(&app, Timestamp::now()).unwrap();
    let local = dir.path().join(LOCAL_DIR);
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o555)).unwrap();
    let outcome = sandbox(&app, &code, fast());
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(outcome.unwrap(), SandboxOutcome::NotWritable { .. }),
        "refused for want of permission"
    );
}

#[cfg(unix)]
#[test]
fn r_3_3_93_a_linked_probe_folder_is_not_swept() {
    // A sandbox that writes the vault replaces the probe folder (or `.allmend/local`) with a
    // link to a folder of the person's; starting a check removes nothing there (R-3.3.1;
    // docs/decisions/2026-11-27-paths-through-a-symlink-are-refused.md).
    let outside = tempfile::tempdir().unwrap();
    for name in ["report.pdf", "ABCDEF.app.json", "ABCDEF.sandbox.json"] {
        std::fs::write(outside.path().join(name), b"keep").unwrap();
    }
    for linked in [PROBE_DIR, LOCAL_DIR] {
        let dir = vault();
        let link = dir.path().join(linked);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&link);
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        let app = NativeFs::new(dir.path());
        let _ = start(&app, Timestamp::now());
        for name in ["report.pdf", "ABCDEF.app.json", "ABCDEF.sandbox.json"] {
            assert!(outside.path().join(name).exists(), "{linked}: {name} kept");
        }
    }
}

#[test]
fn r_3_3_93_a_stray_file_in_the_probe_folder_does_not_stop_a_check() {
    // Names that are no check's file, some of them no portable vault path (a reserved name, a
    // forbidden character), are left alone, and the check starts.
    let dir = vault();
    let probe = dir.path().join(PROBE_DIR);
    std::fs::create_dir_all(&probe).unwrap();
    let mut stray = vec!["notes.md", "abcdef.app.json", "ABCDEF.other.json"];
    if cfg!(unix) {
        // Names Windows itself refuses.
        stray.extend(["aux.json", "con.txt", "a:b.json", "x?.json"]);
    }
    for name in &stray {
        std::fs::write(probe.join(name), b"{}").unwrap();
    }
    std::fs::write(probe.join("ABCDEF.sandbox.json"), b"{}").unwrap(); // no app file: expired
    let app = NativeFs::new(dir.path());
    let code = start(&app, Timestamp::now()).unwrap();
    assert_eq!(status(&app, &code), Status::Waiting);
    for name in &stray {
        assert!(probe.join(name).exists(), "{name} left alone");
    }
    assert!(
        !probe.join("ABCDEF.sandbox.json").exists(),
        "an expired check's file is swept"
    );
}

#[test]
fn r_3_3_93_the_code_lasts_ten_minutes() {
    // The Connect dialog says so in every catalogue (`connect.probe.run`, app/src/i18n/locales/)
    // and R-3.3.93 specifies it; change them together.
    assert_eq!(CODE_LIFETIME, SignedDuration::from_mins(10));
}

#[test]
fn r_3_3_93_the_listed_names_are_the_serialised_ones() {
    // Fails to compile when a value is added, so the lists below are updated with it.
    let every = |l: Line, s: &Status| match (l, s) {
        (
            Line::Pass | Line::Fail | Line::NotChecked,
            Status::Waiting
            | Status::Running
            | Status::Done { .. }
            | Status::Expired
            | Status::Gone,
        ) => (),
    };
    every(Line::Pass, &Status::Gone);
    let lines: Vec<String> = Line::ALL
        .iter()
        .map(|l| {
            serde_json::to_value(l)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(lines, ["pass", "fail", "not_checked"]);
    let result = CheckResult {
        same_vault: Line::Pass,
        writes_reach_app: Line::Pass,
        locks_shared: Line::Pass,
        owned_by_you: Line::Pass,
        mount: None,
        exchange: None,
        kernel_locks_shared: None,
    };
    let states: Vec<String> = [
        Status::Waiting,
        Status::Running,
        Status::Done { result },
        Status::Expired,
        Status::Gone,
    ]
    .iter()
    .map(|s| {
        serde_json::to_value(s).unwrap()["state"]
            .as_str()
            .unwrap()
            .to_owned()
    })
    .collect();
    assert_eq!(states, Status::STATES);
}
