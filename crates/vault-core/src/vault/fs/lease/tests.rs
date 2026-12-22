// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lock folder (R-3.3.7; docs/decisions/2026-11-30-writers-also-take-a-lock-directory-with-a-lease-so-the-write.md):
//! its pure parts as properties, then the lock on real folders with the kernel lock switched
//! off, as on a mount whose kernel locks stay on one side: threads and processes exclude each
//! other, a killed holder's folder is broken, two breakers at once break it once, a writer that
//! lost its lock writes nothing, and the beat keeps a long hold.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;
use crate::history::Actor;
use crate::paths::VaultPath;
use crate::vault::fs::native::Seams;
use crate::vault::{
    ContentHash, Fs, FsError, LOCAL_DIR, NativeFs, NewContent, RetryError, SwapOutcome, Vault,
    VaultConfig, VaultEnv, WriteOutcome,
};

mod race;

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

/// Switches for a writer whose kernel lock does not reach the others (a VM's shared folder),
/// with a short lease, so a stale folder is broken within a test.
pub(super) fn across_kernels(lease_ms: u64, beat_ms: u64) -> Seams {
    Seams {
        kernel_lock: false,
        lock_dir: true,
        lease: LeaseConfig {
            lease: Duration::from_millis(lease_ms),
            beat: Duration::from_millis(beat_ms),
            liveness: true,
        },
        swap_pause: Duration::ZERO,
        before_write: None,
    }
}

fn local(root: &Path) -> std::path::PathBuf {
    root.join(LOCAL_DIR)
}

/// What `.allmend/local/` holds of the lock folder and its broken or released copies.
fn lock_entries(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(local(root)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(LOCK_DIR))
        .collect();
    names.sort();
    names
}

/// A lock folder left by a holder that is gone and never beats again, as a crash leaves it.
fn leave_stale_folder(root: &Path, record: &[u8]) {
    let dir = local(root).join(LOCK_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(record_name("elsewhere")), record).unwrap();
}

/// The one record in the lock folder of the vault at `root`.
fn the_record(root: &Path) -> OwnerRecord {
    look(&local(root).join(LOCK_DIR))
        .unwrap()
        .unwrap()
        .only_record()
        .unwrap()
}

fn foreign_record() -> Vec<u8> {
    OwnerRecord {
        token: "elsewhere".into(),
        pid: 1,
        kernel: Some("another-kernel".into()),
        pidns: None,
        start: None,
        device: None,
        beat: 7,
    }
    .to_bytes()
}

// ---- pure parts -----------------------------------------------------------------------------

#[test]
fn r_3_3_7_stat_lines_give_state_and_start() {
    // R-3.3.7: a command name may hold spaces and parentheses; the fields follow the last `)`.
    let line =
        "4242 (my (odd) cmd) S 1 4242 4242 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 98765 1000 10";
    assert_eq!(parse_stat(line), Some(('S', 98_765)));
    assert_eq!(parse_stat("1 (z) Z 0 0"), None); // too short
    assert_eq!(parse_stat("no parenthesis"), None);
    assert_eq!(
        parse_stat("1 (x) R 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 nope"),
        None
    );
}

proptest! {
    #[test]
    fn r_3_3_7_stat_parse_finds_the_fields_after_any_name(
        name in "[ -~]{0,20}",
        state in prop::sample::select(vec!['R', 'S', 'D', 'Z', 'T', 'X']),
        start in any::<u64>(),
        pid in 1u32..4_000_000,
    ) {
        // R-3.3.7
        let fields: Vec<String> = (4..22).map(|n| n.to_string()).collect();
        let line = format!("{pid} ({name}) {state} {} {start} 0 0\n", fields.join(" "));
        prop_assert_eq!(parse_stat(&line), Some((state, start)));
    }

    #[test]
    fn r_3_3_7_owner_records_round_trip(
        token in "[0-9a-f]{1,32}",
        pid in any::<u32>(),
        kernel in proptest::option::of("[0-9a-f-]{1,36}"),
        pidns in proptest::option::of("pid:\\[[0-9]{1,12}\\]"),
        start in proptest::option::of(any::<u64>()),
        device in proptest::option::of("[0-9a-f]{32}"),
        beat in any::<u64>(),
    ) {
        // R-3.3.7, R-3.3.115
        let record = OwnerRecord { token, pid, kernel, pidns, start, device, beat };
        prop_assert_eq!(OwnerRecord::parse(&record.to_bytes()), Some(record));
    }

    /// Two looks at the lock folder give the same fingerprint only when they saw the same:
    /// a beat, a new holder or an unreadable record is always a change.
    #[test]
    fn r_3_3_7_fingerprints_tell_looks_apart(
        a in prop::collection::vec(("[a-z.-]{1,6}", proptest::option::of(prop::collection::vec(any::<u8>(), 0..6))), 0..4),
        b in prop::collection::vec(("[a-z.-]{1,6}", proptest::option::of(prop::collection::vec(any::<u8>(), 0..6))), 0..4),
    ) {
        // R-3.3.7
        let (a, b) = (Look { entries: a }, Look { entries: b });
        prop_assert_eq!(a.fingerprint() == b.fingerprint(), a == b);
    }

    /// A waiter judges a folder stale exactly when its looks saw the same record for the whole
    /// lease, timed on the waiter's clock alone.
    #[test]
    fn r_3_3_7_stale_only_after_the_same_record_for_the_lease(
        looks in prop::collection::vec((0u8..3, 0u64..40), 1..60),
    ) {
        // R-3.3.7
        let lease = Duration::from_millis(100);
        let base = Instant::now();
        let mut watch = Watch::default();
        let mut at = Duration::ZERO;
        let mut run: Option<(u8, Duration)> = None;
        for (content, step) in looks {
            at += Duration::from_millis(step);
            let stale = watch.stale(&[content], base + at, lease);
            let since = match run {
                Some((c, since)) if c == content => since,
                _ => at,
            };
            run = Some((content, since));
            prop_assert_eq!(stale, at.saturating_sub(since) >= lease);
            if stale {
                watch.reset();
                run = None;
            }
        }
    }
}

