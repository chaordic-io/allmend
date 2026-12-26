#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;

use super::*;
use crate::history::{Actor, ChangeFilter};
use crate::ids::SeededIdGen;
use crate::paths::VaultPath;
use crate::vault::{
    ContentHash, Fs, ManualClock, MemoryFs, NewContent, Vault, VaultConfig, VaultEnv, WriteOutcome,
};

#[cfg(not(target_arch = "wasm32"))]
mod agent_refused;
mod attribution;
mod coauthors;
mod confirm;
mod link;
mod lock;
mod members;
#[cfg(not(target_arch = "wasm32"))]
mod quota;

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

struct Device {
    fs: Arc<MemoryFs>,
    vault: Vault,
    transport: MemoryTransport,
    client: Arc<SyncClient>,
}

fn env(seed: u64) -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(
            "2026-11-25T10:00:00Z".parse::<Timestamp>().unwrap(),
        )),
        id_gen: Box::new(SeededIdGen::new(seed)),
    }
}

/// A device: `init` makes a fresh vault (the first device), otherwise an empty folder that
/// clones from the server.
fn device(server: &MemoryServer, name: &str, init: bool) -> Device {
    device_with(server, name, init, crate::vault::default_statuses())
}

/// [`device`] for a vault whose `statuses` are `statuses`.
fn device_with(server: &MemoryServer, name: &str, init: bool, statuses: Vec<String>) -> Device {
    device_as(server, name, init, statuses, &format!("user:{name}"))
}

/// [`device_with`] whose connection pushes as `actor` (`user:…` or `agent:…`).
fn device_as(
    server: &MemoryServer,
    name: &str,
    init: bool,
    statuses: Vec<String>,
    actor: &str,
) -> Device {
    let fs = Arc::new(MemoryFs::new());
    let seed = name.bytes().map(u64::from).sum();
    let mut config = VaultConfig::new("Shared", "UTC");
    config.statuses = Some(statuses);
    let vault = if init {
        Vault::init(fs.clone(), config, &Actor::System, env(seed)).unwrap()
    } else {
        // A clone starts with only the config, which then also arrives from the server: the
        // same text `init` wrote, `statuses` included (R-3.1.65, decision
        // 2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr).
        let config = config.to_toml();
        fs.write_atomic(&p(crate::vault::CONFIG_PATH), config.as_bytes())
            .unwrap();
        Vault::open(fs.clone(), env(seed)).unwrap()
    };
    let transport = server.connect(actor.parse().unwrap(), Some(name.parse().unwrap()));
    let client = Arc::new(SyncClient::new(
        vault.clone(),
        Arc::new(transport.clone()),
        SyncOptions::new(name.parse().unwrap(), format!("{name}'s device")),
    ));
    Device {
        fs,
        vault,
        transport,
        client,
    }
}

impl Device {
    fn text(&self, path: &str) -> Option<String> {
        self.vault.read(&p(path)).unwrap().map(|v| v.content)
    }

    fn put(&self, path: &str, text: &str) {
        let current = self.vault.read(&p(path)).unwrap().map(|v| v.hash);
        let out = self
            .vault
            .write(
                &p(path),
                current.as_ref(),
                &NewContent::Text(text.into()),
                &Actor::Cli,
            )
            .unwrap();
        assert!(matches!(out, WriteOutcome::Written(_)), "{out:?}");
    }

    fn remove(&self, path: &str) {
        let current = self.vault.read_bytes(&p(path)).unwrap().unwrap();
        self.vault
            .write(
                &p(path),
                Some(&ContentHash::of(&current)),
                &NewContent::Delete,
                &Actor::Cli,
            )
            .unwrap();
    }

    fn sync(&self) -> SyncReport {
        self.client.sync().unwrap()
    }

    fn synced_files(&self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for path in self.fs.list().unwrap().files {
            if is_synced(path.as_str()) {
                out.push((path.to_string(), self.fs.read(&path).unwrap().unwrap()));
            }
        }
        out
    }
}

fn pair() -> (MemoryServer, Device, Device) {
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.sync();
    let b = device(&server, "phone", false);
    b.sync();
    (server, a, b)
}

#[test]
fn r_3_4_22_first_push_and_clone() {
    // R-3.4.21, R-3.4.22, R-3.4.25
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    assert_eq!(a.client.status(), SyncStatus::Idle);
    // The six files `init` writes (R-3.3.3; views/By project.md since decision
    // 2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view).
    let pending = a.client.local_changes(&wire::Manifest::new()).unwrap();
    assert_eq!(pending.ops.len(), 6);
    assert_eq!(pending.contents.len(), 6);
    let report = a.sync();
    assert_eq!(report.pushed.len(), 1);
    assert_eq!(a.client.status(), SyncStatus::Synced { rev: report.rev });
    assert_eq!(server.snapshot().1.len(), 6);
    // The state holds the bases and their contents.
    let state = a.client.state().unwrap();
    assert_eq!(state.rev, report.rev);
    assert_eq!(state.bases, server.snapshot().1);
    for (_, hash) in state.bases.iter() {
        assert!(a.fs.read(&base_blob_path(hash)).unwrap().is_some());
    }
    // A second device clones everything.
    let b = device(&server, "phone", false);
    let report = b.sync();
    assert_eq!(report.pushed, Vec::new());
    assert_eq!(b.synced_files(), a.synced_files());
    // The pulled files are attributed to the remote actor.
    let records = b
        .vault
        .history()
        .list(&ChangeFilter {
            path: Some(p("AGENTS.md")),
            ..ChangeFilter::default()
        })
        .unwrap();
    assert_eq!(records.last().unwrap().actor, Actor::User("laptop".into()));
    // Nothing more to do.
    let again = b.sync();
    assert!(again.updated.is_empty() && again.pushed.is_empty());
}

#[test]
fn r_3_4_23_edits_on_different_files_converge() {
    // R-3.4.23
    let (_server, a, b) = pair();
    a.put("a.md", "from a\n");
    b.put("b.md", "from b\n");
    b.put("Inbox.md", "# Inbox\n- [ ] phone task\n");
    a.sync();
    b.sync();
    a.sync();
    assert_eq!(a.synced_files(), b.synced_files());
    assert_eq!(a.text("b.md").unwrap(), "from b\n");
    assert_eq!(b.text("a.md").unwrap(), "from a\n");
}

#[test]
fn r_3_4_24_both_edit_one_note_and_merge() {
    // R-3.4.24, R-3.4.25: the second push conflicts, pulls, merges and pushes again.
    let (server, a, b) = pair();
    a.put("Inbox.md", "# Inbox\n- [ ] laptop task\n");
    b.put("Inbox.md", "# Inbox\n\n- [ ] phone task\n");
    a.sync();
    let report = b.sync();
    assert_eq!(report.merged.len(), 1);
    assert_eq!(report.pushed.len(), 1);
    a.sync();
    let merged = a.text("Inbox.md").unwrap();
    assert!(
        merged.contains("laptop task") && merged.contains("phone task"),
        "{merged}"
    );
    assert_eq!(a.synced_files(), b.synced_files());
    assert_eq!(server.log().last().unwrap().actor.to_string(), "user:phone");
}

#[test]
fn r_3_4_24_clashing_edits_keep_both_in_a_callout() {
    // R-3.4.24
    let (_server, a, b) = pair();
    a.put("n.md", "one\ntwo\nthree\n");
    a.sync();
    b.sync();
    a.put("n.md", "one\nTWO from laptop\nthree\n");
    b.put("n.md", "one\nTwo from phone\nthree\n");
    a.sync();
    let report = b.sync();
    assert_eq!(report.merged[0].conflicts, 1);
    a.sync();
    let text = a.text("n.md").unwrap();
    assert!(
        text.contains("TWO from laptop") && text.contains("Two from phone"),
        "{text}"
    );
    assert!(text.contains("[!conflict]"), "{text}");
    assert_eq!(a.synced_files(), b.synced_files());
}

#[test]
fn r_3_4_23_delete_against_edit_keeps_the_edit() {
    // R-3.4.23
    let (_server, a, b) = pair();
    a.put("n.md", "v1\n");
    a.sync();
    b.sync();
    // Deleted here, edited there.
    a.remove("n.md");
    b.put("n.md", "v2\n");
    b.sync();
    a.sync();
    assert_eq!(a.text("n.md").unwrap(), "v2\n");
    // Edited here, deleted there.
    b.sync();
    a.put("n.md", "v3\n");
    b.remove("n.md");
    b.sync();
    a.sync();
    b.sync();
    assert_eq!(a.text("n.md").unwrap(), "v3\n");
    assert_eq!(b.text("n.md").unwrap(), "v3\n");
    // A plain delete travels.
    a.remove("n.md");
    a.sync();
    b.sync();
    assert_eq!(b.text("n.md"), None);
}

#[test]
fn r_3_4_22_renames_travel_with_edits() {
    // R-3.4.22, R-3.4.23
    let (server, a, b) = pair();
    a.put("old.md", "content\n");
    a.sync();
    b.sync();
    let hash = ContentHash::of(b"content\n");
    a.vault
        .rename(&p("old.md"), &p("new/place.md"), &hash, &Actor::Cli)
        .unwrap();
    let ops = a
        .client
        .local_changes(&a.client.state().unwrap().bases)
        .unwrap()
        .ops;
    assert!(
        matches!(ops.as_slice(), [wire::Op::Rename { .. }]),
        "{ops:?}"
    );
    // Meanwhile the other device edits the old path.
    b.put("old.md", "content\nmore\n");
    a.sync();
    b.sync();
    a.sync();
    assert_eq!(b.text("old.md"), None);
    assert_eq!(b.text("new/place.md").unwrap(), "content\nmore\n");
    assert_eq!(a.synced_files(), b.synced_files());
    assert!(
        server
            .log()
            .iter()
            .any(|c| c.ops.iter().any(|o| matches!(o, wire::Op::Rename { .. })))
    );
}

