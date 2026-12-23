// SPDX-License-Identifier: AGPL-3.0-or-later
//! The vault store against `SeaweedFS` (E5): vaults, blobs, commits and their ordering, the log,
//! manifests and snapshots (`docs/SPEC.md` 3.5).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod support;

use std::collections::BTreeMap;

use jiff::Timestamp;
use object_store::path::Path;
use object_store::{ObjectStoreExt, PutPayload};
use support::{assert_no_error_logs, blob, change, new_vault, path, put, rev, seaweed, vault_id};
use vault_store::{
    BlobHash, ChangeIds, Manifest, Op, Rev, SnapshotOutcome, StoreError, VaultStore,
};

async fn raw_put(sw: &support::Seaweed, key: &str, bytes: &[u8]) {
    sw.raw()
        .put(&Path::from(key), PutPayload::from(bytes.to_vec()))
        .await
        .unwrap();
}

/// R-3.5.1: `vault.json` is written once and read back; a second create is refused; a
/// `vault.json` that names another vault is corruption.
#[tokio::test(flavor = "multi_thread")]
async fn vault_is_created_once() {
    let sw = seaweed(true).await;
    let store = sw.store("vaults/").await;
    let vault = store.vault(vault_id("v1"));
    assert!(matches!(vault.meta().await, Err(StoreError::VaultNotFound)));
    let created: Timestamp = "2026-11-25T10:00:00Z".parse().unwrap();
    let meta = vault.create(created).await.unwrap();
    assert_eq!(meta.format, 1);
    assert_eq!(vault.meta().await.unwrap(), meta);
    assert_eq!(vault.id().as_str(), "v1");
    let err = vault.create(Timestamp::now()).await.unwrap_err();
    assert!(matches!(err, StoreError::VaultExists), "{err:?}");
    assert_eq!(vault.meta().await.unwrap().created, created);
    assert_eq!(vault.head().await.unwrap(), Rev::ZERO);

    // Layout check against the raw bucket.
    let raw = sw
        .raw()
        .get(&Path::from("vaults/v1/vault.json"))
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&raw.bytes().await.unwrap()).unwrap();
    assert_eq!(json["vault_id"], "v1");

    raw_put(
        &sw,
        "vaults/v2/vault.json",
        &serde_json::to_vec(&json).unwrap(),
    )
    .await;
    let err = store.vault(vault_id("v2")).meta().await.unwrap_err();
    assert!(matches!(err, StoreError::Corrupt { .. }), "{err:?}");
    raw_put(
        &sw,
        "vaults/v3/vault.json",
        br#"{"format":2,"vault_id":"v3","created":"2026-11-25T10:00:00Z"}"#,
    )
    .await;
    let err = store.vault(vault_id("v3")).meta().await.unwrap_err();
    assert!(err.to_string().contains("unsupported format 2"), "{err}");
    assert_no_error_logs();
}

/// R-3.5.2: blobs are verified by hash on put and on get; corrupted content is refused.
#[tokio::test(flavor = "multi_thread")]
async fn blob_hashes_are_verified() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let good = BlobHash::of(b"good");

    let err = vault.put_blob(&good, b"bad".to_vec()).await.unwrap_err();
    assert!(
        matches!(err, StoreError::BlobHashMismatch { expected, actual }
            if expected == good && actual == BlobHash::of(b"bad")),
        "{err:?}"
    );
    assert!(!vault.has_blob(&good).await.unwrap());
    assert!(matches!(
        vault.get_blob(&good).await,
        Err(StoreError::BlobNotFound { hash }) if hash == good
    ));

    vault.put_blob(&good, b"good".to_vec()).await.unwrap();
    vault.put_blob(&good, b"good".to_vec()).await.unwrap(); // idempotent
    assert!(vault.has_blob(&good).await.unwrap());
    assert_eq!(vault.get_blob(&good).await.unwrap(), b"good");

    // Content corrupted at rest, behind the store's back.
    raw_put(&sw, &format!("v/blobs/{good}"), b"evil").await;
    let err = vault.get_blob(&good).await.unwrap_err();
    assert!(
        matches!(err, StoreError::BlobHashMismatch { .. }),
        "{err:?}"
    );
    assert!(err.to_string().contains(&good.to_string()));
    assert_no_error_logs();
}