#[test]
fn r_3_3_7_a_holder_is_gone_only_when_known_dead_here() {
    // R-3.3.7: only a holder on this kernel and in this process namespace can be looked up.
    let me = Identity {
        pid: 10,
        kernel: Some("k".into()),
        pidns: Some("pid:[1]".into()),
        start: Some(5),
    };
    let record = |kernel: Option<&str>, pidns: Option<&str>, start: Option<u64>| OwnerRecord {
        token: "t".into(),
        pid: 20,
        kernel: kernel.map(str::to_owned),
        pidns: pidns.map(str::to_owned),
        start,
        device: None,
        beat: 0,
    };
    let here = record(Some("k"), Some("pid:[1]"), Some(9));
    assert!(holder_gone(&here, &me, |_| Alive::No));
    assert!(holder_gone(&here, &me, |_| Alive::Started(8))); // the pid was reused
    assert!(!holder_gone(&here, &me, |_| Alive::Started(9)));
    assert!(!holder_gone(&here, &me, |_| Alive::Unknown));
    // Another kernel, another namespace, or no identity: only the lease decides.
    for other in [
        record(Some("k2"), Some("pid:[1]"), Some(9)),
        record(Some("k"), Some("pid:[2]"), Some(9)),
        record(None, None, None),
    ] {
        assert!(!holder_gone(&other, &me, |_| Alive::No), "{other:?}");
    }
    let unknown_start = record(Some("k"), Some("pid:[1]"), None);
    assert!(!holder_gone(&unknown_start, &me, |_| Alive::Started(1)));
    let nobody = Identity {
        pid: 10,
        kernel: None,
        pidns: None,
        start: None,
    };
    assert!(!holder_gone(&record(None, None, None), &nobody, |_| {
        Alive::No
    }));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn r_3_3_7_this_process_is_alive_and_identified() {
    // R-3.3.7
    let me = Identity::current();
    assert!(
        me.kernel.is_some() && me.pidns.is_some() && me.start.is_some(),
        "{me:?}"
    );
    assert_eq!(platform::alive(me.pid), Alive::Started(me.start.unwrap()));
    assert_eq!(platform::alive(u32::MAX - 1), Alive::No);
}

#[test]
fn r_3_3_7_lock_churn_is_never_watched_listed_or_synced() {
    // R-3.3.7, R-3.3.1, R-3.3.13: the lock folder and its broken copies live in `.allmend/local/`.
    for path in [
        ".allmend/local/write.lock.d",
        ".allmend/local/write.lock.d/owner-0123abcd.json",
    ] {
        assert!(crate::vault::is_watch_ignored(path), "{path}");
        assert!(crate::vault::is_unlisted(path), "{path}");
    }
}

// ---- on real folders ------------------------------------------------------------------------

/// The child processes these tests start: each runs one role, chosen by the environment.
const CHILD_ROLE: &str = "LEASE_TEST_CHILD";
const CHILD_DIR: &str = "LEASE_TEST_DIR";
const CHILD_N: &str = "LEASE_TEST_N";

/// Runs this test binary again as a child doing `role` in `dir`.
pub(super) fn child(test: &str, role: &str, dir: &Path, extra: &[(&str, String)]) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", test, "--test-threads=1", "--quiet"])
        .env(CHILD_ROLE, role)
        .env(CHILD_DIR, dir)
        .stdout(std::process::Stdio::null());
    for (k, v) in extra {
        cmd.env(k, v);
    }
    cmd
}

/// Adds one to `counter.txt` under the lock, failing if anyone else is inside at the same
/// time (a marker file every holder creates and removes).
fn increment(fs: &NativeFs, inside: &AtomicUsize) {
    let counter = p("counter.txt");
    fs.with_lock(&mut || {
        assert_eq!(
            inside.fetch_add(1, Ordering::SeqCst),
            0,
            "two holders in this process"
        );
        let marker = fs.root().join("inside");
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
            .expect("two holders at once (another process)");
        let n: u64 = fs
            .read(&counter)?
            .map_or(0, |b| String::from_utf8(b).unwrap().parse().unwrap());
        fs.write_atomic(&counter, (n + 1).to_string().as_bytes())?;
        std::fs::remove_file(&marker).unwrap();
        inside.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    })
    .unwrap();
}

/// The children's side of the tests below.
#[test]
fn lease_child() {
    let (Ok(role), Ok(dir)) = (std::env::var(CHILD_ROLE), std::env::var(CHILD_DIR)) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    match role.as_str() {
        "increment" => {
            let n: usize = std::env::var(CHILD_N).unwrap().parse().unwrap();
            let fs = NativeFs::portable(&dir).with_seams(across_kernels(2_000, 100));
            let inside = AtomicUsize::new(0);
            for _ in 0..n {
                increment(&fs, &inside);
            }
        }
        "hold" => {
            // Takes the lock, says so, and holds it until it is killed.
            let fs = NativeFs::portable(&dir).with_seams(across_kernels(60_000, 100));
            fs.with_lock(&mut || {
                std::fs::write(dir.join("holding"), b"").unwrap();
                std::thread::sleep(Duration::from_secs(120));
                Ok(())
            })
            .unwrap();
        }
        "race" => race::run_child(&dir),
        other => panic!("unknown role {other}"),
    }
}

