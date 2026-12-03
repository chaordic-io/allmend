// SPDX-License-Identifier: AGPL-3.0-or-later
//! Concurrent writers on one file (E13; R-3.3.6, R-3.3.7, R-3.3.9): threads of this process, a
//! second process (this test binary run again) and an outside editor that saves through a
//! temporary file and a rename, all at once. Nothing may be lost silently: every vault operation
//! is in the final file or history shows the outside save that dropped it, every outside save
//! is in the final file or in history, and the log has exactly one record per vault write.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use vault_core::history::{Actor, ChangeRecord, parse_log};
use vault_core::paths::VaultPath;
use vault_core::vault::{Fs, NativeFs, RetryError, Vault, VaultEnv, WriteOutcome};

use super::{native_vault, p};

const CHILD_DIR: &str = "VAULTIO_CHILD_DIR";
const CHILD_OUT: &str = "VAULTIO_CHILD_OUT";
const THREADS: usize = 6;
const OPS_PER_THREAD: usize = 20;
const CHILD_OPS: usize = 40;
const EDITOR_SAVES: usize = 25;
const RETRIES: usize = 10;

fn append_line(
    vault: &Vault,
    path: &VaultPath,
    actor: &Actor,
    line: &str,
) -> Result<WriteOutcome, RetryError<()>> {
    vault.write_with_retry(path, actor, RETRIES, |current| {
        Ok(Some(format!("{}{line}\n", current.unwrap_or_default())))
    })
}

/// The second process: does nothing unless the parent test started it.
#[test]
fn child_writer() {
    let (Ok(dir), Ok(out)) = (std::env::var(CHILD_DIR), std::env::var(CHILD_OUT)) else {
        return;
    };
    let fs_impl: Arc<dyn Fs> = Arc::new(NativeFs::new(&dir));
    let vault = Vault::open(fs_impl, VaultEnv::system().unwrap()).unwrap();
    let actor = Actor::Device("child".into());
    let mut done = Vec::new();
    for i in 0..CHILD_OPS {
        let line = format!("child-{i}");
        match append_line(&vault, &p("Inbox.md"), &actor, &line) {
            Ok(WriteOutcome::Written(_)) => done.push(line),
            Ok(other) => panic!("{other:?}"),
            Err(RetryError::Conflict { .. }) => {}
            Err(e) => panic!("{e:?}"),
        }
    }
    fs::write(out, done.join("\n")).unwrap();
}

/// Saves like an editor: read, change, write a temporary file, rename it over the file.
fn editor_save(root: &Path, n: usize) -> String {
    let target = root.join("Inbox.md");
    let line = format!("editor-{n}");
    let current = fs::read_to_string(&target).unwrap();
    std::thread::sleep(Duration::from_millis(2)); // the user is typing
    let temp: PathBuf = root.join(format!(".Inbox.md.swp{n}"));
    fs::write(&temp, format!("{current}{line}\n")).unwrap();
    fs::rename(&temp, &target).unwrap();
    line
}