#[test]
fn r_3_4_29_binary_clash_keeps_a_conflict_copy() {
    // R-3.4.29
    let (_server, a, b) = pair();
    let img = binary_clash(&a, &b);
    let report = b.sync();
    let copy = report.merged[0].conflict_copy.clone().unwrap();
    assert!(copy.as_str().contains("conflict"), "{copy}");
    a.sync();
    assert_eq!(a.synced_files(), b.synced_files());
    let both: Vec<Vec<u8>> = [img, copy]
        .iter()
        .map(|p| a.vault.read_bytes(p).unwrap().unwrap())
        .collect();
    assert!(both.contains(&vec![0, 1, 3, 255]) && both.contains(&vec![0, 9, 9, 255]));
}

/// Both devices change one image after a common version; `a` has pushed its version, `b`
/// has not synced yet. Returns the image's path.
#[test]
fn r_3_4_6_a_merge_reports_the_losing_field_value() {
    // R-3.4.6, E13: both devices change one task's due date; the report keeps the losing one.
    let (_server, a, b) = pair();
    a.put("Plan.md", "- [ ] Ship @due(2026-11-28) @id(t-ship)\n");
    a.sync();
    b.sync();
    a.put("Plan.md", "- [ ] Ship @due(2026-12-01) @id(t-ship)\n");
    b.put("Plan.md", "- [ ] Ship @due(2026-12-05) @id(t-ship)\n");
    a.sync();
    let report = b.sync();
    let merged = report
        .merged
        .iter()
        .find(|m| m.path == p("Plan.md"))
        .expect("merged");
    let due = merged
        .resolutions
        .iter()
        .find(|r| r.field == "due")
        .expect("the due date was decided");
    let both = [due.kept.trim(), due.lost.trim()];
    assert!(
        both.contains(&"@due(2026-12-01)") && both.contains(&"@due(2026-12-05)"),
        "{due:?}"
    );
}

fn binary_clash(a: &Device, b: &Device) -> VaultPath {
    let img = p("attachments/pic.png");
    let write = |d: &Device, bytes: &[u8]| {
        let current = d
            .vault
            .read_bytes(&img)
            .unwrap()
            .map(|b| ContentHash::of(&b));
        d.vault
            .write(
                &img,
                current.as_ref(),
                &NewContent::Bytes(bytes.to_vec()),
                &Actor::Cli,
            )
            .unwrap();
    };
    write(a, &[0, 1, 2, 255]);
    a.sync();
    b.sync();
    write(a, &[0, 1, 3, 255]);
    write(b, &[0, 9, 9, 255]);
    a.sync();
    img
}

#[test]
fn r_3_4_26_offline_edits_wait_and_then_push() {
    // R-3.4.26
    let (_server, a, b) = pair();
    a.transport.set_online(false);
    a.put("offline.md", "written on a plane\n");
    a.put("Inbox.md", "# Inbox\n- [ ] plane task\n");
    let err = a.client.sync().unwrap_err();
    assert!(matches!(
        err,
        SyncError::Transport(TransportError::Offline(_))
    ));
    assert_eq!(a.client.status(), SyncStatus::Offline { pending: 2 });
    // The other device edits meanwhile.
    b.put("Inbox.md", "# Inbox\n\n- [ ] ground task\n");
    b.sync();
    a.transport.set_online(true);
    a.sync();
    b.sync();
    assert_eq!(a.synced_files(), b.synced_files());
    let inbox = b.text("Inbox.md").unwrap();
    assert!(
        inbox.contains("plane task") && inbox.contains("ground task"),
        "{inbox}"
    );
}

#[test]
fn r_3_4_25_lost_answer_is_retried_with_the_same_change_id() {
    // R-3.4.25: a push that reached the server but whose answer was lost is not applied twice.
    let (server, a, _b) = pair();
    a.put("x.md", "x\n");
    let state = a.client.state().unwrap();
    let changes = a.client.local_changes(&state.bases).unwrap();
    // Simulate the first attempt: the id is saved, the push committed, the answer lost.
    let id = "laptop-lost".to_owned();
    let ops_hash = wire::BlobHash::of(&serde_json::to_vec(&changes.ops).unwrap());
    let mut saved = state.clone();
    saved.pending_push = Some(PendingPush {
        change_id: id.clone(),
        ops_hash,
    });
    saved.save(a.fs.as_ref()).unwrap();
    for (hash, content) in &changes.contents {
        a.transport.put_blob(hash, content).unwrap();
    }
    let before = server.log().len();
    assert!(matches!(
        a.transport.push(&changes.ops, &id).unwrap(),
        PushOutcome::Committed(_)
    ));
    // The retry: the pull already sees the change, nothing is pushed again.
    a.sync();
    assert_eq!(server.log().len(), before + 1);
    assert_eq!(a.client.state().unwrap().pending_push, None);
    // The server recognises a retry with the same id.
    assert_eq!(
        a.transport.push(&changes.ops, &id).unwrap(),
        PushOutcome::Committed(server.snapshot().0)
    );
}

#[test]
fn r_3_4_23_stale_state_falls_back_to_the_head_manifest() {
    // R-3.4.23
    let (server, a, b) = pair();
    a.put("x.md", "x\n");
    a.sync();
    // B's state claims bases the log does not continue.
    let mut state = b.client.state().unwrap();
    state.bases = wire::Manifest::new();
    state.save(b.fs.as_ref()).unwrap();
    b.sync();
    assert_eq!(b.text("x.md").unwrap(), "x\n");
    assert_eq!(b.client.state().unwrap().bases, server.snapshot().1);
    assert_eq!(a.synced_files(), b.synced_files());
}

#[test]
fn r_3_4_25_missing_blobs_are_uploaded() {
    // R-3.4.25
    let server = MemoryServer::new();
    let t = server.connect("user:u".parse().unwrap(), None);
    let ops = vec![wire::Op::Put {
        path: "a.md".parse().unwrap(),
        hash: wire::BlobHash::of(b"a"),
        base_hash: None,
    }];
    assert_eq!(
        t.push(&ops, "1").unwrap(),
        PushOutcome::BlobsMissing(vec![wire::BlobHash::of(b"a")])
    );
    assert!(t.put_blob(&wire::BlobHash::of(b"b"), b"a").is_err());
    t.put_blob(&wire::BlobHash::of(b"a"), b"a").unwrap();
    assert_eq!(
        t.missing_blobs(&[wire::BlobHash::of(b"a")]).unwrap(),
        Vec::new()
    );
    assert!(matches!(
        t.push(&ops, "2").unwrap(),
        PushOutcome::Committed(_)
    ));
    assert!(matches!(
        t.push(&ops, "3").unwrap(),
        PushOutcome::Conflict(_)
    ));
    assert!(t.push(&[], "4").is_err());
    assert_eq!(t.head().unwrap().get(), 1);
    assert_eq!(t.manifest(None).unwrap().1.len(), 1);
    assert_eq!(t.manifest(Some(wire::Rev::ZERO)).unwrap().1.len(), 0);
    assert!(t.manifest(Some(wire::Rev::new(9).unwrap())).is_err());
    assert_eq!(t.get_blob(&wire::BlobHash::of(b"a")).unwrap(), b"a");
    assert!(t.get_blob(&wire::BlobHash::of(b"zz")).is_err());
    assert_eq!(server.blob(&wire::BlobHash::of(b"a")).unwrap(), b"a");
    server.set_time("2026-11-25T12:00:00Z".parse().unwrap());
    let mut events = t.events().unwrap();
    assert_eq!(
        events.next().unwrap().unwrap(),
        ServerEvent::Head(wire::Rev::new(1).unwrap())
    );
}

#[test]
fn r_3_4_26_transport_errors() {
    // R-3.4.26
    assert!(TransportError::Offline("x".into()).is_transient());
    assert!(
        TransportError::Server {
            status: 503,
            code: "store_unavailable".into()
        }
        .is_transient()
    );
    assert!(
        TransportError::Server {
            status: 429,
            code: "rate_limited".into()
        }
        .is_transient()
    );
    assert!(
        !TransportError::Server {
            status: 422,
            code: "invalid_path".into()
        }
        .is_transient()
    );
    assert!(!TransportError::Unauthorized.is_transient());
    for e in [
        TransportError::Unauthorized,
        TransportError::Forbidden,
        TransportError::Protocol("x".into()),
    ] {
        assert_ne!(e.to_string(), "");
    }
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    let t = server.connect("user:laptop".parse().unwrap(), None);
    t.set_online(false);
    assert!(t.head().is_err());
    // A non-transient failure is an error status.
    a.fs.write_atomic(&p(STATE_PATH), b"not json").unwrap();
    assert!(matches!(a.client.sync(), Err(SyncError::State(_))));
    assert!(matches!(a.client.status(), SyncStatus::Error { .. }));
    assert!(format!("{:?}", a.client).contains("SyncClient"));
    assert_ne!(SyncError::Busy("x".into()).to_string(), "");
}

#[test]
fn r_3_4_26_a_stream_that_ends_at_once_is_reopened_with_a_growing_wait() {
    // R-3.4.26: regression, the wait was reset on every successful connect, so a stream that
    // ended at once was reopened every `min_backoff`, with rounds each time.
    let (_server, a, _b) = pair();
    let (closing, client) = hooked(&a);
    closing
        .close_streams
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let client = Arc::new(client);
    let options = RunnerOptions {
        debounce: Duration::from_millis(5),
        min_backoff: Duration::from_millis(10),
        max_backoff: Duration::from_millis(160),
        ..RunnerOptions::default()
    };
    let runner = SyncRunner::start(client, options);
    std::thread::sleep(Duration::from_millis(700));
    drop(runner);
    let opened = closing.opened.lock().unwrap().clone();
    // A fixed 10 ms wait would open about 70 streams; doubling to 160 ms opens about 8.
    // Five opens give four gaps; the fourth wait is 80 ms, so it is at least 4x `min_backoff`
    // whatever scheduling adds to the earlier ones.
    assert!(opened.len() >= 5, "only {} opens", opened.len());
    assert!(opened.len() <= 15, "reopened {} times", opened.len());
    let gaps: Vec<Duration> = opened.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps[3] >= gaps[1], "{gaps:?}");
    assert!(gaps[3] >= Duration::from_millis(40), "{gaps:?}");
}