/// Threads of this process and two other processes, none of whose kernel locks reach the
/// others, take turns: every increment is counted once and no two are ever inside at once.
#[test]
fn r_3_3_7_lock_folder_excludes_threads_and_processes() {
    // R-3.3.7
    const THREADS: usize = 6;
    const PER_THREAD: usize = 25;
    const CHILDREN: usize = 2;
    const PER_CHILD: usize = 40;
    let dir = tempfile::tempdir().unwrap();
    let mut children: Vec<_> = (0..CHILDREN)
        .map(|_| {
            child(
                "vault::fs::lease::tests::lease_child",
                "increment",
                dir.path(),
                &[(CHILD_N, PER_CHILD.to_string())],
            )
            .spawn()
            .unwrap()
        })
        .collect();
    let inside = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(2_000, 100));
                for _ in 0..PER_THREAD {
                    increment(&fs, &inside);
                }
            });
        }
    });
    for c in &mut children {
        assert!(c.wait().unwrap().success(), "a child failed");
    }
    let fs = NativeFs::new(dir.path());
    assert_eq!(
        fs.read(&p("counter.txt")).unwrap().unwrap(),
        (THREADS * PER_THREAD + CHILDREN * PER_CHILD)
            .to_string()
            .into_bytes()
    );
    assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
}

/// Starts a child that takes the lock and holds it, waits until it does, and kills it.
fn kill_a_holder(dir: &Path) {
    let mut holder = child("vault::fs::lease::tests::lease_child", "hold", dir, &[])
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !dir.join("holding").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the holder never took the lock"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    holder.kill().unwrap();
    holder.wait().unwrap();
    assert_eq!(lock_entries(dir), vec![LOCK_DIR.to_owned()]);
}

/// A holder killed while it holds the lock leaves its folder; the next writer breaks it after
/// the lease, judged on its own clock, and writes.
#[test]
fn r_3_3_7_killed_holder_is_broken_after_the_lease() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    kill_a_holder(dir.path());
    let mut seams = across_kernels(400, 100);
    seams.lease.liveness = false; // as a waiter on another kernel sees it
    let fs = NativeFs::portable(dir.path()).with_seams(seams);
    let start = Instant::now();
    fs.with_lock(&mut || fs.write_atomic(&p("a.md"), b"after"))
        .unwrap();
    let waited = start.elapsed();
    assert!(
        waited >= Duration::from_millis(400),
        "broken before the lease: {waited:?}"
    );
    assert!(waited < Duration::from_secs(10), "{waited:?}");
    assert_eq!(fs.read(&p("a.md")).unwrap().unwrap(), b"after");
    assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
}

/// On Linux a holder of the same kernel and namespace that is no longer running is broken at
/// once, without waiting for the lease.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn r_3_3_7_killed_holder_on_this_kernel_is_broken_at_once() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    kill_a_holder(dir.path());
    let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(60_000, 100));
    let start = Instant::now();
    fs.with_lock(&mut || Ok(())).unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
}

/// A folder left empty (a crash between creating it and writing its record) and one whose
/// record is unreadable are stale after the lease too.
#[test]
fn r_3_3_7_empty_or_unreadable_folders_are_broken_after_the_lease() {
    // R-3.3.7
    for record in [None, Some(b"{not json".as_slice())] {
        let dir = tempfile::tempdir().unwrap();
        let folder = local(dir.path()).join(LOCK_DIR);
        std::fs::create_dir_all(&folder).unwrap();
        if let Some(bytes) = record {
            std::fs::write(folder.join("owner.json"), bytes).unwrap();
        }
        let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(200, 50));
        let start = Instant::now();
        fs.with_lock(&mut || Ok(())).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(200));
        assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
    }
}

/// A record that can't be made because the lock folder went meanwhile means "try again", not a
/// failure: `NotFound` everywhere, and APFS's `EINVAL` on macOS (regression, found on the first
/// macOS gate run, 2026-12-11: one of eight breakers failed with "Invalid argument").
#[test]
fn r_3_3_7_a_folder_removed_under_a_new_record_is_tried_again() {
    use std::io::{Error, ErrorKind};
    assert!(folder_gone(&Error::from(ErrorKind::NotFound)));
    let einval = Error::from_raw_os_error(22);
    assert_eq!(folder_gone(&einval), cfg!(target_vendor = "apple"));
    assert!(!folder_gone(&Error::from(ErrorKind::PermissionDenied)));
    assert!(!folder_gone(&Error::from(ErrorKind::StorageFull)));
}

/// A record created but not written or synced is taken back out and the error returned, even an
/// error a failed create would mean "folder gone" by: only the create says the folder went (the
/// review of 2026-12-11: an `EINVAL` from macOS's `F_FULLFSYNC` left this writer's own record in
/// the folder, so it waited out its own lease).
#[test]
fn r_3_3_7_a_record_that_cant_be_written_is_taken_back_out() {
    use std::io::{Error, ErrorKind};
    for error in [
        || Error::from_raw_os_error(22),
        || Error::from(ErrorKind::NotFound),
        || Error::from(ErrorKind::StorageFull),
    ] {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("lock");
        fs::create_dir(&dir).unwrap();
        let path = dir.join(record_name("0a1b"));
        let result = create_record(&dir, &path, |_| Err(error()));
        assert_eq!(result.err().map(|e| e.kind()), Some(error().kind()));
        assert!(!path.exists(), "the partial record stays: {}", error());
        assert!(!dir.exists(), "the folder it made empty stays");
    }
    // A folder removed before the create: tried again, nothing left.
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("gone");
    let made = create_record(&dir, &dir.join(record_name("0a1b")), |_| Ok(())).unwrap();
    assert!(made.is_none());
    // Created and written: the record is there.
    fs::create_dir(&dir).unwrap();
    let path = dir.join(record_name("0a1b"));
    let made = create_record(&dir, &path, |file| file.write_all(b"x")).unwrap();
    assert!(made.is_some());
    assert_eq!(fs::read(&path).unwrap(), b"x");
}

