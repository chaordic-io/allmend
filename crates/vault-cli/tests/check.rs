// SPDX-License-Identifier: AGPL-3.0-or-later
//! `allmend check` (R-3.3.93) against the app's side of the check run in this process, with a
//! real watcher; and the error a vault of another user's files gives (R-3.3.94).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use vault_core::vault::probe::{self, Line, Status, Timings};
use vault_core::vault::{NativeFs, Vault, VaultEnv, WatchEvent, WatchOptions, Watcher};

const BIN: &str = env!("CARGO_BIN_EXE_allmend");

/// The exit code, stdout and stderr of one run of the binary in `cwd`.
struct Run {
    code: i32,
    out: String,
    err: String,
}

impl From<std::process::Output> for Run {
    fn from(o: std::process::Output) -> Self {
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
        Self {
            code: o.status.code().unwrap_or(-1),
            out: text(o.stdout),
            err: text(o.stderr),
        }
    }
}

/// One run of the binary; every outcome these tests meet is expected, so none logs an error
/// (E9).
fn allmend(cwd: &Path, args: &[&str]) -> Run {
    let mut cmd = Command::new(BIN);
    cmd.envs(test_support::no_user_data());
    cmd.current_dir(cwd)
        .env("ALLMEND_LOG", "error")
        .env("TZ", "UTC");
    let run = Run::from(cmd.args(args).output().unwrap());
    let errors = test_support::error_log_lines(&run.err);
    assert!(errors.is_empty(), "{args:?} logged errors: {errors:?}");
    run
}

fn init() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let r = allmend(dir.path(), &["init", dir.path().to_str().unwrap()]);
    assert_eq!(r.code, 0, "{}", r.err);
    dir
}

/// The app's side: the code, the check's host on a thread, the watcher, the codes it saw.
type AppSide = (
    String,
    std::thread::JoinHandle<Option<probe::CheckResult>>,
    Watcher,
    Arc<Mutex<BTreeSet<String>>>,
);

/// The app's side: a watcher noting probe codes, and the check's host on a thread.
fn app_side(root: &Path) -> AppSide {
    let vault = Vault::open(Arc::new(NativeFs::new(root)), VaultEnv::system().unwrap()).unwrap();
    let watcher = Watcher::start(vault, root, WatchOptions::default()).unwrap();
    let seen = Arc::new(Mutex::new(BTreeSet::new()));
    let fs = NativeFs::new(root);
    let code = probe::start(&fs, jiff::Timestamp::now()).unwrap();
    let host = {
        let (code, seen) = (code.clone(), Arc::clone(&seen));
        std::thread::spawn(move || {
            let event = || seen.lock().unwrap().contains(&code);
            probe::host(&fs, &code, &event, Timings::default()).unwrap()
        })
    };
    (code, host, watcher, seen)
}

/// Moves the watcher's probe events into `seen` while `f` runs on another thread.
fn pumping<T: Send>(
    watcher: &Watcher,
    seen: &Arc<Mutex<BTreeSet<String>>>,
    f: impl FnOnce() -> T + Send,
) -> T {
    std::thread::scope(|s| {
        let work = s.spawn(f);
        while !work.is_finished() {
            if let Ok(WatchEvent::Probe { code }) =
                watcher.events().recv_timeout(Duration::from_millis(20))
            {
                seen.lock().unwrap().insert(code);
            }
        }
        work.join().unwrap()
    })
}