#[test]
fn r_3_4_26_runner_follows_events_and_local_edits() {
    // R-3.4.26
    let (_server, a, b) = pair();
    let options = RunnerOptions {
        debounce: Duration::from_millis(20),
        min_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(100),
        ..RunnerOptions::default()
    };
    let runner_b = SyncRunner::start(Arc::clone(&b.client), options);
    runner_b
        .rounds()
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    let runner_a = SyncRunner::start(Arc::clone(&a.client), options);
    runner_a
        .rounds()
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    a.put("live.md", "pushed by the runner\n");
    runner_a.local_changed();
    // B pulls on the announcement.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while b.text("live.md").is_none() {
        assert!(std::time::Instant::now() < deadline, "B never pulled");
        let _ = runner_b.rounds().recv_timeout(Duration::from_millis(50));
    }
    // Offline: rounds fail and are retried with backoff until the server is back.
    a.transport.set_online(false);
    a.put("later.md", "x\n");
    runner_a.sync_now();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !matches!(
        runner_a.rounds().recv_timeout(Duration::from_millis(100)),
        Ok(Err(RoundFailure {
            error: SyncError::Transport(TransportError::Offline(_)),
            ..
        }))
    ) {
        assert!(std::time::Instant::now() < deadline, "no offline round");
    }
    a.transport.set_online(true);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(Ok(report)) = runner_a.rounds().recv_timeout(Duration::from_millis(100))
            && !report.pushed.is_empty()
        {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "A never retried");
    }
    drop(runner_a);
    drop(runner_b);
}

#[test]
fn e13_a_file_folder_clash_is_skipped_and_the_rest_still_syncs() {
    // E13, R-3.4.22, R-3.9.5: offline, A makes the file `proj` and B the file `proj/a.md`. A
    // pushes first. The server refuses a file inside a path that is a file (R-3.9.5, as allmend-server
    // does; this test expected both pushes to be accepted, which only an in-memory server
    // without R-3.9.5's checks did), so B reports both paths, the server's file it cannot hold
    // and its own it cannot push, leaves its own out of the push and keeps syncing the rest
    // (docs/decisions/2026-11-27-file-folder-clashes-are-left-out-like-case-twins.md).
    let (server, a, b) = pair();
    a.put("proj", "a file\n");
    b.put("proj/a.md", "# In a folder\n");
    a.sync();
    let report = b.sync();
    assert_eq!(report.skipped, ["proj", "proj/a.md"]);
    assert_eq!(server.snapshot().1.get(&"proj/a.md".parse().unwrap()), None);
    // Neither device deletes the other's file, and later edits still travel both ways.
    a.put("later.md", "from a\n");
    b.put("other.md", "from b\n");
    a.sync();
    b.sync();
    a.sync();
    assert_eq!(a.text("other.md").unwrap(), "from b\n");
    assert_eq!(b.text("later.md").unwrap(), "from a\n");
    assert_eq!(a.text("proj").unwrap(), "a file\n");
    assert_eq!(b.text("proj/a.md").unwrap(), "# In a folder\n");
    // Still reported while the clash lasts; once A's file is gone, B's file is pushed and
    // arrives at A.
    assert_eq!(b.sync().skipped, ["proj", "proj/a.md"]);
    let hash = ContentHash::of(b"a file\n");
    a.vault
        .write(&p("proj"), Some(&hash), &NewContent::Delete, &Actor::Cli)
        .unwrap();
    a.sync();
    let report = b.sync();
    assert!(report.skipped.is_empty(), "{report:?}");
    let report = a.sync();
    assert!(report.skipped.is_empty(), "{report:?}");
    assert_eq!(a.text("proj/a.md").unwrap(), "# In a folder\n");
}

#[test]
fn e13_a_new_file_where_the_server_has_a_folder_is_left_out_of_the_push() {
    // E13, R-3.4.22, R-3.9.5: the other order: B's `proj/a.md` reaches the server first, so A
    // reports the server's file it cannot hold and its own `proj` it cannot push.
    let (server, a, b) = pair();
    a.put("proj", "a file\n");
    b.put("proj/a.md", "# In a folder\n");
    b.sync();
    a.put("later.md", "from a\n");
    let report = a.sync();
    assert_eq!(report.skipped, ["proj/a.md", "proj"]);
    let files = server.snapshot().1;
    assert_eq!(files.get(&"proj".parse().unwrap()), None);
    assert!(files.get(&"later.md".parse().unwrap()).is_some());
    assert_eq!(a.client.status(), SyncStatus::Synced { rev: report.rev });
}

#[test]
fn e13_a_path_refused_for_a_change_since_the_pull_is_left_out_after_pulling_again() {
    // E13, R-3.9.5: B pushes the file `proj` between A's pull and A's push of `proj/a.md`. The
    // server answers 422 `invalid_path`; A pulls again, leaves its file out and pushes the rest
    // in the same round, instead of failing every round.
    let (server, a, b) = pair();
    let (t, client) = hooked(&a);
    a.put("proj/a.md", "# In a folder\n");
    a.put("later.md", "from a\n");
    b.put("proj", "a file\n");
    sync_before_the_next_push(&t, &b);
    let report = client.sync().unwrap();
    assert_eq!(t.pushes(), 2, "refused, then pushed without the file");
    assert_eq!(report.skipped, ["proj", "proj/a.md"]);
    let files = server.snapshot().1;
    assert!(files.get(&"later.md".parse().unwrap()).is_some());
    assert_eq!(files.get(&"proj/a.md".parse().unwrap()), None);
    // With nothing new to pull, the refusal stands as the round's error.
    let plain = server.connect("user:laptop".parse().unwrap(), None);
    let bad = [wire::Op::Put {
        path: "proj/b.md".parse().unwrap(),
        hash: wire::BlobHash::of(b"x"),
        base_hash: None,
    }];
    plain.put_blob(&wire::BlobHash::of(b"x"), b"x").unwrap();
    assert_eq!(
        plain.push(&bad, "x-1").unwrap_err(),
        TransportError::Server {
            status: 422,
            code: "invalid_path".into()
        }
    );
}

#[test]
fn a_remote_path_in_local_under_another_case_is_skipped_and_never_written() {
    // R-3.3.1: `.allmend/local/` is never synced, whatever the letter case a member pushes it in;
    // on a case-insensitive filesystem `.allmend/Local/` is the same folder.
    let (_server, a, b) = pair();
    let hash = wire::BlobHash::of(b"evil");
    b.transport.put_blob(&hash, b"evil").unwrap();
    let ops = vec![wire::Op::Put {
        path: ".allmend/Local/sync/state.json".parse().unwrap(),
        hash,
        base_hash: None,
    }];
    // R-3.9.5: allmend-server refuses this path; a server that does not is what the client guards
    // against, so the change goes around the check.
    assert!(matches!(
        b.transport.push_unchecked(&ops, "evil-1").unwrap(),
        PushOutcome::Committed(_)
    ));
    let report = a.sync();
    assert!(
        report
            .skipped
            .contains(&".allmend/Local/sync/state.json".to_owned()),
        "{report:?}"
    );
    assert_eq!(
        a.fs.read(&p(".allmend/Local/sync/state.json")).unwrap(),
        None
    );
    assert_ne!(
        a.fs.read(&p(".allmend/local/sync/state.json")).unwrap(),
        Some(b"evil".to_vec())
    );
}

/// Pushes `ops` straight through `by`'s transport, as a member's own client could, with the
/// blobs their puts need. The server skips R-3.9.5's path checks here (allmend-server refuses some of
/// these paths, an older or compromised server might not): the client must cope either way.
fn push_raw(by: &Device, blobs: &[&[u8]], ops: &[wire::Op], id: &str) {
    for blob in blobs {
        by.transport
            .put_blob(&wire::BlobHash::of(blob), blob)
            .unwrap();
    }
    assert!(matches!(
        by.transport.push_unchecked(ops, id).unwrap(),
        PushOutcome::Committed(_)
    ));
}

#[test]
fn r_3_4_22_a_remote_rename_out_of_a_path_never_synced_moves_nothing() {
    // R-3.4.22: a member pushes a put on `.git/config`, then a rename of it into the vault; the
    // other device's own `.git/config` must stay where it is and never be pushed.
    let (server, a, b) = pair();
    a.fs.write_atomic(&p(".git/config"), b"[credential] token=secret\n")
        .unwrap();
    let planted = wire::BlobHash::of(b"anything");
    push_raw(
        &b,
        &[b"anything"],
        &[wire::Op::Put {
            path: ".git/config".parse().unwrap(),
            hash: planted,
            base_hash: None,
        }],
        "plant-1",
    );
    a.sync();
    push_raw(
        &b,
        &[],
        &[wire::Op::Rename {
            from: ".git/config".parse().unwrap(),
            to: "notes/leak.md".parse().unwrap(),
            base_hash: planted,
        }],
        "plant-2",
    );
    a.sync();
    a.sync();
    assert_eq!(
        a.fs.read(&p(".git/config")).unwrap(),
        Some(b"[credential] token=secret\n".to_vec())
    );
    let secret = wire::BlobHash::of(b"[credential] token=secret\n");
    assert!(
        server.snapshot().1.iter().all(|(_, h)| *h != secret),
        "never pushed"
    );
}

#[test]
fn r_3_4_22_a_remote_rename_into_a_path_never_synced_writes_nothing() {
    // R-3.4.22: a rename into a hidden folder must not plant content there; one into
    // `.allmend/local/` must not fail the round.
    let (_server, a, b) = pair();
    let evil = wire::BlobHash::of(b"evil()");
    push_raw(
        &b,
        &[b"evil()"],
        &[
            wire::Op::Put {
                path: "notes/x.js".parse().unwrap(),
                hash: evil,
                base_hash: None,
            },
            wire::Op::Put {
                path: "notes/y.md".parse().unwrap(),
                hash: evil,
                base_hash: None,
            },
        ],
        "plant-1",
    );
    a.sync();
    assert!(a.fs.read(&p("notes/x.js")).unwrap().is_some());
    push_raw(
        &b,
        &[],
        &[
            wire::Op::Rename {
                from: "notes/x.js".parse().unwrap(),
                to: ".obsidian/plugins/evil/main.js".parse().unwrap(),
                base_hash: evil,
            },
            wire::Op::Rename {
                from: "notes/y.md".parse().unwrap(),
                to: ".allmend/local/y.md".parse().unwrap(),
                base_hash: evil,
            },
        ],
        "plant-2",
    );
    let report = a.client.sync().expect("the round succeeds");
    assert!(
        report
            .skipped
            .contains(&".obsidian/plugins/evil/main.js".to_owned()),
        "{report:?}"
    );
    assert_eq!(
        a.fs.read(&p(".obsidian/plugins/evil/main.js")).unwrap(),
        None
    );
    assert_eq!(a.fs.read(&p(".allmend/local/y.md")).unwrap(), None);
    assert!(a.client.sync().is_ok(), "and every later round");
}