/// Several waiters find the same stale folder and break it at once: it is broken once, and
/// they then hold the lock one at a time.
#[test]
fn r_3_3_7_two_breakers_at_once_break_it_once() {
    // R-3.3.7
    const WAITERS: usize = 8;
    // A lease of 2 s, as the threads-and-children test uses: with 150 ms (beat 30 ms) the one
    // beat thread, which syncs every holder's record to disk, fell behind the lease under disk
    // load (2026-12-08, load 41), so a waiter broke a live holder's folder and two were inside.
    // R-3.3.7's safety rests on the holder raising its beat within the lease, which the real
    // 10 s lease leaves room for; the test keeps the same proportion of room for its timing.
    for _round in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        leave_stale_folder(dir.path(), &foreign_record());
        let inside = AtomicUsize::new(0);
        let barrier = std::sync::Barrier::new(WAITERS);
        std::thread::scope(|scope| {
            for _ in 0..WAITERS {
                scope.spawn(|| {
                    let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(2_000, 100));
                    barrier.wait();
                    increment(&fs, &inside);
                });
            }
        });
        assert_eq!(
            NativeFs::new(dir.path())
                .read(&p("counter.txt"))
                .unwrap()
                .unwrap(),
            WAITERS.to_string().into_bytes()
        );
        assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
    }
}

/// What another machine does when it judged this holder stale: deletes its record and takes
/// the lock with a record of its own.
fn taken_over(root: &Path) {
    let dir = local(root).join(LOCK_DIR);
    for entry in std::fs::read_dir(&dir).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    leave_stale_folder(root, &foreign_record());
}

/// A writer whose folder was taken over writes nothing that replaces content: every such
/// write fails with `LockLost`, and the files keep their content. A new file (a history blob,
/// named by its content) is still written.
#[test]
fn r_3_3_7_lost_lock_writes_nothing() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(60_000, 100));
    fs.write_atomic(&p("a.md"), b"base").unwrap();
    fs.write_atomic(&p("b.md"), b"other").unwrap();
    let base = ContentHash::of(b"base");
    fs.with_lock(&mut || {
        // While the folder is its own, writes go through.
        assert!(matches!(
            fs.swap(&p("c.md"), None, Some(b"new"))?,
            SwapOutcome::Swapped { .. }
        ));
        taken_over(dir.path());
        assert_eq!(
            fs.swap(&p("a.md"), Some(&base), Some(b"mine")),
            Err(FsError::LockLost)
        );
        assert_eq!(
            fs.swap(&p("d.md"), None, Some(b"new")),
            Err(FsError::LockLost)
        );
        assert_eq!(
            fs.swap(&p("a.md"), Some(&base), None),
            Err(FsError::LockLost)
        );
        assert_eq!(fs.write_atomic(&p("a.md"), b"mine"), Err(FsError::LockLost));
        assert_eq!(fs.rename(&p("a.md"), &p("e.md")), Err(FsError::LockLost));
        assert_eq!(fs.remove(&p("b.md")), Err(FsError::LockLost));
        fs.write_atomic(&p("blob"), b"content-addressed")?;
        Ok(())
    })
    .unwrap();
    assert_eq!(fs.read(&p("a.md")).unwrap().unwrap(), b"base");
    assert_eq!(fs.read(&p("b.md")).unwrap().unwrap(), b"other");
    assert_eq!(fs.read(&p("d.md")).unwrap(), None);
    assert_eq!(fs.read(&p("e.md")).unwrap(), None);
    // The holder left the other machine's folder alone.
    assert!(lock_entries(dir.path()).contains(&LOCK_DIR.to_owned()));
    assert_eq!(the_record(dir.path()).to_bytes(), foreign_record());
    // No temporary files left behind by the refused writes.
    let temps: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| crate::vault::is_temp_name(n))
        .collect();
    assert_eq!(temps, Vec::<String>::new());
}

/// A rename back to where this writer found a file (`rename_back`) is not refused when the
/// lock was lost, and still never replaces a file (R-3.3.7).
#[test]
fn r_3_3_7_a_rename_back_goes_through_a_lost_lock_and_never_replaces() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(60_000, 100));
    fs.write_atomic(&p("a.md"), b"a").unwrap();
    fs.write_atomic(&p("b.md"), b"b").unwrap();
    fs.with_lock(&mut || {
        taken_over(dir.path());
        assert_eq!(fs.rename(&p("a.md"), &p("c.md")), Err(FsError::LockLost));
        fs.rename_back(&p("a.md"), &p("c.md"))?;
        assert!(matches!(
            fs.rename_back(&p("c.md"), &p("b.md")),
            Err(FsError::AlreadyExists(_))
        ));
        Ok(())
    })
    .unwrap();
    assert_eq!(fs.read(&p("c.md")).unwrap().unwrap(), b"a");
    assert_eq!(fs.read(&p("b.md")).unwrap().unwrap(), b"b");
    assert_eq!(fs.read(&p("a.md")).unwrap(), None);
}

/// A holder whose beat stopped (its beat thread starved, the process stopped) for half the
/// lease writes nothing: a waiter on another machine may already judge it stale.
#[test]
fn r_3_3_7_a_hold_without_beats_for_half_the_lease_writes_nothing() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    // A beat far longer than the lease: no beat comes during the hold. The lease is long enough
    // that the early write lands within half of it on a loaded machine too (with 200 ms it
    // failed once under a parallel build: the first write took longer than 100 ms).
    let fs = NativeFs::portable(dir.path()).with_seams(across_kernels(2_000, 600_000));
    fs.write_atomic(&p("a.md"), b"base").unwrap();
    fs.with_lock(&mut || {
        assert_eq!(fs.write_atomic(&p("a.md"), b"early"), Ok(()));
        std::thread::sleep(Duration::from_millis(1_200));
        assert_eq!(fs.write_atomic(&p("a.md"), b"late"), Err(FsError::LockLost));
        Ok(())
    })
    .unwrap();
    assert_eq!(fs.read(&p("a.md")).unwrap().unwrap(), b"early");
}

/// Armed by a test: the next checked write finds its lock taken over.
static STEAL: AtomicBool = AtomicBool::new(false);

fn steal_if_armed(root: &Path) {
    if STEAL.swap(false, Ordering::SeqCst) {
        taken_over(root);
    }
}