/// R-3.5.3, R-3.5.4, R-3.5.11: what a commit checks before it creates the log object, and a
/// retried commit of the same change.
#[tokio::test(flavor = "multi_thread")]
async fn commit_checks_blobs_parent_and_vault() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;

    // Revision 1 of a vault that was never created.
    let ghost = store.vault(vault_id("ghost"));
    let h = blob(&ghost, "x").await;
    let err = ghost
        .commit(&change(1, "d", vec![put("a.md", h, None)]))
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::VaultNotFound), "{err:?}");

    let vault = new_vault(&store, "v").await;
    let missing = BlobHash::of(b"never uploaded");
    let a = blob(&vault, "a1").await;

    // A blob that is not in the store: nothing is written.
    let err = vault
        .commit(&change(
            1,
            "d",
            vec![put("a.md", a, None), put("b.md", missing, None)],
        ))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, StoreError::MissingBlobs { hashes } if hashes == &vec![missing]),
        "{err:?}"
    );
    assert_eq!(
        vault.missing_blobs(&[a, missing]).await.unwrap(),
        vec![missing]
    );
    assert_eq!(vault.head().await.unwrap(), Rev::ZERO);

    // A malformed change.
    let mut bad = change(1, "d", vec![put("a.md", a, None)]);
    bad.parent = rev(1);
    assert!(matches!(
        vault.commit(&bad).await,
        Err(StoreError::InvalidChange(_))
    ));

    let first = change(1, "d", vec![put("a.md", a, None)]);
    vault.commit(&first).await.unwrap();
    // A retry of the same commit (its response was lost) succeeds and changes nothing.
    vault.commit(&first).await.unwrap();
    assert_eq!(vault.head().await.unwrap(), rev(1));
    assert_eq!(vault.change(rev(1)).await.unwrap(), first);

    // A revision whose parent does not exist would leave a gap.
    let err = vault
        .commit(&change(3, "d", vec![put("c.md", a, None)]))
        .await
        .unwrap_err();
    assert!(
        matches!(err, StoreError::ParentMissing { rev: r } if r == rev(3)),
        "{err:?}"
    );
    assert!(matches!(
        vault.change(rev(3)).await,
        Err(StoreError::RevNotFound { .. })
    ));

    // The log object is the documented JSON at the 12-digit key.
    let raw = sw
        .raw()
        .get(&Path::from("v/log/000000000001.json"))
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&raw.bytes().await.unwrap()).unwrap();
    assert_eq!(json["format"], 1);
    assert_eq!(json["rev"], 1);
    assert_eq!(json["parent"], 0);
    assert_eq!(json["ops"][0]["op"], "put");
    assert_no_error_logs();
}

/// R-3.5.3: 16 writers race for the same revision; exactly one wins, every other gets
/// `Conflict`, and the log holds the winner's change.
#[tokio::test(flavor = "multi_thread")]
async fn racing_commits_have_exactly_one_winner() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let base = blob(&vault, "base").await;
    vault
        .commit(&change(1, "d", vec![put("a.md", base, None)]))
        .await
        .unwrap();

    for round in 0..3u64 {
        let target = 2 + round;
        let mut tasks = Vec::new();
        for i in 0..16 {
            let vault = vault.clone();
            tasks.push(tokio::spawn(async move {
                let h = blob(&vault, &format!("r{round}-w{i}")).await;
                let c = change(
                    target,
                    &format!("dev-{i}"),
                    vec![put(&format!("w{i}.md"), h, None)],
                );
                (c.clone(), vault.commit(&c).await)
            }));
        }
        let mut winners = Vec::new();
        for task in tasks {
            let (c, result) = task.await.unwrap();
            match result {
                Ok(()) => winners.push(c),
                Err(e) => assert!(e.is_conflict(), "{e:?}"),
            }
        }
        assert_eq!(winners.len(), 1, "round {round}");
        assert_eq!(vault.change(rev(target)).await.unwrap(), winners[0]);
    }
    assert_eq!(vault.head().await.unwrap(), rev(4));
    assert_no_error_logs();
}