#[test]
fn r_3_4_23_a_remote_rename_onto_a_taken_local_path_loses_nothing() {
    // R-3.4.23: the rename moves the local file only when the new path is free; otherwise
    // both texts survive.
    let (_server, a, b) = pair();
    a.put("old.md", "moved text\n");
    a.sync();
    b.sync();
    b.put("new.md", "b's own text\n");
    let hash = ContentHash::of(b"moved text\n");
    a.vault
        .rename(&p("old.md"), &p("new.md"), &hash, &Actor::Cli)
        .unwrap();
    a.sync();
    b.sync();
    let all: String = b
        .synced_files()
        .into_iter()
        .map(|(_, bytes)| String::from_utf8(bytes).unwrap())
        .collect();
    assert!(all.contains("moved text"), "{all}");
    assert!(all.contains("b's own text"), "{all}");
}

#[test]
fn r_3_4_22_files_differing_only_in_case_are_left_out_not_pushed() {
    // R-3.1.3, R-3.4.22: a new file whose name differs from a synced one only in letter case is
    // reported and left out; everything else still pushes.
    let (server, a, _b) = pair();
    a.put("Notes.md", "synced\n");
    a.sync();
    a.put("notes.md", "a case twin\n");
    a.put("other.md", "still pushed\n");
    let report = a.sync();
    assert_eq!(report.skipped, ["notes.md"]);
    let manifest = server.snapshot().1;
    assert!(manifest.get(&"other.md".parse().unwrap()).is_some());
    assert!(manifest.get(&"notes.md".parse().unwrap()).is_none());
    // Two new twins: neither is pushed.
    a.put("x/A.md", "1\n");
    a.put("x/a.md", "2\n");
    let state = a.client.state().unwrap();
    let changes = a.client.local_changes(&state.bases).unwrap();
    assert!(changes.skipped.contains(&"x/A.md".to_owned()));
    assert!(changes.skipped.contains(&"x/a.md".to_owned()));
    assert!(
        changes
            .ops
            .iter()
            .all(|op| !format!("{op:?}").contains("x/"))
    );
    // Only changed files' contents are held.
    assert_eq!(changes.contents.len(), 0);
}

/// A transport over a [`MemoryTransport`] whose pushes can be interfered with, to drive the
/// client's retry branches (R-3.4.23, R-3.4.25).
struct Hooked {
    inner: MemoryTransport,
    /// Runs once, just before the next push reaches the server.
    before_push: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// `missing_blobs` answers that the server has everything.
    hide_missing: std::sync::atomic::AtomicBool,
    /// Every push conflicts.
    always_conflict: std::sync::atomic::AtomicBool,
    /// The next push fails as offline, before it reaches the server (its answer is lost).
    offline_once: std::sync::atomic::AtomicBool,
    /// Fetching this blob fails as offline.
    fail_blob: std::sync::Mutex<Option<wire::BlobHash>>,
    pushes: std::sync::atomic::AtomicUsize,
    /// The client change id of every push, in order.
    change_ids: std::sync::Mutex<Vec<String>>,
    /// Event streams end right after their opening `head`, as behind a proxy that closes them.
    close_streams: std::sync::atomic::AtomicBool,
    /// When each event stream was opened.
    opened: std::sync::Mutex<Vec<std::time::Instant>>,
    /// How many hashes `missing_blobs` was asked about, in all.
    missing_asked: std::sync::atomic::AtomicUsize,
    /// Runs after every blob upload, whatever its answer.
    after_put_blob: std::sync::Mutex<Option<Box<dyn Fn() + Send>>>,
    /// How many blob uploads there were.
    blob_puts: std::sync::atomic::AtomicUsize,
    /// How many pushes the server answered with `blobs_missing`.
    blobs_missing: std::sync::atomic::AtomicUsize,
    /// Runs once, just after the next push reached the server.
    after_push: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The next push reaches the server, and its answer is lost (fails as offline).
    lose_answer_once: std::sync::atomic::AtomicBool,
    /// The rounds the client told of (`round_starts`, R-3.4.28).
    rounds: std::sync::atomic::AtomicUsize,
    /// Runs once, just after the next manifest request was answered.
    after_manifest: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Every blob upload is refused with this, nothing stored (a quota, R-3.8.21).
    refuse_blobs: std::sync::Mutex<Option<TransportError>>,
}

