// SPDX-License-Identifier: AGPL-3.0-or-later
//! One client syncs a vault folder at a time, across processes (R-3.4.21), and what the runner
//! does around it: a round that finds the folder's sync lock taken is skipped and tried again,
//! with the status as it was; rounds at least every interval; nothing on the interval after a
//! failure a retry cannot mend (R-3.4.26).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::*;
use crate::vault::NativeFs;

/// The folder the child process locks; set only for the child.
const CHILD_DIR: &str = "ALLMEND_SYNC_LOCK_CHILD_DIR";

/// The file the child writes once it holds the lock, and the one it waits for to let go.
const HELD: &str = "held";
const RELEASE: &str = "release";

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A device on a native folder: a fresh vault with its own [`NativeFs`], so two of them on one
/// folder open the lock file each for itself, as two processes do.
fn native_device(server: &MemoryServer, root: &Path, name: &str, init: bool) -> Arc<SyncClient> {
    let fs: Arc<dyn Fs> = Arc::new(NativeFs::new(root));
    let vault = if init {
        Vault::init(
            fs,
            VaultConfig::new("Shared", "UTC"),
            &Actor::System,
            env(7),
        )
        .unwrap()
    } else {
        Vault::open(fs, env(8)).unwrap()
    };
    let transport = server.connect(
        format!("user:{name}").parse().unwrap(),
        Some(name.parse().unwrap()),
    );
    Arc::new(SyncClient::new(
        vault,
        Arc::new(transport),
        SyncOptions::new(name.parse().unwrap(), format!("{name}'s device")),
    ))
}

/// The second process of [`r_3_4_21_a_client_in_another_process_holds_the_folder_s_sync_lock`]:
/// takes the folder's sync lock as a round does, says so, and holds it until told to let go.
/// Does nothing when run as a test of its own.
#[test]
fn child_holds_the_sync_lock() {
    let Some(root) = std::env::var_os(CHILD_DIR) else {
        return;
    };
    let root = Path::new(&root);
    let fs = NativeFs::new(root);
    let held = fs.sync_lock(true).unwrap().expect("waited for the lock");
    std::fs::write(root.join(HELD), b"").unwrap();
    wait_for("the release", || root.join(RELEASE).exists());
    drop(held);
}

#[test]
fn r_3_4_21_a_client_in_another_process_holds_the_folder_s_sync_lock() {
    // R-3.4.21: one client syncs a vault at a time, across processes. Regression: the lock was
    // per client, so `allmend sync` and the app's runner in one folder ran rounds at once.
    let server = MemoryServer::new();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let a = native_device(&server, &root, "laptop", true);
    let before = a.status();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sync::tests::lock::child_holds_the_sync_lock",
            "--test-threads=1",
            "--quiet",
        ])
        .env(CHILD_DIR, &root)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the child to hold the lock", || root.join(HELD).exists());
    // The runner's kind of round skips, and leaves the status as it was.
    assert_eq!(a.try_sync(), Ok(None));
    assert_eq!(a.status(), before);
    // An explicit round waits for the other process.
    let waiting = {
        let a = Arc::clone(&a);
        std::thread::spawn(move || a.sync())
    };
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !waiting.is_finished(),
        "the round ran while the lock was held"
    );
    std::fs::write(root.join(RELEASE), b"").unwrap();
    let report = waiting.join().unwrap().unwrap();
    assert!(child.wait().unwrap().success(), "the child process failed");
    assert!(
        !report.pushed.is_empty(),
        "the waiting round pushed nothing"
    );
    assert_eq!(a.try_sync().unwrap().unwrap().pushed, Vec::new());
}

/// What the second client saw inside the first's round: its skipped round, and whether its
/// waiting round had finished.
type Seen = Option<(Result<Option<SyncReport>, SyncError>, bool)>;

#[test]
fn r_3_4_21_two_clients_on_one_native_folder_never_sync_at_once() {
    // R-3.4.21: two clients on one folder, each with its own storage (as the app's and the
    // CLI's): while one is inside a round, the other's skips or waits.
    let server = MemoryServer::new();
    let dir = tempfile::tempdir().unwrap();
    let one = native_device(&server, dir.path(), "laptop", true);
    let two = native_device(&server, dir.path(), "laptop", false);
    let hooked = Hooked::new(server.connect(
        "user:laptop".parse().unwrap(),
        Some("laptop".parse().unwrap()),
    ));
    let first = SyncClient::new(
        one.vault().clone(),
        hooked.clone(),
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    );
    let seen: Arc<std::sync::Mutex<Seen>> = Arc::default();
    {
        let (two, seen) = (Arc::clone(&two), Arc::clone(&seen));
        *hooked.before_push.lock().unwrap() = Some(Box::new(move || {
            // Inside the first client's round: the second skips, and its explicit round waits.
            let skipped = two.try_sync();
            let waiting = {
                let two = Arc::clone(&two);
                std::thread::spawn(move || two.sync())
            };
            std::thread::sleep(Duration::from_millis(200));
            *seen.lock().unwrap() = Some((skipped, waiting.is_finished()));
            drop(waiting); // detached: its round shows in the status below
        }));
    }
    let report = first.sync().unwrap();
    assert_ne!(report.pushed, Vec::new());
    let (skipped, finished) = seen.lock().unwrap().take().expect("the hook ran");
    assert_eq!(skipped, Ok(None));
    assert!(
        !finished,
        "the second client's round ran inside the first's"
    );
    // Once the first round let go, the second client's round ran: it is at the server's head.
    wait_for(
        "the second client's round",
        || matches!(two.status(), SyncStatus::Synced { rev } if rev == server.snapshot().0),
    );
}