/// R-3.5.3, R-3.5.4: N writers each commit K changes, retrying on conflict as `allmend-server` does
/// (re-read the head, re-check, retry at the next revision). The log is gap-free and every
/// acknowledged change is in it exactly once.
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_writers_with_retry_leave_a_gap_free_log() {
    const WRITERS: usize = 8;
    const CHANGES: usize = 8;
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;

    let mut tasks = Vec::new();
    for w in 0..WRITERS {
        let vault = vault.clone();
        tasks.push(tokio::spawn(async move {
            let mut acked = Vec::new();
            for k in 0..CHANGES {
                let h = blob(&vault, &format!("w{w}-c{k}")).await;
                let file = format!("w{w}/c{k}.md");
                loop {
                    let head = vault.head().await.unwrap();
                    let n = head.next().unwrap().get();
                    let c = change(n, &format!("dev-{w}"), vec![put(&file, h, None)]);
                    match vault.commit(&c).await {
                        Ok(()) => {
                            acked.push(file.clone());
                            break;
                        }
                        Err(e) if e.is_conflict() => {}
                        Err(e) => panic!("{e:?}"),
                    }
                }
            }
            acked
        }));
    }
    let mut acked = Vec::new();
    for task in tasks {
        acked.extend(task.await.unwrap());
    }
    let total = WRITERS * CHANGES;
    assert_eq!(acked.len(), total);

    let head = vault.head().await.unwrap();
    assert_eq!(head.get(), total as u64);
    let log = vault.changes_since(Rev::ZERO, usize::MAX).await.unwrap();
    assert_eq!(log.len(), total);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (i, c) in log.iter().enumerate() {
        assert_eq!(c.rev.get(), i as u64 + 1, "gap-free and in order");
        for op in &c.ops {
            if let Op::Put { path, .. } = op {
                *seen.entry(path.to_string()).or_default() += 1;
            }
        }
    }
    for file in &acked {
        assert_eq!(seen.get(file), Some(&1), "{file} exactly once");
    }
    assert_eq!(vault.manifest_at(head).await.unwrap().len(), total);
    assert_no_error_logs();
}