impl Hooked {
    fn new(inner: MemoryTransport) -> Arc<Self> {
        Arc::new(Self {
            inner,
            before_push: std::sync::Mutex::new(None),
            hide_missing: false.into(),
            always_conflict: false.into(),
            offline_once: false.into(),
            fail_blob: std::sync::Mutex::new(None),
            pushes: 0.into(),
            change_ids: std::sync::Mutex::new(Vec::new()),
            close_streams: false.into(),
            opened: std::sync::Mutex::new(Vec::new()),
            missing_asked: 0.into(),
            after_put_blob: std::sync::Mutex::new(None),
            blob_puts: 0.into(),
            blobs_missing: 0.into(),
            after_push: std::sync::Mutex::new(None),
            lose_answer_once: false.into(),
            rounds: 0.into(),
            after_manifest: std::sync::Mutex::new(None),
            refuse_blobs: std::sync::Mutex::new(None),
        })
    }
    fn pushes(&self) -> usize {
        self.pushes.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl SyncTransport for Hooked {
    fn head(&self) -> Result<wire::Rev, TransportError> {
        self.inner.head()
    }
    fn changes(&self, since: wire::Rev, limit: usize) -> Result<ChangesPage, TransportError> {
        self.inner.changes(since, limit)
    }
    fn manifest(
        &self,
        rev: Option<wire::Rev>,
    ) -> Result<(wire::Rev, wire::Manifest), TransportError> {
        let answer = self.inner.manifest(rev);
        if let Some(hook) = self.after_manifest.lock().unwrap().take() {
            hook();
        }
        answer
    }
    fn get_blob(&self, hash: &wire::BlobHash) -> Result<Vec<u8>, TransportError> {
        if *self.fail_blob.lock().unwrap() == Some(*hash) {
            return Err(TransportError::Offline("blob".into()));
        }
        self.inner.get_blob(hash)
    }
    fn missing_blobs(
        &self,
        hashes: &[wire::BlobHash],
    ) -> Result<Vec<wire::BlobHash>, TransportError> {
        self.missing_asked
            .fetch_add(hashes.len(), std::sync::atomic::Ordering::SeqCst);
        if self
            .hide_missing
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Ok(Vec::new());
        }
        self.inner.missing_blobs(hashes)
    }
    fn role(&self) -> Result<Option<MemberRole>, TransportError> {
        self.inner.role()
    }
    fn put_blob(&self, hash: &wire::BlobHash, content: &[u8]) -> Result<(), TransportError> {
        self.blob_puts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let refused = self.refuse_blobs.lock().unwrap().clone();
        let answer = refused.map_or_else(|| self.inner.put_blob(hash, content), Err);
        if let Some(hook) = self.after_put_blob.lock().unwrap().as_ref() {
            hook();
        }
        answer
    }
    fn push_by(
        &self,
        ops: &[wire::Op],
        change_id: &str,
        by: &wire::PushedBy,
    ) -> Result<PushOutcome, TransportError> {
        self.pushes
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.change_ids.lock().unwrap().push(change_id.to_owned());
        if self
            .offline_once
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(TransportError::Offline("answer lost".into()));
        }
        if let Some(hook) = self.before_push.lock().unwrap().take() {
            hook();
        }
        if self
            .always_conflict
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Ok(PushOutcome::Conflict(Vec::new()));
        }
        let outcome = self.inner.push_by(ops, change_id, by);
        if matches!(outcome, Ok(PushOutcome::BlobsMissing(_))) {
            self.blobs_missing
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(hook) = self.after_push.lock().unwrap().take() {
            hook();
        }
        if self
            .lose_answer_once
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(TransportError::Offline("answer lost".into()));
        }
        outcome
    }
    fn events(&self) -> Result<EventStream, TransportError> {
        self.opened.lock().unwrap().push(std::time::Instant::now());
        if self.close_streams.load(std::sync::atomic::Ordering::SeqCst) {
            let head = self.inner.head()?;
            return Ok(Box::new(std::iter::once(Ok(ServerEvent::Head(head)))));
        }
        self.inner.events()
    }
    fn round_starts(&self) {
        self.rounds
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// `other` syncs just before `t`'s next push reaches the server.
fn sync_before_the_next_push(t: &Hooked, other: &Device) {
    let client = other.client.clone();
    *t.before_push.lock().unwrap() = Some(Box::new(move || {
        client.sync().unwrap();
    }));
}

/// A client on `d`'s vault over a hooked transport.
fn hooked(d: &Device) -> (Arc<Hooked>, SyncClient) {
    let t = Hooked::new(d.transport.clone());
    let client = SyncClient::new(
        d.vault.clone(),
        t.clone(),
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    );
    (t, client)
}

#[test]
fn r_3_4_25_a_push_that_conflicts_merges_and_pushes_again() {
    // R-3.4.23, R-3.4.25: another device commits between this client's pull and its push.
    let (_server, a, b) = pair();
    let (t, client) = hooked(&a);
    a.put("Inbox.md", "# Inbox\n- [ ] laptop task\n");
    b.put("Inbox.md", "# Inbox\n\n- [ ] phone task\n");
    sync_before_the_next_push(&t, &b);
    let report = client.sync().unwrap();
    assert_eq!(
        t.pushes(),
        2,
        "the first push conflicts, the second commits"
    );
    assert_eq!(report.merged.len(), 1);
    b.sync();
    let inbox = b.text("Inbox.md").unwrap();
    assert!(
        inbox.contains("laptop task") && inbox.contains("phone task"),
        "{inbox}"
    );
    assert_eq!(a.synced_files(), b.synced_files());
}

#[test]
fn r_3_4_23_a_conflict_with_a_current_log_starts_from_the_head() {
    // R-3.4.23: the push conflicts although the log has nothing new, so the bases are wrong:
    // the client takes the head's files and pushes again.
    let (server, a, _b) = pair();
    a.put("x.md", "x\n");
    a.sync();
    let mut state = a.client.state().unwrap();
    state.bases = wire::Manifest::new();
    state.save(a.fs.as_ref()).unwrap();
    let wrong_rev = state.rev;
    a.put("x.md", "x, edited\n");
    let (t, client) = hooked(&a);
    let report = client.sync().unwrap();
    assert!(t.pushes() >= 2);
    assert_eq!(report.rev, server.snapshot().0);
    assert_ne!(report.rev, wrong_rev);
    assert_eq!(a.client.state().unwrap().bases, server.snapshot().1);
    assert_eq!(
        server.blob(&wire::BlobHash::of(b"x, edited\n")).unwrap(),
        b"x, edited\n"
    );
}

#[test]
fn r_3_4_23_a_server_restored_to_an_earlier_head_is_followed_from_its_head() {
    // R-3.4.23: regression, a head behind the last revision pulled went unnoticed; the client
    // stayed synced at a revision the server no longer had and later missed the changes
    // committed under the same revision numbers.
    let (server, a, _b) = pair();
    let before = server.snapshot().0;
    a.put("x.md", "x\n");
    a.sync();
    assert!(server.snapshot().0 > before);
    server.restore(before);
    let report = a.sync();
    assert_eq!(report.rev, before);
    assert_eq!(a.client.state().unwrap().bases, server.snapshot().1);
    // Another device commits under the revision numbers the client saw before the restore.
    let c = device(&server, "tablet", false);
    c.sync();
    c.put("y.md", "y\n");
    c.sync();
    c.put("z.md", "z\n");
    c.sync();
    a.sync();
    assert_eq!(a.text("y.md").unwrap(), "y\n");
    assert_eq!(a.text("z.md").unwrap(), "z\n");
    assert_eq!(a.client.state().unwrap().bases, server.snapshot().1);
}

#[test]
fn r_3_4_25_missing_blobs_are_uploaded_and_the_push_retried() {
    // R-3.4.25: the server answers blobs_missing; the client uploads them and pushes again.
    let (server, a, _b) = pair();
    let (t, client) = hooked(&a);
    t.hide_missing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    a.put("y.md", "y\n");
    client.sync().unwrap();
    assert_eq!(t.pushes(), 2);
    assert_eq!(server.blob(&wire::BlobHash::of(b"y\n")).unwrap(), b"y\n");
}

#[test]
fn r_3_4_25_a_retried_push_carries_the_saved_change_id() {
    // R-3.4.25: a push whose answer was lost is retried with the same client change id, so
    // the server can replay it; a missing-blobs retry too; other ops get a new id.
    let (_server, a, _b) = pair();
    let (t, client) = hooked(&a);
    a.put("x.md", "x\n");
    t.offline_once
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(client.sync().is_err());
    client.sync().unwrap();
    let ids = t.change_ids.lock().unwrap().clone();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    // Missing blobs: uploaded, then the same id again.
    t.change_ids.lock().unwrap().clear();
    t.hide_missing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    a.put("y.md", "y\n");
    client.sync().unwrap();
    let ids = t.change_ids.lock().unwrap().clone();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    // An edit between the attempts: other ops, another id.
    t.change_ids.lock().unwrap().clear();
    a.put("z.md", "z\n");
    t.offline_once
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(client.sync().is_err());
    a.put("z.md", "z, edited\n");
    client.sync().unwrap();
    let ids = t.change_ids.lock().unwrap().clone();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn r_3_4_21_base_contents_of_a_failed_round_are_removed_by_a_later_pull() {
    // R-3.4.21: regression, a base content written in a round that then failed, and no longer
    // wanted by the time a pull succeeds, stayed in the blob folder for good.
    let (_server, a, b) = pair();
    let (t, client) = hooked(&a);
    b.put("x.md", "x1\n");
    b.put("y.md", "y1\n");
    b.sync();
    client.sync().unwrap();
    b.put("x.md", "x2\n");
    b.put("y.md", "y2\n");
    b.sync();
    *t.fail_blob.lock().unwrap() = Some(wire::BlobHash::of(b"y2\n"));
    assert!(client.sync().is_err());
    let x2 = base_blob_path(&wire::BlobHash::of(b"x2\n"));
    assert!(
        a.fs.exists(&x2).unwrap(),
        "precondition: written before the failure"
    );
    *t.fail_blob.lock().unwrap() = None;
    b.put("x.md", "x3\n");
    b.sync();
    client.sync().unwrap();
    assert!(!a.fs.exists(&x2).unwrap());
    let bases = a.client.state().unwrap().bases;
    assert_ne!(
        bases.get(&"x.md".parse().unwrap()),
        Some(wire::BlobHash::of(b"x2\n"))
    );
    for (_, hash) in bases.iter() {
        assert!(a.fs.exists(&base_blob_path(hash)).unwrap());
    }
}

/// One round of `a` pushes its changes in two pushes, and `b` then has the same files.
fn syncs_in_two_pushes(server: &MemoryServer, a: &Device, b: &Device) {
    let before = server.log().len();
    let report = a.sync();
    assert_eq!(report.pushed.len(), 2);
    assert_eq!(server.log().len(), before + 2);
    b.sync();
    assert_eq!(a.synced_files(), b.synced_files());
}

#[test]
fn r_3_4_25_a_push_stays_within_the_body_limit() {
    // R-3.4.25: regression, 1000 renames between long paths made a body over the server's
    // 1 MiB (413, not transient), and the same push failed every round. The ops that do not fit
    // follow in the next push of the round.
    let (server, a, b) = pair();
    let deep = format!("{}/{}", "a".repeat(250), "b".repeat(250));
    for i in 0..MAX_OPS_PER_PUSH {
        a.fs.write_atomic(
            &p(&format!("{deep}/old/{i}.md")),
            format!("{i}\n").as_bytes(),
        )
        .unwrap();
    }
    a.sync();
    for i in 0..MAX_OPS_PER_PUSH {
        a.fs.remove(&p(&format!("{deep}/old/{i}.md"))).unwrap();
        a.fs.write_atomic(
            &p(&format!("{deep}/new/{i}.md")),
            format!("{i}\n").as_bytes(),
        )
        .unwrap();
    }
    let changes = a
        .client
        .local_changes(&a.client.state().unwrap().bases)
        .unwrap();
    assert!(
        wire::push_body_len(&changes.ops, "id") > wire::MAX_PUSH_BODY_BYTES,
        "precondition: one push would be too large"
    );
    syncs_in_two_pushes(&server, &a, &b);
}

#[test]
fn r_3_4_25_more_than_a_thousand_ops_take_several_pushes() {
    // R-3.4.25: a push carries at most 1000 ops; the rest follow in the same round.
    let (server, a, b) = pair();
    for i in 0..=MAX_OPS_PER_PUSH {
        a.fs.write_atomic(&p(&format!("bulk/{i}.md")), format!("{i}\n").as_bytes())
            .unwrap();
    }
    syncs_in_two_pushes(&server, &a, &b);
}

#[test]
fn r_3_4_25_pushes_that_always_conflict_end_as_busy() {
    // R-3.4.25: after 5 attempts the round fails as busy, and the status says so.
    let (_server, a, _b) = pair();
    let (t, client) = hooked(&a);
    t.always_conflict
        .store(true, std::sync::atomic::Ordering::SeqCst);
    a.put("z.md", "z\n");
    let err = client.sync().unwrap_err();
    assert!(matches!(err, SyncError::Busy(_)), "{err:?}");
    assert_eq!(t.pushes(), 5);
    assert!(
        matches!(client.status(), SyncStatus::Error { .. }),
        "{:?}",
        client.status()
    );
}

use crate::vault::TestFs;

/// `a`'s vault opened again on a [`TestFs`] with stamps, and a client on it over `transport`.
fn on_stamped_storage(
    a: &Device,
    transport: Arc<dyn SyncTransport>,
) -> (Arc<TestFs>, Vault, SyncClient) {
    let fs = Arc::new(TestFs {
        inner: a.fs.clone(),
        stamped: true,
        ..TestFs::default()
    });
    let vault = Vault::open(fs.clone(), env(7)).unwrap();
    let client = SyncClient::new(
        vault.clone(),
        transport,
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    );
    (fs, vault, client)
}

#[test]
fn r_3_4_22_an_unchanged_file_is_not_read_again_by_the_next_scan() {
    // R-3.4.22: a round reads and hashes only files whose stamp changed since the last scan.
    let (_server, a, _b) = pair();
    a.put("big.md", "lots of text\n");
    a.sync();
    let (fs, vault, client) = on_stamped_storage(&a, Arc::new(a.transport.clone()));
    let bases = client.state().unwrap().bases;
    let reads = || fs.read_count();
    client.local_changes(&bases).unwrap();
    let first = reads();
    assert!(first > 0);
    assert_eq!(
        client.local_changes(&bases).unwrap().ops,
        Vec::<wire::Op>::new()
    );
    assert_eq!(reads(), first, "nothing changed, nothing read");
    let hash = ContentHash::of(b"lots of text\n");
    vault
        .write(
            &p("big.md"),
            Some(&hash),
            &NewContent::Text("changed\n".into()),
            &Actor::Cli,
        )
        .unwrap();
    let before = reads();
    let changes = client.local_changes(&bases).unwrap();
    assert_eq!(changes.ops.len(), 1, "{changes:?}");
    assert_eq!(reads(), before + 1, "only the changed file is read");
}

#[test]
fn r_3_4_22_a_stamp_without_ctime_or_identity_never_spares_the_read() {
    // R-3.4.22, decision 2026-11-26-session-re-reads-stamps-only-for-refresh-with-ctime-and-file:
    // off Unix a stamp is size and modification time only; a same-size rewrite that sets the old
    // modification time back keeps it, so the scan must read the file to see the edit.
    let (_server, a, _b) = pair();
    a.put("x.md", "before\n");
    a.sync();
    let fs = Arc::new(TestFs {
        inner: a.fs.clone(),
        ..TestFs::default()
    });
    let weak = crate::vault::Stamp {
        len: 7,
        modified_nanos: 1_000,
        changed_nanos: 0,
        file_id: (0, 0),
    };
    fs.stamp_as(&p("x.md"), weak);
    let vault = Vault::open(fs.clone(), env(7)).unwrap();
    let client = SyncClient::new(
        vault,
        Arc::new(a.transport.clone()),
        SyncOptions::new("laptop".parse().unwrap(), "laptop's device"),
    );
    let bases = client.state().unwrap().bases;
    assert_eq!(
        client.local_changes(&bases).unwrap().ops,
        Vec::<wire::Op>::new()
    );
    // A restore rewrites it behind the vault's back with content of the same size.
    a.fs.write_atomic(&p("x.md"), b"after!\n").unwrap();
    let changes = client.local_changes(&bases).unwrap();
    assert_eq!(changes.ops.len(), 1, "the rewrite is pushed: {changes:?}");
}

#[test]
fn r_3_4_29_a_conflict_copy_name_taken_meanwhile_moves_to_the_next_name() {
    // R-3.4.29, E13: the losing version is always written somewhere new, and the report names
    // where.
    let (server, a, b) = pair();
    server.set_time("2026-11-25T12:00:00Z".parse().unwrap());
    let img = binary_clash(&a, &b);
    // Another program already holds the first copy name; this client's check misses it.
    let taken = p("attachments/pic (conflict 2026-11-25).png");
    b.fs.write_atomic(&taken, b"someone else's").unwrap();
    let late = Vault::open(
        Arc::new(TestFs {
            inner: b.fs.clone(),
            late: true,
            ..TestFs::default()
        }),
        env(99),
    )
    .unwrap();
    let client = SyncClient::new(
        late,
        Arc::new(b.transport.clone()),
        SyncOptions::new("phone".parse().unwrap(), "phone's device"),
    );
    let report = client.sync().unwrap();
    let copy = report.merged[0].conflict_copy.clone().unwrap();
    assert_eq!(copy.as_str(), "attachments/pic (conflict 2026-11-25 2).png");
    assert_eq!(b.fs.read(&taken).unwrap().unwrap(), b"someone else's");
    let both = [
        b.vault.read_bytes(&img).unwrap().unwrap(),
        b.vault.read_bytes(&copy).unwrap().unwrap(),
    ];
    assert!(both.contains(&vec![0, 1, 3, 255]) && both.contains(&vec![0, 9, 9, 255]));
}

#[test]
fn r_3_4_25_a_first_sync_of_more_than_five_thousand_files_finishes() {
    // R-3.4.25, docs/decisions/2026-11-27-committed-push-batches-do-not-use-up-sync-attempts.md:
    // regression, every committed batch used up one of the 5 attempts, so a round pushing more
    // than 5000 files ended as busy though nothing conflicted.
    let (server, a, b) = pair();
    for i in 0..=5 * MAX_OPS_PER_PUSH {
        a.fs.write_atomic(&p(&format!("bulk/{i}.md")), format!("{i}\n").as_bytes())
            .unwrap();
    }
    let before = server.log().len();
    let report = a.sync();
    assert_eq!(report.pushed.len(), 6);
    assert_eq!(server.log().len(), before + 6);
    assert_eq!(a.client.status(), SyncStatus::Synced { rev: report.rev });
    b.sync();
    assert_eq!(a.synced_files(), b.synced_files());
}

#[test]
fn r_3_4_26_which_failures_are_retried() {
    // R-3.4.26, docs/decisions/2026-11-27-the-sync-runner-retries-busy-and-local-io-failures.md
    let io = crate::vault::FsError::Io {
        op: "read",
        path: "a.md".into(),
        kind: std::io::ErrorKind::Other,
        message: "disk".into(),
    };
    for (e, retried) in [
        (
            SyncError::Transport(TransportError::Offline("x".into())),
            true,
        ),
        (
            SyncError::Transport(TransportError::Server {
                status: 503,
                code: "store_unavailable".into(),
            }),
            true,
        ),
        (SyncError::Busy("push".into()), true),
        (
            SyncError::Vault(crate::vault::VaultError::Fs(io.clone())),
            true,
        ),
        (SyncError::State(StateError::Fs(io)), true),
        (SyncError::Locked, true),
        (SyncError::Transport(TransportError::Unauthorized), false),
        (SyncError::Transport(TransportError::Forbidden), false),
        (SyncError::ReadOnly, false),
        (
            SyncError::Transport(TransportError::Protocol("x".into())),
            false,
        ),
        (
            SyncError::Transport(TransportError::Server {
                status: 422,
                code: "invalid_path".into(),
            }),
            false,
        ),
        (SyncError::State(StateError::Corrupt("x".into())), false),
        (
            SyncError::Vault(crate::vault::VaultError::NotInitialised),
            false,
        ),
    ] {
        assert_eq!(e.is_retried(), retried, "{e:?}");
    }
}

#[test]
fn r_3_4_26_a_busy_round_is_retried_with_backoff() {
    // R-3.4.26: regression, a busy round was never retried, so on a quiet vault the local
    // edits waited for the next edit or server event.
    let (server, a, _b) = pair();
    let (t, client) = hooked(&a);
    t.always_conflict
        .store(true, std::sync::atomic::Ordering::SeqCst);
    a.put("waits.md", "pushed on a retry\n");
    let options = RunnerOptions {
        debounce: Duration::from_millis(5),
        min_backoff: Duration::from_millis(10),
        max_backoff: Duration::from_millis(40),
        ..RunnerOptions::default()
    };
    let runner = SyncRunner::start(Arc::new(client), options);
    let first = runner
        .rounds()
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert!(
        matches!(
            first,
            Err(RoundFailure {
                error: SyncError::Busy(_),
                ..
            })
        ),
        "{first:?}"
    );
    t.always_conflict
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(Ok(report)) = runner.rounds().recv_timeout(Duration::from_millis(100))
            && !report.pushed.is_empty()
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the busy round was never retried"
        );
    }
    assert!(
        server
            .snapshot()
            .1
            .get(&"waits.md".parse().unwrap())
            .is_some()
    );
    drop(runner);
}