#[test]
fn r_3_3_93_check_passes_on_a_shared_folder_and_both_sides_agree() {
    let dir = init();
    let root = dir.path().canonicalize().unwrap();
    for json in [false, true] {
        let run = check_against_the_app(&root, json);
        if json {
            // R-3.3.93's `--json`: `checked` with the result.
            let value: serde_json::Value = serde_json::from_str(&run.out).unwrap();
            assert_eq!(value["outcome"], "checked", "{value}");
            let keys: BTreeSet<&str> = value["result"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert!(
                [
                    "same_vault",
                    "writes_reach_app",
                    "locks_shared",
                    "owned_by_you",
                    "mount",
                    "exchange"
                ]
                .iter()
                .all(|k| keys.contains(k)),
                "{value}"
            );
            for line in [
                "same_vault",
                "writes_reach_app",
                "locks_shared",
                "owned_by_you",
            ] {
                assert_eq!(value["result"][line], "pass", "{value}");
            }
        } else {
            assert!(run.out.starts_with(
                "✓ same vault\n✓ the agent's writes reach the app\n✓ locks shared\n✓ files owned by you\n"
            ), "{}", run.out);
        }
    }
    // Nothing was left in the vault or recorded in history.
    let r = allmend(
        &root,
        &["--vault", root.to_str().unwrap(), "history", "--json"],
    );
    assert!(!r.out.contains("probe"), "{}", r.out);
    let left: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.contains("probe"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Runs `allmend check` (in `--json` when `json`) against the app's side of a new check, and
/// asserts that it passed and that both sides agree.
fn check_against_the_app(root: &Path, json: bool) -> Run {
    let (code, host, watcher, seen) = app_side(root);
    std::thread::sleep(Duration::from_millis(100)); // the watcher is live
    let lower = code.to_lowercase();
    let v = root.to_str().unwrap();
    let mut args = vec!["--vault", v];
    if json {
        args.push("--json");
    }
    args.extend(["check", "--code", &lower]);
    let (run, result) = pumping(&watcher, &seen, || {
        let run = allmend(root, &args);
        // The app's side ends with its result once the command has it.
        let result = host.join().unwrap().unwrap();
        (run, result)
    });
    assert_eq!(run.code, 0, "{}{}", run.out, run.err);
    assert!(result.all_pass(), "{result:?}");
    assert_eq!(result.writes_reach_app, Line::Pass);
    assert_eq!(
        probe::status(&NativeFs::new(root), &code),
        Status::Done { result }
    );
    run
}

#[test]
fn r_3_3_93_check_names_what_is_wrong_and_exits_with_its_code() {
    let dir = init();
    let v = dir.path().to_str().unwrap();
    // No check with that code in this folder: another folder mounted.
    let r = allmend(dir.path(), &["--vault", v, "check", "--code", "K7Q2XM"]);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(
        r.out
            .starts_with("✗ same vault\n  This folder has no check"),
        "{}",
        r.out
    );
    let r = allmend(
        dir.path(),
        &["--vault", v, "--json", "check", "--code", "K7Q2XM"],
    );
    let value: serde_json::Value = serde_json::from_str(&r.out).unwrap();
    assert_eq!(value["outcome"], "not_found");
    // Not a code at all.
    let r = allmend(dir.path(), &["--vault", v, "check", "--code", "nope"]);
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("is not a check code"), "{}", r.err);
    // Not a vault: the wrong folder mounted.
    let empty = tempfile::tempdir().unwrap();
    let r = allmend(
        empty.path(),
        &[
            "--vault",
            empty.path().to_str().unwrap(),
            "check",
            "--code",
            "K7Q2XM",
        ],
    );
    assert_eq!(r.code, 3, "{}", r.err);
    assert!(r.err.contains("is no vault"), "{}", r.err);
}

#[cfg(target_os = "linux")]
#[test]
fn r_3_3_94_a_vault_of_another_users_files_says_how_to_run_the_container() {
    // The lock file's folder belongs to root (`.allmend/local` leads to `/`), as a vault does
    // to a container running as another user: a write fails with exit 3, saying why and how.
    if rustix_is_root() {
        return;
    }
    let dir = init();
    let local = dir.path().join(".allmend/local");
    std::fs::remove_dir_all(&local).unwrap();
    std::os::unix::fs::symlink("/", &local).unwrap();
    let v = dir.path().to_str().unwrap();
    let before = files_of(dir.path());
    let r = allmend(dir.path(), &["--vault", v, "add", "Buy milk"]);
    assert_eq!(r.code, 3, "{}{}", r.out, r.err);
    // Nothing is written (R-3.3.94): no file in the vault changed, none was added.
    assert_eq!(files_of(dir.path()), before);
    assert!(
        r.err.contains("the vault's files belong to another user")
            && r.err.contains("--user \"$(id -u):$(id -g)\"")
            && r.err.contains("--userns=keep-id"),
        "{}",
        r.err
    );
}

/// Every file under `dir` with its content, without following links.
#[cfg(target_os = "linux")]
fn files_of(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut out = std::collections::BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(at) = todo.pop() {
        for entry in std::fs::read_dir(&at).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                todo.push(entry.path());
            } else if kind.is_file() {
                let rel = entry
                    .path()
                    .strip_prefix(dir)
                    .unwrap()
                    .display()
                    .to_string();
                out.insert(rel, std::fs::read(entry.path()).unwrap());
            }
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn rustix_is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|l| l.split_whitespace().nth(1))
        == Some("0")
}