/// R-3.5.5: `changes_since` lists after a revision with a limit; the head is found by
/// listing; stray keys and gaps in the log are reported as corruption.
#[tokio::test(flavor = "multi_thread")]
async fn log_listing_and_corruption() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let mut prev = None;
    for n in 1..=12u64 {
        let h2 = blob(&vault, &format!("x{n}")).await;
        vault
            .commit(&change(n, "d", vec![put("a.md", h2, prev)]))
            .await
            .unwrap();
        prev = Some(h2);
    }
    assert_eq!(vault.head().await.unwrap(), rev(12));
    let page: Vec<u64> = vault
        .changes_since(rev(9), 2)
        .await
        .unwrap()
        .iter()
        .map(|c| c.rev.get())
        .collect();
    assert_eq!(page, [10, 11]);
    let none = vault.changes_since(rev(12), 10).await.unwrap();
    assert!(none.is_empty(), "{none:?}");

    // A gap: revision 14 without 13, written behind the store's back.
    let c14 = serde_json::json!({
        "format": 1, "rev": 14, "parent": 13, "actor": "user:x", "device": null,
        "timestamp": "2026-11-25T10:00:00Z",
        "ops": [{"op": "delete", "path": "a.md", "base_hash": prev.unwrap().to_string()}],
    });
    raw_put(
        &sw,
        "v/log/000000000014.json",
        &serde_json::to_vec(&c14).unwrap(),
    )
    .await;
    let err = vault.changes_since(rev(11), 10).await.unwrap_err();
    assert!(err.to_string().contains("gap in the log after 12"), "{err}");

    // A stray key in log/.
    raw_put(&sw, "v/log/notes.txt", b"x").await;
    let err = vault.head().await.unwrap_err();
    assert!(matches!(err, StoreError::Corrupt { .. }), "{err:?}");

    // A log object that holds another revision, and one of an unknown format.
    let other = store.vault(vault_id("w"));
    other.create(Timestamp::now()).await.unwrap();
    raw_put(
        &sw,
        "w/log/000000000002.json",
        &serde_json::to_vec(&c14).unwrap(),
    )
    .await;
    let err = other.change(rev(2)).await.unwrap_err();
    assert!(err.to_string().contains("holds another revision"), "{err}");
    let mut future = c14.clone();
    future["format"] = 2.into();
    raw_put(
        &sw,
        "w/log/000000000003.json",
        &serde_json::to_vec(&future).unwrap(),
    )
    .await;
    assert!(
        other
            .change(rev(3))
            .await
            .unwrap_err()
            .to_string()
            .contains("unsupported format")
    );
    raw_put(&sw, "w/log/000000000004.json", b"{not json").await;
    assert!(matches!(
        other.change(rev(4)).await,
        Err(StoreError::Corrupt { .. })
    ));
    let mut bad_parent = c14.clone();
    bad_parent["rev"] = 5.into();
    raw_put(
        &sw,
        "w/log/000000000005.json",
        &serde_json::to_vec(&bad_parent).unwrap(),
    )
    .await;
    assert!(matches!(
        other.change(rev(5)).await,
        Err(StoreError::Corrupt { .. })
    ));
    assert_no_error_logs();
}

/// A small deterministic generator, so the history below is varied but repeatable.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// Commits `count` random puts, renames and deletes over a few files; returns the model
/// manifest after each revision (index = revision).
async fn random_history(vault: &VaultStore, count: u64) -> Vec<Manifest> {
    let mut rng = Lcg(7);
    let mut model = Manifest::new();
    let mut history = vec![model.clone()];
    let files = ["a.md", "b.md", "c/d.md", "c/e.md", "f.md"];
    for n in 1..=count {
        let file = path(files[usize::try_from(rng.next(5)).unwrap()]);
        let current = model.get(&file);
        let op = match (current, rng.next(4)) {
            (Some(base), 0) => Op::Delete {
                path: file,
                base_hash: base,
            },
            (Some(base), 1) => {
                let to = path(files[usize::try_from(rng.next(5)).unwrap()]);
                if model.get(&to).is_none() {
                    Op::Rename {
                        from: file,
                        to,
                        base_hash: base,
                    }
                } else {
                    Op::Delete {
                        path: file,
                        base_hash: base,
                    }
                }
            }
            (base, _) => {
                let h = blob(vault, &format!("content {n}")).await;
                Op::Put {
                    path: file,
                    hash: h,
                    base_hash: base,
                }
            }
        };
        let ops = vec![op];
        model.apply(&ops).unwrap();
        vault.commit(&change(n, "d", ops)).await.unwrap();
        history.push(model.clone());
    }
    history
}