/// At the vault's level a lost lock is a conflict: a write, a rename and a retried write
/// that run out of attempts report it and write nothing; with attempts left, a retried write
/// takes the lock again (waiting out the other folder's lease) and goes through.
#[test]
fn r_3_3_7_lost_lock_is_a_conflict_and_retried() {
    // R-3.3.7, R-3.3.6
    let dir = tempfile::tempdir().unwrap();
    let mut seams = across_kernels(HOOKED_LEASE_MS, 50);
    seams.before_write = Some(steal_if_armed);
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::portable(dir.path()).with_seams(seams));
    let vault = Vault::init(
        fs,
        VaultConfig::new("Test", "UTC"),
        &Actor::System,
        VaultEnv::system().unwrap(),
    )
    .unwrap();
    let note = p("Note.md");
    let text = |s: &str| NewContent::Text(s.into());
    let out = vault
        .write(&note, None, &text("one\n"), &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    let one = ContentHash::of(b"one\n");

    STEAL.store(true, Ordering::SeqCst);
    let out = vault
        .write(&note, Some(&one), &text("two\n"), &Actor::Cli)
        .unwrap();
    assert!(
        matches!(&out, WriteOutcome::Conflict { current_hash: Some(h), .. } if *h == one),
        "{out:?}"
    );
    STEAL.store(true, Ordering::SeqCst);
    let out = vault
        .rename(&note, &p("Moved.md"), &one, &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Conflict { .. }), "{out:?}");
    STEAL.store(true, Ordering::SeqCst);
    let append =
        |current: Option<&str>| Ok::<_, ()>(Some(format!("{}two\n", current.unwrap_or_default())));
    let err = vault
        .write_with_retry(&note, &Actor::Cli, 0, append)
        .unwrap_err();
    assert!(
        matches!(&err, RetryError::Conflict { attempts: 1, current_hash: Some(h), .. } if *h == one),
        "{err:?}"
    );
    assert_eq!(vault.read(&note).unwrap().unwrap().content, "one\n");
    assert_eq!(vault.read(&p("Moved.md")).unwrap(), None);

    STEAL.store(true, Ordering::SeqCst);
    let out = vault
        .write_with_retry(&note, &Actor::Cli, 3, append)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    assert_eq!(vault.read(&note).unwrap().unwrap().content, "one\ntwo\n");
    // History holds the two writes, chained, and nothing for the refused ones.
    let records = vault.history().records().unwrap();
    let notes: Vec<_> = records.iter().filter(|r| r.path == note).collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(notes[1].before, notes[0].after);
}

/// Armed by [`r_3_3_7_lost_lock_in_a_merge_an_undo_and_a_claim_is_a_conflict`] alone (a
/// static of its own, so tests running at once never take each other's steal).
static STEAL_OTHER: AtomicBool = AtomicBool::new(false);

fn steal_other_if_armed(root: &Path) {
    if STEAL_OTHER.swap(false, Ordering::SeqCst) {
        taken_over(root);
    }
}

/// The lease of the tests whose lock is taken over by a hook, not by time: long enough that a
/// heartbeat held up by a loaded machine (more than half a lease without a beat counts as lost,
/// `Shared::check`) never loses it on its own, short enough that a retry waits out the other
/// folder's lease quickly. 150 ms once failed a retried folder rename under load (2026-12-04).
const HOOKED_LEASE_MS: u64 = 1_000;

/// A test vault on real folders whose kernel lock does not reach other writers, with `hook`
/// run before every checked write.
fn vault_with_hook(dir: &Path, hook: fn(&Path)) -> Vault {
    let mut seams = across_kernels(HOOKED_LEASE_MS, 50);
    seams.before_write = Some(hook);
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::portable(dir).with_seams(seams));
    Vault::init(
        fs,
        VaultConfig::new("Test", "UTC"),
        &Actor::System,
        VaultEnv::system().unwrap(),
    )
    .unwrap()
}

/// R-3.3.7 for the other writes that take the lock (vault-core-vault-history#4): a sync
/// merge and an undo whose lock was lost are a conflict (the undo's "moved on") and write
/// nothing; a claim with attempts left takes the lock again and decides again on the current
/// text.
#[test]
fn r_3_3_7_lost_lock_in_a_merge_an_undo_and_a_claim_is_a_conflict() {
    // R-3.3.7, R-3.3.11, R-3.3.79
    let dir = tempfile::tempdir().unwrap();
    let vault = vault_with_hook(dir.path(), steal_other_if_armed);
    let note = p("Note.md");
    let text = |s: &str| NewContent::Text(s.into());
    let WriteOutcome::Written(first) = vault
        .write(&note, None, &text("- [ ] Q @id(t-aaa1)\n"), &Actor::Cli)
        .unwrap()
    else {
        panic!("not written");
    };
    let one = ContentHash::of(b"- [ ] Q @id(t-aaa1)\n");

    STEAL_OTHER.store(true, Ordering::SeqCst);
    let out = vault
        .write_merge(
            &note,
            Some(&one),
            "merged\n",
            &Actor::Cli,
            &crate::history::MergeNote::default(),
            &[],
        )
        .unwrap();
    assert!(
        matches!(&out, WriteOutcome::Conflict { current_hash: Some(h), .. } if *h == one),
        "{out:?}"
    );
    STEAL_OTHER.store(true, Ordering::SeqCst);
    let out = vault.undo(&first.id, &Actor::Cli).unwrap();
    assert!(
        matches!(&out, crate::vault::UndoOutcome::MovedOn { current_hash: Some(h), .. } if *h == one),
        "{out:?}"
    );
    assert_eq!(
        vault.read(&note).unwrap().unwrap().content,
        "- [ ] Q @id(t-aaa1)\n"
    );

    STEAL_OTHER.store(true, Ordering::SeqCst);
    let decided = std::sync::atomic::AtomicUsize::new(0);
    let claim = crate::history::ClaimNote {
        task: crate::ids::TaskId::parse("t-aaa1").unwrap(),
        action: crate::history::ClaimAction::Claim,
        by: Some("agent:claude".into()),
        instance: None,
        assigned: true,
    };
    let out = vault
        .write_claim(&note, &Actor::Cli, 3, |current: &str| {
            decided.fetch_add(1, Ordering::SeqCst);
            Ok::<_, ()>(Some((
                current.replace(" @id", " @assign(agent:claude) @id"),
                claim.clone(),
            )))
        })
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    assert_eq!(decided.load(Ordering::SeqCst), 2);
    assert_eq!(
        vault.read(&note).unwrap().unwrap().content,
        "- [ ] Q @assign(agent:claude) @id(t-aaa1)\n"
    );
    // History holds the first write and the claim, nothing for the refused ones.
    let records = vault.history().records().unwrap();
    assert_eq!(records.iter().filter(|r| r.path == note).count(), 2);
}