#[test]
fn r_3_4_21_a_confirmed_write_waits_for_the_folder_s_sync_lock() {
    // R-3.4.21, R-3.4.30: a confirmed write takes the folder's sync lock as a round does.
    let (_server, a, _b) = pair();
    let held = a.fs.sync_lock(true).unwrap().unwrap();
    let wrote = Arc::new(AtomicUsize::new(0));
    let confirming = {
        let (client, wrote) = (Arc::clone(&a.client), Arc::clone(&wrote));
        std::thread::spawn(move || {
            client.confirmed(&mut || {
                wrote.fetch_add(1, Ordering::SeqCst);
                Ok::<_, ()>(((), None))
            })
        })
    };
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        wrote.load(Ordering::SeqCst),
        0,
        "wrote while the lock was held"
    );
    drop(held);
    assert_eq!(confirming.join().unwrap(), Ok(()));
    assert_eq!(wrote.load(Ordering::SeqCst), 1);
}

#[test]
fn r_3_4_21_the_memory_storage_s_sync_lock_is_one_holder_at_a_time() {
    let fs = Arc::new(MemoryFs::new());
    let held = fs.sync_lock(false).unwrap().expect("free at first");
    assert!(fs.sync_lock(false).unwrap().is_none());
    drop(held);
    // A waiter gets it once the holder lets go.
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let holder = {
        let fs = Arc::clone(&fs);
        std::thread::spawn(move || {
            let again = fs.sync_lock(false).unwrap();
            assert!(again.is_some());
            let _ = rx.recv();
        })
    };
    wait_for("the holder", || fs.sync_lock(false).unwrap().is_none());
    let waiter = {
        let fs = Arc::clone(&fs);
        std::thread::spawn(move || fs.sync_lock(true).unwrap().is_some())
    };
    std::thread::sleep(Duration::from_millis(100));
    assert!(!waiter.is_finished());
    drop(tx);
    holder.join().unwrap();
    assert!(waiter.join().unwrap());
}

#[test]
fn r_3_4_26_a_runner_round_that_finds_the_lock_taken_skips_and_tries_again() {
    // R-3.4.21, R-3.4.26: no round result and no error status while another client of the
    // folder syncs; the round runs once it let go.
    let (_server, a, _b) = pair();
    let before = a.client.status();
    assert!(matches!(before, SyncStatus::Synced { .. }), "{before:?}");
    a.put("waits.md", "pushed after the other client\n");
    let held = a.fs.sync_lock(true).unwrap().unwrap();
    let options = RunnerOptions {
        debounce: Duration::from_millis(5),
        min_backoff: Duration::from_millis(10),
        max_backoff: Duration::from_millis(40),
        ..RunnerOptions::default()
    };
    let runner = SyncRunner::start(Arc::clone(&a.client), options);
    assert!(
        runner
            .rounds()
            .recv_timeout(Duration::from_millis(400))
            .is_err(),
        "a round ran while the lock was held"
    );
    assert_eq!(a.client.status(), before);
    drop(held);
    let report = runner
        .rounds()
        .recv_timeout(Duration::from_secs(10))
        .expect("the skipped round was never tried again")
        .unwrap();
    assert_ne!(report.pushed, Vec::new());
}

#[test]
fn r_3_4_26_the_runner_syncs_at_least_every_interval() {
    // R-3.4.26: with no event, no edit and no `sync_now`, a round still runs every interval
    // (the memory server's stream stays silent while nothing changes).
    let (_server, a, _b) = pair();
    let options = RunnerOptions {
        interval: Duration::from_millis(100),
        ..RunnerOptions::default()
    };
    let runner = SyncRunner::start(Arc::clone(&a.client), options);
    let started = Instant::now();
    for _ in 0..4 {
        runner
            .rounds()
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
    }
    // The opening round and the stream's opening `head`, then the interval's rounds.
    assert!(started.elapsed() >= Duration::from_millis(150));
    // The default is 5 minutes.
    assert_eq!(RunnerOptions::default().interval, Duration::from_mins(5));
}

/// A server that refuses every request with `error`, counting the rounds (each asks the role
/// first).
struct Refusing {
    error: TransportError,
    rounds: AtomicUsize,
}