/// R-3.5.6, R-3.5.7: the manifest from the latest snapshot plus the log equals replaying the
/// log from revision 0 (and the model); snapshots are create-only.
#[tokio::test(flavor = "multi_thread")]
async fn manifest_from_snapshots_equals_replay_from_zero() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let history = random_history(&vault, 130).await;

    // Before any snapshot: replay from zero.
    let checkpoints = [0u64, 1, 49, 50, 51, 99, 100, 101, 129, 130];
    let mut from_zero = Vec::new();
    for n in checkpoints {
        let m = vault.manifest_at(rev(n)).await.unwrap();
        assert_eq!(m, history[usize::try_from(n).unwrap()], "rev {n} from zero");
        from_zero.push(m);
    }

    assert_eq!(
        vault.write_snapshot(rev(50)).await.unwrap(),
        SnapshotOutcome::Created
    );
    assert_eq!(
        vault.write_snapshot(rev(100)).await.unwrap(),
        SnapshotOutcome::Created
    );
    assert_eq!(
        vault.write_snapshot(rev(100)).await.unwrap(),
        SnapshotOutcome::AlreadyExisted
    );
    assert_eq!(
        vault.snapshot_revs().await.unwrap(),
        vec![rev(50), rev(100)]
    );
    assert_eq!(
        vault.snapshot(rev(100)).await.unwrap().manifest,
        history[100]
    );
    assert_eq!(vault.head().await.unwrap(), rev(130));

    for (n, expected) in checkpoints.into_iter().zip(&from_zero) {
        assert_eq!(
            &vault.manifest_at(rev(n)).await.unwrap(),
            expected,
            "rev {n} from snapshot"
        );
    }

    // Above the head, and revision 0.
    assert!(matches!(
        vault.manifest_at(rev(131)).await,
        Err(StoreError::RevNotFound { .. })
    ));
    assert!(matches!(
        vault.write_snapshot(rev(131)).await,
        Err(StoreError::RevNotFound { .. })
    ));
    assert!(matches!(
        vault.write_snapshot(Rev::ZERO).await,
        Err(StoreError::RevNotFound { .. })
    ));
    assert!(matches!(
        vault.snapshot(rev(7)).await,
        Err(StoreError::RevNotFound { .. })
    ));

    // A different snapshot already at a revision is corruption, not success.
    let mut wrong = vault.snapshot(rev(100)).await.unwrap();
    wrong.rev = rev(120);
    raw_put(
        &sw,
        "v/snapshots/000000000120.json",
        &serde_json::to_vec(&wrong).unwrap(),
    )
    .await;
    let err = vault.write_snapshot(rev(120)).await.unwrap_err();
    assert!(err.to_string().contains("differs from the log"), "{err}");
    raw_put(
        &sw,
        "v/snapshots/000000000121.json",
        &serde_json::to_vec(&wrong).unwrap(),
    )
    .await;
    assert!(
        vault
            .snapshot(rev(121))
            .await
            .unwrap_err()
            .to_string()
            .contains("holds another revision")
    );
    // R-3.5.6, R-3.5.7: a snapshot with the right revision and timestamp but a wrong manifest
    // is checked against the log, not against itself.
    let mut forged = vault.snapshot(rev(100)).await.unwrap();
    let truth = vault.change(rev(110)).await.unwrap();
    forged.rev = rev(110);
    forged.timestamp = truth.timestamp;
    raw_put(
        &sw,
        "v/snapshots/000000000110.json",
        &serde_json::to_vec(&forged).unwrap(),
    )
    .await;
    assert_ne!(
        forged.manifest, history[110],
        "the forged manifest must be wrong"
    );
    let err = vault.write_snapshot(rev(110)).await.unwrap_err();
    assert!(err.to_string().contains("differs from the log"), "{err}");
    assert_no_error_logs();
}

/// R-3.5.6: a logged change that does not apply to the manifest before it is corruption.
#[tokio::test(flavor = "multi_thread")]
async fn replay_reports_a_change_that_does_not_apply() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let h = blob(&vault, "x").await;
    vault
        .commit(&change(1, "d", vec![put("a.md", h, None)]))
        .await
        .unwrap();
    // Revision 2 creates a.md again as if it were new: the caller skipped the CAS check.
    vault
        .commit(&change(2, "d", vec![put("a.md", h, None)]))
        .await
        .unwrap();
    let err = vault.manifest_at(rev(2)).await.unwrap_err();
    assert!(matches!(err, StoreError::Corrupt { .. }), "{err:?}");
    assert!(err.to_string().contains("conflict"), "{err}");
    assert_no_error_logs();
}