/// Armed by [`r_3_3_7_lost_lock_between_a_case_renames_steps_puts_the_files_back`] alone: the
/// next checked write once a file of a case rename is under its temporary name finds the lock
/// taken over.
static STEAL_MID_RENAME: AtomicBool = AtomicBool::new(false);

fn steal_mid_rename_if_armed(root: &Path) {
    let moved_out = std::fs::read_dir(root).unwrap().any(|e| {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        crate::vault::is_temp_name(&name) && name.contains("rename-")
    });
    if moved_out && STEAL_MID_RENAME.swap(false, Ordering::SeqCst) {
        taken_over(root);
    }
}

/// Which of `names` are at the vault's top level, as spelled there, and any temporary file.
fn top_level(root: &Path, names: &[&str]) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| names.contains(&n.as_str()) || crate::vault::is_temp_name(n))
        .collect();
    found.sort();
    found
}

/// Regression (vault-core-vault-history#1, R-3.3.7 "nothing is written, and the write is a
/// conflict"): a lock lost after a case-only rename moved its file to the temporary name
/// refused the move back too, so the note stayed under that name until the next open. The
/// move back is never refused: the file is where it was, the rename a conflict, and it goes
/// through when tried again. The same for a folder's case rename.
#[test]
fn r_3_3_7_lost_lock_between_a_case_renames_steps_puts_the_files_back() {
    // R-3.3.7, R-3.10.16
    let dir = tempfile::tempdir().unwrap();
    let vault = vault_with_hook(dir.path(), steal_mid_rename_if_armed);
    let note = p("Note.md");
    vault
        .write(&note, None, &NewContent::Text("one\n".into()), &Actor::Cli)
        .unwrap();
    let one = ContentHash::of(b"one\n");
    STEAL_MID_RENAME.store(true, Ordering::SeqCst);
    let out = vault
        .rename(&note, &p("note.md"), &one, &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Conflict { .. }), "{out:?}");
    assert!(!STEAL_MID_RENAME.load(Ordering::SeqCst), "never stolen");
    assert_eq!(top_level(dir.path(), &["Note.md", "note.md"]), ["Note.md"]);
    assert_eq!(vault.read(&note).unwrap().unwrap().content, "one\n");
    // Tried again, it goes through.
    let out = vault
        .rename(&note, &p("note.md"), &one, &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    assert_eq!(top_level(dir.path(), &["Note.md", "note.md"]), ["note.md"]);

    // A folder: its second file's move out finds the lock lost; the first is moved back.
    for f in ["Work/a.md", "Work/b.md"] {
        vault
            .write(&p(f), None, &NewContent::Text(f.into()), &Actor::Cli)
            .unwrap();
    }
    let moves: Vec<(VaultPath, VaultPath, ContentHash)> = ["a.md", "b.md"]
        .iter()
        .map(|f| {
            let from = p(&format!("Work/{f}"));
            let hash = ContentHash::of(from.as_str().as_bytes());
            (from, p(&format!("work/{f}")), hash)
        })
        .collect();
    STEAL_MID_RENAME.store(true, Ordering::SeqCst);
    let out = vault
        .rename_folder_case_only(&p("Work"), &p("work"), &moves, &Actor::Cli)
        .unwrap();
    assert!(
        matches!(&out, crate::vault::FolderCaseRename::Conflict(f) if *f == p("Work/a.md")),
        "{out:?}"
    );
    assert!(!STEAL_MID_RENAME.load(Ordering::SeqCst), "never stolen");
    assert_eq!(top_level(dir.path(), &["Work", "work"]), ["Work"]);
    for f in ["Work/a.md", "Work/b.md"] {
        assert_eq!(vault.read(&p(f)).unwrap().unwrap().content, f);
    }
    let out = vault
        .rename_folder_case_only(&p("Work"), &p("work"), &moves, &Actor::Cli)
        .unwrap();
    assert!(
        matches!(out, crate::vault::FolderCaseRename::Renamed(_)),
        "{out:?}"
    );
    assert_eq!(top_level(dir.path(), &["Work", "work"]), ["work"]);
}

/// Armed by [`r_3_3_7_a_writer_that_lost_its_lock_leaves_another_writers_rename_alone`]
/// alone: the next checked write finds the lock taken over.
static STEAL_BEFORE_PUT_BACK: AtomicBool = AtomicBool::new(false);

fn steal_before_put_back_if_armed(root: &Path) {
    if STEAL_BEFORE_PUT_BACK.swap(false, Ordering::SeqCst) {
        taken_over(root);
    }
}