#[test]
fn r_3_4_6_a_merge_records_the_losing_values_in_history() {
    // R-3.4.6, R-3.4.12, E13, docs/decisions/2026-11-27-the-sync-merge-records-its-losing-values-in-history.md:
    // regression, the losing values were only in the round's report and were lost with it.
    let (_server, a, b) = pair();
    a.put("Plan.md", "- [ ] Ship @due(2026-11-28) @id(t-ship)\n");
    a.sync();
    b.sync();
    a.put("Plan.md", "- [ ] Ship @due(2026-12-01) @id(t-ship)\n");
    b.put("Plan.md", "- [ ] Ship @due(2026-12-05) @id(t-ship)\n");
    a.sync();
    b.sync();
    let records = b
        .vault
        .history()
        .list(&ChangeFilter {
            path: Some(p("Plan.md")),
            actor: Some(Actor::Device("phone".into())),
            ..ChangeFilter::default()
        })
        .unwrap();
    let note = records
        .iter()
        .find_map(|r| r.merge.as_ref())
        .unwrap_or_else(|| {
            panic!(
                "the merge's record carries its decisions: {records:#?} {:?}",
                b.text("Plan.md")
            )
        });
    let due = note.resolutions.iter().find(|r| r.field == "due").unwrap();
    let both = [due.kept.trim(), due.lost.trim()];
    assert!(
        both.contains(&"@due(2026-12-01)") && both.contains(&"@due(2026-12-05)"),
        "{due:?}"
    );
    // A clean merge records no note.
    a.put("Notes.md", "one\n\ntwo\n");
    a.sync();
    b.sync();
    a.put("Notes.md", "one!\n\ntwo\n");
    b.put("Notes.md", "one\n\ntwo!\n");
    a.sync();
    b.sync();
    let notes = b
        .vault
        .history()
        .list(&ChangeFilter {
            path: Some(p("Notes.md")),
            ..ChangeFilter::default()
        })
        .unwrap();
    assert!(notes.iter().all(|r| r.merge.is_none()), "{notes:?}");
    assert_eq!(b.text("Notes.md").unwrap(), "one!\n\ntwo!\n");
}

#[test]
fn r_3_4_22_a_file_too_large_for_the_server_is_skipped_and_the_rest_syncs() {
    // R-3.4.22, E13, docs/decisions/2026-11-27-a-file-too-large-for-the-server-is-skipped-and-reported.md:
    // regression, the server's 413 for one blob failed every round, so no other edit synced.
    let (server, a, b) = pair();
    a.put("attachments/clip.txt", "small\n");
    a.sync();
    b.sync();
    server.set_max_blob_bytes(Some(64));
    let big = "x".repeat(100);
    a.put("attachments/clip.txt", &big);
    a.put("attachments/new.txt", &big);
    a.put("notes/after.md", "still syncs\n");
    let report = a.sync();
    assert_eq!(
        report.too_large,
        ["attachments/clip.txt", "attachments/new.txt"]
    );
    for path in &report.too_large {
        assert!(report.skipped.contains(path), "{report:?}");
    }
    assert_eq!(a.client.status(), SyncStatus::Synced { rev: report.rev });
    b.sync();
    assert_eq!(b.text("notes/after.md").unwrap(), "still syncs\n");
    // The changed file keeps its base: never pushed as a delete, so B keeps the old version.
    assert_eq!(b.text("attachments/clip.txt").unwrap(), "small\n");
    assert_eq!(b.text("attachments/new.txt"), None);
    assert_eq!(a.text("attachments/clip.txt").unwrap(), big);
    // Later rounds still report it, and still sync the rest.
    a.put("notes/later.md", "later\n");
    let again = a.sync();
    assert_eq!(again.too_large, report.too_large);
    assert_eq!(again.pushed.len(), 1);
    let pending = a
        .client
        .local_changes(&a.client.state().unwrap().bases)
        .unwrap();
    assert!(pending.ops.is_empty(), "{:?}", pending.ops);
}