impl SyncTransport for Refusing {
    fn head(&self) -> Result<wire::Rev, TransportError> {
        Err(self.error.clone())
    }
    fn changes(&self, _: wire::Rev, _: usize) -> Result<ChangesPage, TransportError> {
        Err(self.error.clone())
    }
    fn manifest(
        &self,
        _: Option<wire::Rev>,
    ) -> Result<(wire::Rev, wire::Manifest), TransportError> {
        Err(self.error.clone())
    }
    fn get_blob(&self, _: &wire::BlobHash) -> Result<Vec<u8>, TransportError> {
        Err(self.error.clone())
    }
    fn missing_blobs(&self, _: &[wire::BlobHash]) -> Result<Vec<wire::BlobHash>, TransportError> {
        Err(self.error.clone())
    }
    fn put_blob(&self, _: &wire::BlobHash, _: &[u8]) -> Result<(), TransportError> {
        Err(self.error.clone())
    }
    fn push_as(
        &self,
        _: &[wire::Op],
        _: &str,
        _: Option<&wire::Actor>,
    ) -> Result<PushOutcome, TransportError> {
        Err(self.error.clone())
    }
    fn events(&self) -> Result<EventStream, TransportError> {
        Err(self.error.clone())
    }
    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        self.rounds.fetch_add(1, Ordering::SeqCst);
        Err(self.error.clone())
    }
}

/// A client on `d`'s vault whose server refuses everything with `error`.
fn refused(d: &Device, error: TransportError) -> (Arc<Refusing>, SyncClient) {
    let t = Arc::new(Refusing {
        error,
        rounds: AtomicUsize::new(0),
    });
    let client = SyncClient::new(
        d.vault.clone(),
        t.clone(),
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    );
    (t, client)
}

#[test]
fn r_3_4_26_signed_out_and_access_lost_are_states_of_their_own() {
    // R-3.4.26, docs/proposals/app-sync.md §3.4: 401 is signed out, 403 and 404 access lost,
    // so the shells can offer sign-in or Disconnect; neither is an error status. The files and
    // their edits are kept.
    let (_server, a, _b) = pair();
    a.put("kept.md", "an edit made before the refusal\n");
    for (error, status) in [
        (TransportError::Unauthorized, SyncStatus::SignedOut),
        (TransportError::Forbidden, SyncStatus::AccessLost),
    ] {
        let (_t, client) = refused(&a, error.clone());
        assert_eq!(client.sync(), Err(SyncError::Transport(error)));
        assert_eq!(client.status(), status);
        assert_eq!(
            a.text("kept.md").as_deref(),
            Some("an edit made before the refusal\n")
        );
    }
    // Offline keeps its pending count.
    let (_t, client) = refused(&a, TransportError::Offline("no network".into()));
    assert!(client.sync().is_err());
    assert_eq!(client.status(), SyncStatus::Offline { pending: 1 });
}

#[test]
fn r_3_4_26_no_interval_round_after_a_failure_a_retry_cannot_mend() {
    // R-3.4.26: signed out or access lost waits for the next edit, event or `sync_now`, also
    // on the interval; a retry would only repeat the refusal.
    let (_server, a, _b) = pair();
    let (t, client) = refused(&a, TransportError::Unauthorized);
    let options = RunnerOptions {
        min_backoff: Duration::from_millis(10),
        max_backoff: Duration::from_millis(20),
        interval: Duration::from_millis(30),
        ..RunnerOptions::default()
    };
    let runner = SyncRunner::start(Arc::new(client), options);
    let first = runner
        .rounds()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    assert_eq!(
        first.map_err(|failed| failed.error),
        Err(SyncError::Transport(TransportError::Unauthorized))
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        t.rounds.load(Ordering::SeqCst),
        1,
        "the refusal was retried"
    );
    // `sync_now` (the window's focus, a wake) still runs a round.
    runner.sync_now();
    assert!(
        runner
            .rounds()
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .is_err()
    );
    assert_eq!(t.rounds.load(Ordering::SeqCst), 2);
}

#[test]
fn r_3_4_21_where_the_lock_cannot_be_waited_for_a_taken_lock_is_locked_and_retried() {
    // R-3.4.21: in the browser a round cannot wait for the folder's sync lock (its one thread
    // runs the holder); found taken, the round fails as `Locked`, which is retried, with the
    // status as it was, and a confirmed write fails the same way before it writes anything.
    let (_server, a, _b) = pair();
    let (fs, _vault, client) = on_stamped_storage(&a, Arc::new(a.transport.clone()));
    let synced = client.sync().unwrap();
    let before = client.status();
    assert_eq!(before, SyncStatus::Synced { rev: synced.rev });
    fs.no_wait_sync_lock.store(true, Ordering::SeqCst);
    let held = a.fs.sync_lock(false).unwrap().expect("the lock was free");
    assert_eq!(client.sync(), Err(SyncError::Locked));
    assert_eq!(client.status(), before, "the status stays as it was");
    assert!(SyncError::Locked.is_retried());
    let mut wrote = false;
    let err = client
        .confirmed(&mut || {
            wrote = true;
            Ok::<_, crate::vault::VaultError>(((), None))
        })
        .unwrap_err();
    assert!(
        matches!(err, ConfirmError::Sync(SyncError::Locked)),
        "{err:?}"
    );
    assert!(!wrote, "the write ran without the lock");
    drop(held);
    assert!(client.sync().is_ok());
}