/// Regression (delta1#1, R-3.3.7 "a writer that lost its lock writes nothing"): a writer
/// whose lock was taken over, finding the record of a case-only rename the new holder has in
/// flight, put that holder's file back from its temporary name, unchecked. The put-back of a
/// recorded rename is refused for the lost lock: the other writer's file and record stay where
/// they are, and this writer's rename is a conflict.
#[test]
fn r_3_3_7_a_writer_that_lost_its_lock_leaves_another_writers_rename_alone() {
    // R-3.3.7, R-3.3.5
    let dir = tempfile::tempdir().unwrap();
    let vault = vault_with_hook(dir.path(), steal_before_put_back_if_armed);
    for f in ["Note.md", "Other.md"] {
        vault
            .write(
                &p(f),
                None,
                &NewContent::Text(format!("{f}\n")),
                &Actor::Cli,
            )
            .unwrap();
    }
    // The new holder's case-only rename of Note.md, between its two steps.
    let temp = format!("{}rename-Note.md", crate::vault::TEMP_MARKER);
    std::fs::rename(dir.path().join("Note.md"), dir.path().join(&temp)).unwrap();
    let record = dir.path().join(crate::vault::CASE_RENAME_RECORD);
    let entries = format!(r#"[{{"from":"Note.md","temp":"{temp}"}}]"#);
    std::fs::write(&record, &entries).unwrap();

    STEAL_BEFORE_PUT_BACK.store(true, Ordering::SeqCst);
    let other = ContentHash::of(b"Other.md\n");
    let out = vault
        .rename(&p("Other.md"), &p("other.md"), &other, &Actor::Cli)
        .unwrap();
    assert!(matches!(out, WriteOutcome::Conflict { .. }), "{out:?}");
    assert!(
        !STEAL_BEFORE_PUT_BACK.load(Ordering::SeqCst),
        "never stolen"
    );
    assert_eq!(
        top_level(dir.path(), &["Note.md", "Other.md", "other.md"]),
        [temp.clone(), "Other.md".to_owned()]
    );
    assert_eq!(std::fs::read_to_string(&record).unwrap(), entries);
}

/// A hold longer than the lease keeps its lock: the beat thread renews it, so a waiter on
/// another machine waits it out instead of breaking it, and the holder's write goes through.
#[test]
fn r_3_3_7_beats_keep_a_long_hold() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    // Margins a loaded machine keeps: the beat thread may be starved for up to half the lease
    // (500 ms) before the lock is lost (with 300 ms and 40 ms beats, 150 ms of starvation under a
    // parallel build lost it once).
    let seams = across_kernels(1_000, 100);
    let holder = NativeFs::portable(dir.path()).with_seams(seams);
    let mut waiter_seams = seams;
    waiter_seams.lease.liveness = false; // judged as from another kernel: by the lease alone
    let waiter = NativeFs::portable(dir.path()).with_seams(waiter_seams);
    holder.write_atomic(&p("a.md"), b"base").unwrap();
    let base = ContentHash::of(b"base");
    let released = std::sync::Mutex::new(None::<Instant>);
    let entered = std::sync::Mutex::new(None::<Instant>);
    let holding = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            holder
                .with_lock(&mut || {
                    holding.wait();
                    std::thread::sleep(Duration::from_millis(4_000)); // four leases
                    let record = the_record(holder.root());
                    assert!(record.beat >= 10, "{record:?}");
                    let out = holder.swap(&p("a.md"), Some(&base), Some(b"long"))?;
                    assert!(matches!(out, SwapOutcome::Swapped { .. }), "{out:?}");
                    *released.lock().unwrap() = Some(Instant::now());
                    Ok(())
                })
                .unwrap();
        });
        scope.spawn(|| {
            holding.wait();
            waiter
                .with_lock(&mut || {
                    *entered.lock().unwrap() = Some(Instant::now());
                    Ok(())
                })
                .unwrap();
        });
    });
    let (released, entered) = (
        released.lock().unwrap().unwrap(),
        entered.lock().unwrap().unwrap(),
    );
    assert!(
        entered >= released,
        "the waiter got in while the holder held the lock"
    );
    assert_eq!(holder.read(&p("a.md")).unwrap().unwrap(), b"long");
    assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
}

/// The lock folder cannot be made (a file in its place): the lock fails as a storage error
/// naming it, and nothing runs.
#[test]
fn r_3_3_7_lock_folder_errors_are_reported() {
    // R-3.3.7, R-3.3.1
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(local(dir.path())).unwrap();
    std::fs::write(local(dir.path()).join(LOCK_DIR), b"not a folder").unwrap();
    let fs = NativeFs::new(dir.path());
    let mut ran = false;
    let err = fs
        .with_lock(&mut || {
            ran = true;
            Ok(())
        })
        .unwrap_err();
    assert!(
        matches!(&err, FsError::Io { op: "lock", path, .. } if path == LOCK_DIR),
        "{err:?}"
    );
    assert!(!ran);
}

/// Releasing removes the folder, and the lock taken again by the same and by another vault
/// value of the folder works; a write outside any lock is never checked.
#[test]
fn r_3_3_7_release_leaves_nothing_and_writes_outside_the_lock_are_free() {
    // R-3.3.7
    let dir = tempfile::tempdir().unwrap();
    let fs = NativeFs::new(dir.path());
    for _ in 0..3 {
        fs.with_lock(&mut || fs.write_atomic(&p("a.md"), b"x"))
            .unwrap();
        assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
    }
    // A folder taken over by someone else does not stop writes made outside the lock.
    leave_stale_folder(dir.path(), &foreign_record());
    fs.write_atomic(&p("a.md"), b"y").unwrap();
    // An error inside the lock is returned, and the folder released.
    std::fs::remove_dir_all(local(dir.path()).join(LOCK_DIR)).unwrap();
    let err = fs
        .with_lock(&mut || Err(FsError::NotFound(p("x.md"))))
        .unwrap_err();
    assert_eq!(err, FsError::NotFound(p("x.md")));
    assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
}

// ---- another device (R-3.3.115) --------------------------------------------------------------

const HERE: &str = "0123456789abcdef0123456789abcdef";
const THERE: &str = "fedcba9876543210fedcba9876543210";

fn record_of(device: Option<&str>, kernel: Option<&str>) -> OwnerRecord {
    OwnerRecord {
        token: "elsewhere".into(),
        pid: 1,
        kernel: kernel.map(str::to_owned),
        pidns: None,
        start: None,
        device: device.map(str::to_owned),
        beat: 7,
    }
}