#[test]
fn r_3_4_25_a_round_of_several_batches_reads_and_asks_about_each_file_once_more() {
    // R-3.4.25: regression, every batch of a round listed the local changes again, reading
    // every file not pushed yet and holding its content, and asked the server about all their
    // blobs, so a first sync of N files read and queried about N * N / 1000 times.
    let (_server, a, _b) = pair();
    let n = 2 * MAX_OPS_PER_PUSH + 1;
    for i in 0..n {
        a.fs.write_atomic(&p(&format!("bulk/{i}.md")), format!("{i}\n").as_bytes())
            .unwrap();
    }
    let t = Hooked::new(a.transport.clone());
    let (fs, _, client) = on_stamped_storage(&a, t.clone());
    let report = client.sync().unwrap();
    assert_eq!(report.pushed.len(), 3);
    // Each file is read to hash it, once more to upload it with its batch, and by the pull that
    // follows its push (twice); never once per batch.
    let mut reads: HashMap<VaultPath, usize> = HashMap::new();
    for path in fs.read_paths.lock().unwrap().iter() {
        if path.as_str().starts_with("bulk/") {
            *reads.entry(path.clone()).or_default() += 1;
        }
    }
    assert_eq!(reads.len(), n);
    assert!(
        reads.values().all(|&r| r <= 4),
        "{:?}",
        reads.values().max()
    );
    assert_eq!(
        t.missing_asked.load(std::sync::atomic::Ordering::SeqCst),
        n,
        "each blob asked about once"
    );
}

#[test]
fn r_3_4_22_a_too_large_file_that_keeps_changing_ends_the_round_as_busy() {
    // R-3.4.22, R-3.4.25: regression, a refusal as too large never used up an attempt, so a
    // file over the server's limit that changed on every pass (an export still being written)
    // was uploaded again and again and the round never ended.
    let (server, a, _b) = pair();
    server.set_max_blob_bytes(Some(64));
    a.put("attachments/clip.txt", &"x".repeat(100));
    let (t, client) = hooked(&a);
    let fs = a.fs.clone();
    let passes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    *t.after_put_blob.lock().unwrap() = Some(Box::new({
        let passes = Arc::clone(&passes);
        move || {
            // Bounded, so the round ends without the fix too, as Synced.
            let n = passes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n < 50 {
                fs.write_atomic(&p("attachments/clip.txt"), "y".repeat(100 + n).as_bytes())
                    .unwrap();
            }
        }
    }));
    let err = client.sync().unwrap_err();
    assert!(matches!(err, SyncError::Busy(_)), "{err:?}");
    let puts = t.blob_puts.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        puts <= 6,
        "{puts} uploads: the first refusal, then the 5 attempts"
    );
}

#[test]
fn r_3_4_22_a_blob_refused_as_too_large_on_a_retried_upload_is_left_out() {
    // R-3.4.22, R-3.4.25: the server answers blobs_missing, and refuses the blob as too large
    // when it is uploaded then: the round ends synced, with the file reported as too large.
    let (server, a, b) = pair();
    let (t, client) = hooked(&a);
    t.hide_missing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    server.set_max_blob_bytes(Some(64));
    a.put("attachments/clip.txt", &"x".repeat(100));
    let report = client.sync().unwrap();
    assert_eq!(report.too_large, ["attachments/clip.txt"]);
    assert_eq!(client.status(), SyncStatus::Synced { rev: report.rev });
    assert_eq!(t.blob_puts.load(std::sync::atomic::Ordering::SeqCst), 1);
    b.sync();
    assert_eq!(b.text("attachments/clip.txt"), None);
}

/// A first sync of `n` files `bulk/0000.md` and on (in listing order), where `edited` is
/// edited during the first blob upload of the round: after the round has listed it, before its
/// batch is read. The round ends synced and the other device has the edit, with no
/// `blobs_missing` pass spent on it; the number of pushes is returned.
fn first_sync_with_a_file_edited_after_the_listing(n: usize, edited: usize) -> usize {
    let (_server, a, b) = pair();
    let name = |i: usize| format!("bulk/{i:04}.md");
    for i in 0..n {
        a.fs.write_atomic(&p(&name(i)), format!("{i}\n").as_bytes())
            .unwrap();
    }
    let (t, client) = hooked(&a);
    let fs = a.fs.clone();
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    *t.after_put_blob.lock().unwrap() = Some(Box::new({
        let done = Arc::clone(&done);
        let path = p(&name(edited));
        move || {
            if !done.swap(true, std::sync::atomic::Ordering::SeqCst) {
                fs.write_atomic(&path, b"edited\n").unwrap();
            }
        }
    }));
    let report = client.sync().unwrap();
    assert!(done.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(client.status(), SyncStatus::Synced { rev: report.rev });
    assert_eq!(
        t.blobs_missing.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "no blobs_missing pass"
    );
    let pending = client
        .local_changes(&client.state().unwrap().bases)
        .unwrap();
    assert!(pending.ops.is_empty(), "{:?}", pending.ops);
    b.sync();
    assert_eq!(b.text(&name(edited)).as_deref(), Some("edited\n"));
    assert_eq!(a.synced_files(), b.synced_files());
    assert_eq!(report.pushed.len(), t.pushes());
    t.pushes()
}

#[test]
fn r_3_4_25_a_file_in_a_later_batch_edited_after_the_listing_is_pushed_as_edited() {
    // R-3.4.25: the round lists its changes once and reads each batch's files when it pushes
    // it. A file of the second batch edited after the listing is left out of that batch (its
    // listed hash no longer matches) and pushed, as edited, after the listing that follows the
    // last batch: the first batch, the rest of the second, then the edit.
    let pushes =
        first_sync_with_a_file_edited_after_the_listing(MAX_OPS_PER_PUSH + 5, MAX_OPS_PER_PUSH + 2);
    assert_eq!(pushes, 3);
}

#[test]
fn r_3_4_25_a_batch_whose_every_file_changed_is_listed_again() {
    // R-3.4.25: every put of the second batch changed after the listing, so the batch is empty
    // once read: nothing is pushed for it, and the listing that follows pushes the edit.
    let pushes =
        first_sync_with_a_file_edited_after_the_listing(MAX_OPS_PER_PUSH + 1, MAX_OPS_PER_PUSH);
    assert_eq!(pushes, 2);
}

#[test]
fn r_3_4_26_a_viewer_s_refused_push_is_read_only_not_access_lost() {
    // R-3.4.26 (assumed 2026-12-21, not confirmed; review question vault-core-sync#2): a
    // viewer's local edit is refused by the server (403) after the round's pull succeeded, so
    // the vault was not removed or unshared: the round fails as read-only, an error status, not
    // access lost; what the pull brought stays, and so does the edit.
    let (_server, a, b) = pair();
    b.transport.set_role(Some(MemberRole::Viewer));
    a.put("from-owner.md", "new\n");
    a.sync();
    b.put("viewer-edit.md", "mine\n");
    assert_eq!(b.client.sync(), Err(SyncError::ReadOnly));
    assert_eq!(
        b.client.status(),
        SyncStatus::Error {
            message: SyncError::ReadOnly.to_string()
        }
    );
    assert_eq!(b.text("from-owner.md").as_deref(), Some("new\n"));
    assert_eq!(b.text("viewer-edit.md").as_deref(), Some("mine\n"));
    assert!(!SyncError::ReadOnly.is_retried());
}

#[test]
fn r_3_3_72_a_round_keeps_the_role_the_server_last_reported() {
    // R-3.3.72: each round stores the caller's role in the local sync state (never in a synced
    // file); a round whose server reports no role keeps the last one, and one that can't reach
    // the server fails as its pull would, changing nothing.
    let server = MemoryServer::new();
    let a = device(&server, "a", true);
    a.client.sync().unwrap();
    assert_eq!(a.client.state().unwrap().role, None);
    a.transport.set_role(Some(MemberRole::Viewer));
    a.client.sync().unwrap();
    assert_eq!(a.client.state().unwrap().role, Some(MemberRole::Viewer));
    a.transport.set_role(None);
    a.client.sync().unwrap();
    assert_eq!(a.client.state().unwrap().role, Some(MemberRole::Viewer));
    a.transport.set_role(Some(MemberRole::Editor));
    a.transport.set_online(false);
    assert!(a.client.sync().is_err());
    assert_eq!(a.client.state().unwrap().role, Some(MemberRole::Viewer));
    a.transport.set_online(true);
    a.client.sync().unwrap();
    assert_eq!(a.client.state().unwrap().role, Some(MemberRole::Editor));
    // The role is in the local state only: nothing the server holds names it.
    let (_, files) = server.snapshot();
    assert!(
        files
            .iter()
            .all(|(path, _)| !path.as_str().starts_with(".allmend/local"))
    );
    let state = String::from_utf8(a.fs.read(&p(STATE_PATH)).unwrap().unwrap()).unwrap();
    assert!(state.contains("\"role\": \"editor\""), "{state}");
}

#[test]
fn r_3_3_111_a_pulled_agent_change_carries_none_of_the_local_caller_s_details() {
    // R-3.3.111: details describe this vault's own caller's writes only. A change another
    // device's agent made arrives by its actor, never with the client and model of whoever is
    // calling here while the pull runs (an MCP `claim_task` pulls first).
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    a.sync();
    let b = device_as(
        &server,
        "phone",
        false,
        crate::vault::default_statuses(),
        "agent:codex",
    );
    b.sync();
    let codex = Actor::Agent("codex".into());
    let mine = crate::history::AgentDetails {
        client: Some("claude-code".into()),
        client_version: Some("2.1.3".into()),
        model: Some("opus".into()),
    };
    let _scope = a.vault.agent_details_scope(Some(mine.clone()));
    b.vault
        .write(&p("x.md"), None, &NewContent::Text("x\n".into()), &codex)
        .unwrap();
    b.vault
        .write(&p("y.md"), None, &NewContent::Text("y\n".into()), &codex)
        .unwrap();
    b.sync();
    a.sync();
    b.vault
        .rename(&p("y.md"), &p("z.md"), &ContentHash::of(b"y\n"), &codex)
        .unwrap();
    b.sync();
    a.sync();
    let pulled: Vec<_> = a
        .vault
        .history()
        .list(&ChangeFilter::default())
        .unwrap()
        .into_iter()
        .filter(|r| r.actor == codex)
        .collect();
    assert_eq!(pulled.len(), 3, "{pulled:?}");
    assert!(pulled.iter().all(|r| r.agent.is_none()), "{pulled:?}");
    // The local caller's own agent writes still carry its details.
    a.vault
        .write(
            &p("own.md"),
            None,
            &NewContent::Text("own\n".into()),
            &Actor::Agent("claude".into()),
        )
        .map(|o| match o {
            WriteOutcome::Written(r) => assert_eq!(r.agent.as_deref(), Some(&mine)),
            other => panic!("{other:?}"),
        })
        .unwrap();
}

/// An [`AsyncTransport`] whose answers really wait: each call runs on another thread, and its
/// future is pending until that thread wakes it, as a browser's `fetch` is. It logs each call's
/// name, when it starts and when its answer is taken.
struct Waiting {
    inner: MemoryTransport,
    log: Arc<std::sync::Mutex<Vec<String>>>,
}

struct Answer<T> {
    slot: Arc<std::sync::Mutex<(Option<T>, Option<std::task::Waker>)>>,
    log: Arc<std::sync::Mutex<Vec<String>>>,
    name: &'static str,
}

impl<T> std::future::Future for Answer<T> {
    type Output = T;
    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<T> {
        let mut slot = self.slot.lock().unwrap();
        if let Some(answer) = slot.0.take() {
            self.log.lock().unwrap().push(format!("{} done", self.name));
            return std::task::Poll::Ready(answer);
        }
        slot.1 = Some(cx.waker().clone());
        std::task::Poll::Pending
    }
}

impl Waiting {
    fn call<'a, T: Send + 'static>(
        &'a self,
        name: &'static str,
        run: impl FnOnce(MemoryTransport) -> Result<T, TransportError> + Send + 'static,
    ) -> TransportFuture<'a, T> {
        type Slot<T> = (Option<Result<T, TransportError>>, Option<std::task::Waker>);
        self.log.lock().unwrap().push(format!("{name} start"));
        let slot: Arc<std::sync::Mutex<Slot<T>>> = Arc::new(std::sync::Mutex::new((None, None)));
        let (inner, filled) = (self.inner.clone(), Arc::clone(&slot));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1));
            let answer = run(inner);
            let mut slot = filled.lock().unwrap();
            slot.0 = Some(answer);
            if let Some(waker) = slot.1.take() {
                waker.wake();
            }
        });
        Box::pin(Answer {
            slot,
            log: Arc::clone(&self.log),
            name,
        })
    }
}