fn blob_text(vault: &Vault, hash: Option<vault_core::vault::ContentHash>) -> String {
    hash.map_or_else(String::new, |h| {
        String::from_utf8(vault.history().blob(&h).unwrap().expect("blob present")).unwrap()
    })
}

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
#[allow(clippy::too_many_lines)] // one scenario, checked step by step
#[test]
fn r_3_3_7_threads_a_second_process_and_an_editor_lose_nothing() {
    // R-3.3.6, R-3.3.7, R-3.3.9
    let (dir, vault) = native_vault();
    let root = dir.path().to_path_buf();
    let inbox = p("Inbox.md");
    let out_dir = tempfile::tempdir().unwrap();
    let child_out = out_dir.path().join("child.txt");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "concurrency::child_writer",
            "--test-threads=1",
            "--quiet",
        ])
        .env(CHILD_DIR, &root)
        .env(CHILD_OUT, &child_out)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let (thread_lines, editor_lines) = std::thread::scope(|scope| {
        let editor = {
            let root = root.clone();
            let stop = Arc::clone(&stop);
            scope.spawn(move || {
                let mut lines = Vec::new();
                for n in 0..EDITOR_SAVES {
                    if stop.load(Ordering::SeqCst) && n > 5 {
                        break;
                    }
                    lines.push(editor_save(&root, n));
                    std::thread::sleep(Duration::from_millis(3));
                }
                lines
            })
        };
        let workers: Vec<_> = (0..THREADS)
            .map(|t| {
                let vault = vault.clone();
                let inbox = inbox.clone();
                scope.spawn(move || {
                    let actor = Actor::Agent(format!("thread-{t}"));
                    let mut done = Vec::new();
                    for i in 0..OPS_PER_THREAD {
                        let line = format!("t{t}-{i}");
                        match append_line(&vault, &inbox, &actor, &line) {
                            Ok(WriteOutcome::Written(record)) => done.push((line, record)),
                            Ok(other) => panic!("{other:?}"),
                            Err(RetryError::Conflict { .. }) => {} // reported, not silent
                            Err(e) => panic!("{e:?}"),
                        }
                    }
                    done
                })
            })
            .collect();
        let lines: Vec<(String, ChangeRecord)> = workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect();
        stop.store(true, Ordering::SeqCst);
        (lines, editor.join().unwrap())
    });
    assert!(child.wait().unwrap().success(), "the second process failed");
    let child_lines: Vec<String> = fs::read_to_string(&child_out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    // Record the editor's last save if no vault write followed it.
    vault.reconcile(&Actor::External).unwrap();

    let final_text = fs::read_to_string(root.join("Inbox.md")).unwrap();
    let final_lines: HashSet<&str> = final_text.lines().collect();
    let log_bytes = fs::read(root.join(".allmend/local/history/log.jsonl")).unwrap();
    let (records, consumed, corrupt) = parse_log(&log_bytes);
    assert_eq!(corrupt, 0, "every log line parses");
    assert_eq!(consumed, log_bytes.len(), "no partial line left");
    let inbox_records: Vec<&ChangeRecord> = records.iter().filter(|r| r.path == inbox).collect();

    // One record per successful vault write, by its actor.
    let vault_records = inbox_records
        .iter()
        .filter(|r| r.actor != Actor::External && r.actor != Actor::System)
        .count();
    assert_eq!(vault_records, thread_lines.len() + child_lines.len());
    assert!(
        thread_lines.len() + child_lines.len() > THREADS * OPS_PER_THREAD / 2,
        "most ops succeed"
    );

    // Each record starts where the one before ended: no version appeared unrecorded.
    for pair in inbox_records.windows(2) {
        assert_eq!(pair[1].before, pair[0].after, "gap before {:?}", pair[1]);
    }
    let last = inbox_records.last().unwrap();
    assert_eq!(
        last.after,
        Some(vault_core::vault::ContentHash::of(final_text.as_bytes()))
    );

    // Every vault op is in the final file, or a later outside save dropped it, visibly.
    let child_set: HashSet<&str> = child_lines.iter().map(String::as_str).collect();
    let ops = thread_lines
        .iter()
        .map(|(line, record)| (line.as_str(), Some(record.id.clone())))
        .chain(child_set.iter().map(|line| (*line, None)));
    for (line, id) in ops {
        if final_lines.contains(line) {
            continue;
        }
        let written_at = match id {
            Some(id) => inbox_records.iter().position(|r| r.id == id).unwrap(),
            None => inbox_records
                .iter()
                .position(|r| {
                    r.actor == Actor::Device("child".into())
                        && blob_text(&vault, r.after).lines().any(|l| l == line)
                })
                .unwrap(),
        };
        let dropped_by_editor = inbox_records[written_at + 1..].iter().any(|r| {
            r.actor == Actor::External && !blob_text(&vault, r.after).lines().any(|l| l == line)
        });
        assert!(
            dropped_by_editor,
            "{line} vanished without a recorded outside change"
        );
    }

    // Every editor save is in the final file or in history.
    let blobs: Vec<String> = inbox_records
        .iter()
        .map(|r| blob_text(&vault, r.after))
        .collect();
    for line in &editor_lines {
        let kept = final_lines.contains(line.as_str())
            || blobs.iter().any(|b| b.lines().any(|l| l == line));
        assert!(kept, "{line} was lost");
    }
    let external = inbox_records
        .iter()
        .filter(|r| r.actor == Actor::External)
        .count();
    let missing = thread_lines
        .iter()
        .filter(|(l, _)| !final_lines.contains(l.as_str()))
        .count()
        + child_lines
            .iter()
            .filter(|l| !final_lines.contains(l.as_str()))
            .count();
    eprintln!(
        "vault ops written: {} (threads {}, child {}); outside saves: {}, recorded as external: {external}; ops an outside save dropped: {missing}",
        thread_lines.len() + child_lines.len(),
        thread_lines.len(),
        child_lines.len(),
        editor_lines.len(),
    );
    // The editor's temporary files are gone; the vault left none.
    let leftovers: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".allmend-tmp-") || n.contains(".swp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn r_3_3_7_many_threads_without_outside_writes_never_conflict() {
    // R-3.3.6, R-3.3.7: vault writers serialise on the lock, so with no outside program every
    // operation succeeds on the first attempt and all of them are in the file.
    let (_dir, vault) = native_vault();
    let path = p("counter.md");
    std::thread::scope(|scope| {
        for t in 0..8 {
            let vault = vault.clone();
            let path = path.clone();
            scope.spawn(move || {
                for i in 0..15 {
                    let out = append_line(
                        &vault,
                        &path,
                        &Actor::Agent(format!("a{t}")),
                        &format!("{t}-{i}"),
                    );
                    assert!(matches!(out, Ok(WriteOutcome::Written(_))), "{out:?}");
                }
            });
        }
    });
    let text = vault.read(&path).unwrap().unwrap().content;
    assert_eq!(text.lines().count(), 120);
    let records = vault.history().records().unwrap();
    let on_path: Vec<_> = records.iter().filter(|r| r.path == path).collect();
    assert_eq!(on_path.len(), 120);
    assert!(on_path.iter().all(|r| r.actor != Actor::External));
    assert_eq!(vault.history().corrupt_lines(), 0);
}