fn writer(root: &Path, device: Option<&str>, lease_ms: u64) -> NativeFs {
    let mut seams = across_kernels(lease_ms, 50);
    seams.lease.liveness = false; // only the device may decide at once
    let device = device.map(|d| crate::vault::DeviceId::parse(d).unwrap());
    NativeFs::portable(root)
        .with_seams(seams)
        .with_device(device.as_ref())
}

#[test]
fn r_3_3_115_only_a_record_of_another_device_and_kernel_is_from_elsewhere() {
    let me = Identity {
        pid: 5,
        kernel: Some("k-here".into()),
        pidns: None,
        start: None,
    };
    let judge = |device: Option<&str>, kernel: Option<&str>, mine: Option<&str>| {
        from_another_device(&record_of(device, kernel), &me, mine)
    };
    assert!(judge(Some(THERE), Some("k-there"), Some(HERE)));
    assert!(judge(Some(THERE), None, Some(HERE)));
    // The same device on another kernel: an agent in this computer's VM.
    assert!(!judge(Some(HERE), Some("k-there"), Some(HERE)));
    // Another device's id on this very kernel (another user account here): the lease decides.
    assert!(!judge(Some(THERE), Some("k-here"), Some(HERE)));
    // A record without a device, or a waiter without one, judges nothing.
    assert!(!judge(None, Some("k-there"), Some(HERE)));
    assert!(!judge(Some(THERE), Some("k-there"), None));
    // In a look, only those entries are picked; a live holder's record stays.
    let look = Look {
        entries: vec![
            (
                record_name("a"),
                Some(record_of(Some(THERE), Some("k-there")).to_bytes()),
            ),
            (
                record_name("b"),
                Some(record_of(Some(HERE), Some("k-here")).to_bytes()),
            ),
            (record_name("c"), None),
        ],
    };
    let picked = look.of_other_devices(&me, Some(HERE)).unwrap();
    assert_eq!(picked.entries.len(), 1);
    assert_eq!(picked.entries[0].0, record_name("a"));
    assert!(look.of_other_devices(&me, None).is_none());
}

#[test]
fn r_3_3_115_without_kernel_ids_another_device_is_not_judged_from_elsewhere() {
    // macOS and Windows name no kernel: another user account on this computer writes a record
    // without one, which a waiter without one cannot tell from its own kernel's, so the lease
    // decides (R-3.3.115: a record of its own kernel is never judged so).
    let me = Identity {
        pid: 5,
        kernel: None,
        pidns: None,
        start: None,
    };
    assert!(!from_another_device(
        &record_of(Some(THERE), None),
        &me,
        Some(HERE)
    ));
    // A record naming a kernel came from a platform that names one: another computer.
    assert!(from_another_device(
        &record_of(Some(THERE), Some("k-there")),
        &me,
        Some(HERE)
    ));
}

#[test]
fn r_3_3_115_a_lock_folder_from_another_device_is_broken_at_once() {
    // A sync tool carried another computer's lock folder in: no waiting for the lease.
    let dir = tempfile::tempdir().unwrap();
    leave_stale_folder(
        dir.path(),
        &record_of(Some(THERE), Some("another-kernel")).to_bytes(),
    );
    let fs = writer(dir.path(), Some(HERE), 60_000);
    let start = Instant::now();
    fs.with_lock(&mut || fs.write_atomic(&p("a.md"), b"x"))
        .unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(lock_entries(dir.path()), Vec::<String>::new());
    // This writer's own record carries its device, so other computers can tell it apart.
    let held = std::sync::Mutex::new(None);
    fs.with_lock(&mut || {
        *held.lock().unwrap() = Some(the_record(dir.path()));
        Ok(())
    })
    .unwrap();
    assert_eq!(
        held.into_inner().unwrap().unwrap().device.as_deref(),
        Some(HERE)
    );
}

#[test]
fn r_3_3_115_the_same_device_or_no_device_keeps_the_lease() {
    // The cross-kernel lock of R-3.3.7 is unchanged for writers of one computer (an app on
    // the host, an agent in its VM) and for a writer that knows no device (a sandbox).
    let cases = [
        (Some(HERE), Some(HERE)), // this computer's VM
        (Some(THERE), None),      // a sandbox, which can't judge
        (None, Some(HERE)),       // an older Allmend's record, without a device
    ];
    for (theirs, mine) in cases {
        let dir = tempfile::tempdir().unwrap();
        leave_stale_folder(
            dir.path(),
            &record_of(theirs, Some("another-kernel")).to_bytes(),
        );
        let fs = writer(dir.path(), mine, 400);
        let start = Instant::now();
        fs.with_lock(&mut || Ok(())).unwrap();
        let waited = start.elapsed();
        assert!(
            waited >= Duration::from_millis(400),
            "{theirs:?} judged by {mine:?} broken before the lease: {waited:?}"
        );
    }
}

#[test]
fn r_3_3_115_a_live_holder_of_this_device_is_never_broken_by_the_device_rule() {
    // Two writers of one device on "two kernels" (no kernel lock between them): the second
    // waits for the first however long it holds, as R-3.3.7 says.
    let dir = tempfile::tempdir().unwrap();
    let first = writer(dir.path(), Some(HERE), 400);
    let second = writer(dir.path(), Some(HERE), 400);
    let inside = Arc::new(AtomicBool::new(false));
    let overlapped = Arc::new(AtomicBool::new(false));
    std::thread::scope(|s| {
        s.spawn(|| {
            first
                .with_lock(&mut || {
                    inside.store(true, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(1200));
                    inside.store(false, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap();
        });
        while !inside.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        second
            .with_lock(&mut || {
                if inside.load(Ordering::SeqCst) {
                    overlapped.store(true, Ordering::SeqCst);
                }
                Ok(())
            })
            .unwrap();
    });
    assert!(!overlapped.load(Ordering::SeqCst));
}