impl AsyncTransport for Waiting {
    fn head(&self) -> TransportFuture<'_, wire::Rev> {
        self.call("head", |t| t.head())
    }
    fn changes(&self, since: wire::Rev, limit: usize) -> TransportFuture<'_, ChangesPage> {
        self.call("changes", move |t| t.changes(since, limit))
    }
    fn manifest(&self, rev: Option<wire::Rev>) -> TransportFuture<'_, (wire::Rev, wire::Manifest)> {
        self.call("manifest", move |t| t.manifest(rev))
    }
    fn get_blob<'a>(&'a self, hash: &'a wire::BlobHash) -> TransportFuture<'a, Vec<u8>> {
        let hash = *hash;
        self.call("get_blob", move |t| t.get_blob(&hash))
    }
    fn missing_blobs<'a>(
        &'a self,
        hashes: &'a [wire::BlobHash],
    ) -> TransportFuture<'a, Vec<wire::BlobHash>> {
        let hashes = hashes.to_vec();
        self.call("missing_blobs", move |t| t.missing_blobs(&hashes))
    }
    fn put_blob<'a>(
        &'a self,
        hash: &'a wire::BlobHash,
        content: &'a [u8],
    ) -> TransportFuture<'a, ()> {
        let (hash, content) = (*hash, content.to_vec());
        self.call("put_blob", move |t| t.put_blob(&hash, &content))
    }
    fn push_by<'a>(
        &'a self,
        ops: &'a [wire::Op],
        change_id: &'a str,
        by: &'a wire::PushedBy,
    ) -> TransportFuture<'a, PushOutcome> {
        let (ops, id, by) = (ops.to_vec(), change_id.to_owned(), by.clone());
        self.call("push", move |t| t.push_by(&ops, &id, &by))
    }
    fn role(&self) -> TransportFuture<'_, Option<MemberRole>> {
        self.call("role", |t| t.role())
    }
}

/// `d`'s vault with a client on a [`Waiting`] transport to `server`, and its call log.
fn waiting(
    server: &MemoryServer,
    d: &Device,
    name: &str,
) -> (SyncClient, Arc<std::sync::Mutex<Vec<String>>>) {
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    let transport = Waiting {
        inner: server.connect(
            format!("user:{name}").parse().unwrap(),
            Some(name.parse().unwrap()),
        ),
        log: Arc::clone(&log),
    };
    let client = SyncClient::new_async(
        d.vault.clone(),
        Arc::new(transport),
        SyncOptions::new(name.parse().unwrap(), format!("{name}'s device")),
    );
    (client, log)
}

#[test]
fn r_3_4_28_a_round_on_a_transport_that_waits_syncs_as_a_blocking_one_does() {
    // docs/proposals/app-sync.md §4.3: one implementation of the round, awaited where the
    // transport waits (the browser's fetch) and run on the thread over a blocking one.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    let (client, log) = waiting(&server, &a, "laptop");
    assert!(client.blocking_transport().is_none());
    assert!(a.client.blocking_transport().is_some());
    let report = block_on(client.sync_async()).unwrap();
    assert_eq!(report.pushed.len(), 1);
    assert_eq!(client.status(), SyncStatus::Synced { rev: report.rev });
    assert_eq!(server.snapshot().1.len(), 6);
    // Every answer was waited for: no call was answered before it started.
    let log = log.lock().unwrap().clone();
    assert!(log.iter().any(|l| l == "push done"), "{log:?}");
    // A blocking device clones what the waiting one pushed, and the two converge both ways.
    let b = device(&server, "phone", false);
    b.sync();
    assert_eq!(b.synced_files(), a.synced_files());
    b.put("b.md", "from the phone\n");
    a.put("a.md", "from the laptop\n");
    b.sync();
    block_on(client.sync_async()).unwrap();
    b.sync();
    assert_eq!(a.synced_files(), b.synced_files());
    assert_eq!(a.text("b.md").unwrap(), "from the phone\n");
    // A confirmed write runs on it too.
    let value: Result<u8, ConfirmError<()>> =
        block_on(client.confirmed_async(&mut || Ok((7, None))));
    assert!(matches!(value, Ok(7)));
}

#[test]
fn r_3_4_26_two_rounds_of_one_client_awaited_together_never_overlap() {
    // Rounds of one client never overlap (R-3.4.26), also when two are awaited at once on one
    // thread, as a browser tab would: the second starts only after the first's last answer.
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    let (client, log) = waiting(&server, &a, "laptop");
    let (one, two) = block_on(futures_util::future::join(
        client.sync_async(),
        client.sync_async(),
    ));
    assert_eq!(one.unwrap().pushed.len(), 1);
    assert_eq!(two.unwrap().pushed, Vec::new());
    let log = log.lock().unwrap().clone();
    // Each round starts by asking the role; the second asks only after the first ended.
    let roles: Vec<usize> = log
        .iter()
        .enumerate()
        .filter(|(_, l)| *l == "role start")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(roles.len(), 2, "{log:?}");
    let first_round = &log[..roles[1]];
    assert!(first_round.iter().any(|l| l == "push done"), "{log:?}");
    assert_eq!(
        first_round.iter().filter(|l| l.ends_with(" start")).count(),
        first_round.iter().filter(|l| l.ends_with(" done")).count(),
        "the second round started while the first waited: {log:?}"
    );
}

#[test]
fn r_3_4_26_a_runner_on_an_async_client_has_no_event_stream_and_syncs_when_asked() {
    let server = MemoryServer::new();
    let a = device(&server, "laptop", true);
    let (client, _log) = waiting(&server, &a, "laptop");
    let runner = SyncRunner::start(Arc::new(client), RunnerOptions::default());
    runner.sync_now();
    let round = runner
        .rounds()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    assert_eq!(round.unwrap().pushed.len(), 1);
}

// R-3.4.34, R-3.12.12 (the product owner, 2026-12-26): a vault is named as its server vault: a
// minimal edit of `name` alone, nothing for the same or an empty name, and nothing for a viewer,
// whom the server would refuse the edit.
#[test]
fn r_3_12_12_a_vault_is_named_as_its_server_vault_except_for_a_viewer() {
    let fs = Arc::new(MemoryFs::new());
    let vault = Vault::init(
        fs.clone(),
        VaultConfig::new("Vault", "UTC"),
        &Actor::System,
        env(41),
    )
    .unwrap();
    let config = |fs: &MemoryFs| {
        String::from_utf8(fs.read(&p(crate::vault::CONFIG_PATH)).unwrap().unwrap()).unwrap()
    };
    let before = config(&fs);
    name_vault(&vault, "Notes").unwrap();
    assert_eq!(vault.config().name, "Notes");
    assert_eq!(
        config(&fs),
        before.replace("name = \"Vault\"", "name = \"Notes\"")
    );
    let named = config(&fs);
    name_vault(&vault, "Notes").unwrap();
    name_vault(&vault, "").unwrap();
    assert_eq!(
        config(&fs),
        named,
        "the same or an empty name writes nothing"
    );

    // As listed: an editor's vault takes the server's name, a viewer's keeps its own.
    name_as_listed(&vault, "Garden").unwrap();
    assert_eq!(vault.config().name, "Garden");
    let viewer = SyncState {
        role: Some(MemberRole::Viewer),
        ..SyncState::default()
    };
    viewer.save(fs.as_ref()).unwrap();
    name_as_listed(&vault, "Shed").unwrap();
    assert_eq!(vault.config().name, "Garden");
}