/// R-3.6.177, R-3.5.3: a live session's write keeps its co-authors and session in its log
/// object, read back by revision and in a page of the log; R-3.4.20, R-3.9.14: a change without
/// them writes neither field, so older readers see the log object they know.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_s_coauthors_and_session_are_kept_in_the_log() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let h = blob(&vault, "x").await;
    let plain = change(1, "d", vec![put("a.md", h, None)]);
    vault.commit(&plain).await.unwrap();
    let mut live = change(2, "d", vec![put("b.md", h, None)]);
    live.coauthors = vec!["user:sam".parse().unwrap(), "user:bo".parse().unwrap()];
    live.session = Some("s-1".into());
    vault.commit(&live).await.unwrap();
    assert_eq!(vault.change(rev(2)).await.unwrap(), live);
    assert_eq!(
        vault.changes_since(Rev::ZERO, 10).await.unwrap(),
        vec![plain.clone(), live]
    );
    let raw = sw
        .raw()
        .get(&Path::from("v/log/000000000001.json"))
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(
        !text.contains("coauthors") && !text.contains("session"),
        "{text}"
    );
    assert_no_error_logs();
}

/// R-3.9.13, R-3.5.7: a snapshot carries the client change ids of the changes up to it, carried
/// forward from the snapshot before it, so the manifest and ids at a revision need no more of
/// the log than the manifest does. A snapshot written without ids still counts, and its ids
/// start at its own revision; ids that don't fit their snapshot are corruption.
#[tokio::test(flavor = "multi_thread")]
async fn snapshots_carry_the_client_change_ids() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    for n in 1..=6 {
        let h = blob(&vault, &format!("n{n}")).await;
        let mut c = change(n, "d", vec![put(&format!("n{n}.md"), h, None)]);
        c.client_change_id = (n % 2 == 1).then(|| format!("c:{n}"));
        vault.commit(&c).await.unwrap();
    }
    let ids = |after: u64, revs: &[u64]| ChangeIds {
        after: Rev::new(after).unwrap(),
        ids: revs.iter().map(|n| (rev(*n), format!("c:{n}"))).collect(),
    };
    assert_eq!(
        vault.write_snapshot(rev(2)).await.unwrap(),
        SnapshotOutcome::Created
    );
    assert_eq!(
        vault.snapshot(rev(2)).await.unwrap().ids,
        Some(ids(0, &[1]))
    );
    vault.write_snapshot(rev(4)).await.unwrap();
    assert_eq!(
        vault.snapshot(rev(4)).await.unwrap().ids,
        Some(ids(0, &[1, 3]))
    );
    let (manifest, at6) = vault.manifest_and_ids_at(rev(6)).await.unwrap();
    assert_eq!(manifest, vault.manifest_at(rev(6)).await.unwrap());
    assert_eq!(at6, ids(0, &[1, 3, 5]));

    // A snapshot from before ids were recorded: they are complete from its revision on.
    let mut old = vault.snapshot(rev(4)).await.unwrap();
    old.ids = None;
    let bytes = serde_json::to_vec(&old).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("\"ids\""));
    raw_put(&sw, "v/snapshots/000000000004.json", &bytes).await;
    assert_eq!(
        vault.manifest_and_ids_at(rev(6)).await.unwrap().1,
        ids(4, &[5])
    );
    assert_eq!(
        vault.write_snapshot(rev(4)).await.unwrap(),
        SnapshotOutcome::AlreadyExisted
    );
    vault.write_snapshot(rev(6)).await.unwrap();
    assert_eq!(
        vault.snapshot(rev(6)).await.unwrap().ids,
        Some(ids(4, &[5]))
    );

    // Ids past the snapshot's revision are corruption.
    old.ids = Some(ids(0, &[1, 5]));
    raw_put(
        &sw,
        "v/snapshots/000000000004.json",
        &serde_json::to_vec(&old).unwrap(),
    )
    .await;
    let err = vault.snapshot(rev(4)).await.unwrap_err();
    assert!(err.to_string().contains("ids outside"), "{err}");
    assert_no_error_logs();
}
