// SPDX-License-Identifier: AGPL-3.0-or-later
//! GC and its lease against `SeaweedFS` (E5): crash injection, the retention window, the trash
//! that makes a racing commit safe, and lease exclusivity (R-3.5.9, R-3.5.10).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

mod support;

use futures_util::TryStreamExt;
use jiff::{SignedDuration, Timestamp};
use object_store::ObjectStore;
use support::{assert_no_error_logs, blob, change, change_at, new_vault, path, put, rev, seaweed};
use vault_store::{BlobHash, GcPolicy, Op, Rev, StoreError, VaultStore};

/// GC's clock a little ahead of the store's, so blobs written just now count as older than a
/// zero grace period.
fn soon() -> Timestamp {
    Timestamp::now() + SignedDuration::from_secs(2)
}

const NO_GRACE: GcPolicy = GcPolicy {
    retention: SignedDuration::ZERO,
    grace: SignedDuration::ZERO,
    lease_ttl: SignedDuration::from_secs(60),
};

/// R-3.5.4, R-3.5.9: a crash after the blob uploads and before the log object leaves no
/// revision; GC moves the orphaned blobs to the trash (still readable) and a later run deletes
/// them, while committed content stays.
#[tokio::test(flavor = "multi_thread")]
async fn crash_before_the_log_object_leaves_no_revision_and_gc_removes_the_blobs() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let kept = blob(&vault, "committed").await;
    vault
        .commit(&change(
            1,
            "d",
            vec![Op::Put {
                path: path("a.md"),
                hash: kept,
                base_hash: None,
            }],
        ))
        .await
        .unwrap();

    // The crash: blobs of revision 2 are uploaded, its log object never is.
    let orphan1 = blob(&vault, "orphan one").await;
    let orphan2 = blob(&vault, "orphan two").await;
    assert_eq!(vault.head().await.unwrap(), rev(1));
    let none = vault.changes_since(rev(1), 10).await.unwrap();
    assert!(none.is_empty(), "{none:?}");
    assert!(matches!(
        vault.change(rev(2)).await,
        Err(StoreError::RevNotFound { .. })
    ));

    // Within the grace period nothing is touched: they may belong to a commit in progress.
    let patient = GcPolicy {
        grace: SignedDuration::from_hours(1),
        ..NO_GRACE
    };
    let report = vault
        .run_gc("gc-1", patient, Timestamp::now())
        .await
        .unwrap();
    assert!(report.trashed.is_empty(), "{report:?}");

    let report = vault.run_gc("gc-1", NO_GRACE, soon()).await.unwrap();
    let mut trashed = report.trashed.clone();
    trashed.sort();
    let mut expected = vec![orphan1, orphan2];
    expected.sort();
    assert_eq!(trashed, expected);
    assert!(!vault.has_blob(&orphan1).await.unwrap());
    // Still readable from the trash until purged.
    assert_eq!(vault.get_blob(&orphan1).await.unwrap(), b"orphan one");

    let report = vault.run_gc("gc-1", NO_GRACE, soon()).await.unwrap();
    let mut purged = report.purged.clone();
    purged.sort();
    assert_eq!(purged, expected);
    assert!(matches!(
        vault.get_blob(&orphan1).await,
        Err(StoreError::BlobNotFound { .. })
    ));
    assert_eq!(vault.get_blob(&kept).await.unwrap(), b"committed");
    assert_no_error_logs();
}

/// R-3.5.9: blobs referenced inside the retention window, and the manifest just before it,
/// are kept; content replaced before the window is collected.
#[tokio::test(flavor = "multi_thread")]
async fn retention_window_decides_what_is_reachable() {
    let (_sw, vault, now) = vault_now().await;
    let days = |n: i64| days_before(now, n);
    let v1 = blob(&vault, "v1").await;
    let v2 = blob(&vault, "v2").await;
    let v3 = blob(&vault, "v3").await;
    let other = blob(&vault, "other").await;
    vault
        .commit(&change_at(
            1,
            "d",
            days(10),
            vec![put("a.md", v1, None), put("b.md", other, None)],
        ))
        .await
        .unwrap();
    vault
        .commit(&change_at(2, "d", days(9), vec![put("a.md", v2, Some(v1))]))
        .await
        .unwrap();
    // A snapshot before the window is where the mark starts.
    vault.write_snapshot(rev(2)).await.unwrap();
    vault
        .commit(&change_at(3, "d", days(1), vec![put("a.md", v3, Some(v2))]))
        .await
        .unwrap();
    vault
        .commit(&change_at(
            4,
            "d",
            days(1),
            vec![Op::Delete {
                path: path("b.md"),
                base_hash: other,
            }],
        ))
        .await
        .unwrap();

    // Window of 5 days: the manifest at rev 2 (v2, other) plus what revs 3-4 put (v3).
    let reachable = vault.gc_reachable(days(5)).await.unwrap();
    assert_eq!(reachable.head, rev(4));
    assert_eq!(
        reachable.hashes.iter().copied().collect::<Vec<_>>(),
        sorted(vec![v2, v3, other])
    );

    // A window older than every change keeps everything ever put; a window after every change
    // keeps only the head manifest.
    let all = vault.gc_reachable(days(30)).await.unwrap();
    assert_eq!(all.hashes.len(), 4);
    let head_only = vault.gc_reachable(now).await.unwrap();
    assert_eq!(
        head_only.hashes.iter().copied().collect::<Vec<_>>(),
        vec![v3]
    );

    let policy = GcPolicy {
        retention: SignedDuration::from_hours(24 * 5),
        ..NO_GRACE
    };
    let report = vault.run_gc("gc", policy, now).await.unwrap();
    assert_eq!(report.trashed, vec![v1]);
    assert!(vault.has_blob(&v2).await.unwrap() && vault.has_blob(&other).await.unwrap());
    assert_eq!(
        vault.manifest_at(rev(4)).await.unwrap().get(&path("a.md")),
        Some(v3)
    );
    assert_no_error_logs();
}

/// A new vault on its own `SeaweedFS`, and the time the retention tests count back from. Keep the
/// `SeaweedFS` handle alive for the test.
async fn vault_now() -> (support::Seaweed, VaultStore, Timestamp) {
    let sw = seaweed(true).await;
    let vault = new_vault(&sw.store("").await, "v").await;
    (sw, vault, soon())
}

/// `n` days before `now`.
fn days_before(now: Timestamp, n: i64) -> Timestamp {
    now - SignedDuration::from_hours(24 * n)
}

fn sorted(mut v: Vec<BlobHash>) -> Vec<BlobHash> {
    v.sort();
    v
}

/// R-3.5.9: a commit that starts using an old, unreferenced blob while GC runs (GC marked
/// before the commit and sweeps after it) loses nothing: the blob is served from the trash
/// and the next run restores it.
#[tokio::test(flavor = "multi_thread")]
async fn a_blob_reused_during_gc_is_restored() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let old = blob(&vault, "old content").await;

    let lease = vault
        .acquire_gc_lease("gc", SignedDuration::from_secs(60), soon())
        .await
        .unwrap();
    let stale = vault.gc_reachable(soon()).await.unwrap();
    assert!(!stale.hashes.contains(&old));
    // The racing commit: the blob exists, so the writer does not upload it again.
    vault
        .commit(&change(
            1,
            "d",
            vec![Op::Put {
                path: path("a.md"),
                hash: old,
                base_hash: None,
            }],
        ))
        .await
        .unwrap();
    let report = vault
        .gc_sweep(&lease, &stale, SignedDuration::ZERO, soon())
        .await
        .unwrap();
    assert_eq!(report.trashed, vec![old]);
    vault.release_gc_lease(lease, soon()).await.unwrap();

    assert_eq!(vault.get_blob(&old).await.unwrap(), b"old content");
    let report = vault.run_gc("gc", NO_GRACE, soon()).await.unwrap();
    assert_eq!(report.restored, vec![old]);
    assert!(report.purged.is_empty(), "{report:?}");
    assert!(vault.has_blob(&old).await.unwrap());

    // A trashed blob that was uploaded again meanwhile: the trash copy is just dropped.
    let lease = vault
        .acquire_gc_lease("gc", SignedDuration::from_secs(60), soon())
        .await
        .unwrap();
    let stale = vault.gc_reachable(soon()).await.unwrap();
    let mut no_marks = stale.clone();
    no_marks.hashes.clear();
    vault
        .gc_sweep(&lease, &no_marks, SignedDuration::ZERO, soon())
        .await
        .unwrap();
    vault.put_blob(&old, b"old content".to_vec()).await.unwrap();
    let report = vault
        .gc_sweep(&lease, &stale, SignedDuration::ZERO, soon())
        .await
        .unwrap();
    assert_eq!(report.restored, vec![old]);
    assert_eq!(vault.get_blob(&old).await.unwrap(), b"old content");
    assert_no_error_logs();
}

/// R-3.5.10: of 16 processes taking the lease at once exactly one gets it; it is refused while
/// live, taken over once expired (the old holder then finds it lost), and free at once when
/// released.
#[tokio::test(flavor = "multi_thread")]
async fn gc_lease_is_exclusive() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let t0: Timestamp = Timestamp::now();
    let ttl = SignedDuration::from_secs(60);

    let mut tasks = Vec::new();
    for i in 0..16 {
        let vault = vault.clone();
        tasks.push(tokio::spawn(async move {
            vault.acquire_gc_lease(&format!("gc-{i}"), ttl, t0).await
        }));
    }
    let mut leases = Vec::new();
    for task in tasks {
        match task.await.unwrap() {
            Ok(lease) => leases.push(lease),
            Err(StoreError::LeaseHeld { .. }) => {}
            Err(e) => panic!("{e:?}"),
        }
    }
    assert_eq!(leases.len(), 1);
    let first = leases.pop().unwrap();
    assert_eq!(first.expires(), t0 + ttl);
    vault.check_gc_lease(&first, t0).await.unwrap();

    let err = vault
        .acquire_gc_lease("late", ttl, t0 + SignedDuration::from_secs(30))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, StoreError::LeaseHeld { holder, .. } if holder == first.holder()),
        "{err:?}"
    );
    assert!(matches!(
        vault.run_gc("late", NO_GRACE, t0).await,
        Err(StoreError::LeaseHeld { .. })
    ));

    // Expired: another process takes it over; the first holder has lost it.
    let later = t0 + SignedDuration::from_secs(61);
    let second = vault.acquire_gc_lease("gc-b", ttl, later).await.unwrap();
    assert!(matches!(
        vault.check_gc_lease(&first, t0).await,
        Err(StoreError::LeaseLost)
    ));
    assert!(matches!(
        vault.check_gc_lease(&first, later).await,
        Err(StoreError::LeaseLost)
    ));
    let reachable = vault.gc_reachable(later).await.unwrap();
    assert!(matches!(
        vault
            .gc_sweep(&first, &reachable, SignedDuration::ZERO, t0)
            .await,
        Err(StoreError::LeaseLost)
    ));
    assert!(matches!(
        vault.release_gc_lease(first.clone(), later).await,
        Err(StoreError::LeaseLost)
    ));

    // Released: free at once.
    vault.release_gc_lease(second.clone(), later).await.unwrap();
    let third = vault.acquire_gc_lease("gc-c", ttl, later).await.unwrap();
    assert_eq!(third.holder(), "gc-c");
    // R-3.5.10: the older holders stay lost after the epochs above theirs were deleted, and a
    // stale release does not re-create a deleted epoch.
    for (lease, now) in [(&first, t0), (&second, later)] {
        assert!(matches!(
            vault.check_gc_lease(lease, now).await,
            Err(StoreError::LeaseLost)
        ));
    }
    assert!(matches!(
        vault.release_gc_lease(first, later).await,
        Err(StoreError::LeaseLost)
    ));
    vault.check_gc_lease(&third, later).await.unwrap();
    // Only the newest epochs are kept.
    let leases: Vec<_> = sw
        .raw()
        .list(Some(&object_store::path::Path::from("v/gc/lease")))
        .try_collect()
        .await
        .unwrap();
    assert_eq!(leases.len(), 1, "{leases:?}");
    assert_eq!(Rev::ZERO.next().unwrap(), rev(1));
    assert_no_error_logs();
}

/// R-3.5.10: a sweep notices that its lease expired while it ran, although it was given the
/// time of the run's start.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_stops_when_its_lease_expires_part_way() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let start = Timestamp::now();
    let lease = vault
        .acquire_gc_lease("slow", SignedDuration::from_millis(500), start)
        .await
        .unwrap();
    vault.check_gc_lease(&lease, start).await.unwrap();
    let reachable = vault.gc_reachable(start).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    assert!(matches!(
        vault.check_gc_lease(&lease, start).await,
        Err(StoreError::LeaseLost)
    ));
    assert!(matches!(
        vault
            .gc_sweep(&lease, &reachable, SignedDuration::ZERO, start)
            .await,
        Err(StoreError::LeaseLost)
    ));
    assert_no_error_logs();
}

/// R-3.5.9: once one change is inside the window, all later ones are, also when a later
/// change (and a snapshot at it) is stamped before the window by another process's clock.
#[tokio::test(flavor = "multi_thread")]
async fn the_window_latches_on_its_first_change_whatever_later_clocks_say() {
    let (_sw, vault, now) = vault_now().await;
    let days = |n: i64| days_before(now, n);
    let [v1, v2, v3, v4] = [
        blob(&vault, "v1").await,
        blob(&vault, "v2").await,
        blob(&vault, "v3").await,
        blob(&vault, "v4").await,
    ];
    let changes = [
        change_at(1, "d", days(10), vec![put("a.md", v1, None)]),
        // Inside the window.
        change_at(2, "d", days(1), vec![put("a.md", v2, Some(v1))]),
        // A replica whose clock is behind stamps this one before the window.
        change_at(3, "e", days(10), vec![put("a.md", v3, Some(v2))]),
    ];
    for c in &changes {
        vault.commit(c).await.unwrap();
    }
    vault.write_snapshot(rev(3)).await.unwrap();
    vault
        .commit(&change_at(4, "d", days(1), vec![put("b.md", v4, None)]))
        .await
        .unwrap();

    // The manifest before change 2 (v1) and everything put since.
    let reachable = vault.gc_reachable(days(5)).await.unwrap();
    assert_eq!(reachable.head, rev(4));
    assert_eq!(
        reachable.hashes.iter().copied().collect::<Vec<_>>(),
        sorted(vec![v1, v2, v3, v4])
    );
    assert_no_error_logs();
}

/// R-3.5.9: the latch also holds across several snapshots. A change before the older snapshot
/// is inside the window, and every change between the two snapshots is stamped before it by a
/// replica whose clock is behind: the mark still starts before that early change, so nothing
/// put since is swept (regression: the scan started at the newer snapshot).
#[tokio::test(flavor = "multi_thread")]
async fn the_window_latch_holds_across_several_snapshots() {
    let (_sw, vault, now) = vault_now().await;
    let days = |n: i64| days_before(now, n);
    let mut hashes = Vec::new();
    for n in 1..=7 {
        hashes.push(blob(&vault, &format!("v{n}")).await);
    }
    vault
        .commit(&change_at(
            1,
            "d",
            days(10),
            vec![put("a.md", hashes[0], None)],
        ))
        .await
        .unwrap();
    // Inside the window.
    vault
        .commit(&change_at(
            2,
            "d",
            days(1),
            vec![put("a.md", hashes[1], Some(hashes[0]))],
        ))
        .await
        .unwrap();
    // A replica whose clock is behind stamps changes 3 to 6 before the window.
    for n in 3..=6 {
        let i = usize::try_from(n).unwrap() - 1;
        vault
            .commit(&change_at(
                n,
                "e",
                days(10),
                vec![put("a.md", hashes[i], Some(hashes[i - 1]))],
            ))
            .await
            .unwrap();
        if n == 3 || n == 6 {
            vault.write_snapshot(rev(n)).await.unwrap();
        }
    }
    vault
        .commit(&change_at(
            7,
            "d",
            days(1),
            vec![put("b.md", hashes[6], None)],
        ))
        .await
        .unwrap();

    // The manifest before change 2 (v1) and everything put since.
    let reachable = vault.gc_reachable(days(5)).await.unwrap();
    assert_eq!(reachable.head, rev(7));
    assert_eq!(
        reachable.hashes.iter().copied().collect::<Vec<_>>(),
        sorted(hashes)
    );
    assert_no_error_logs();
}

/// R-3.8.12: purging a deleted vault removes every object of it (blobs, trash, log, snapshots,
/// GC leases, `vault.json`) and nothing of a vault whose id it prefixes; a second purge, or a
/// purge of a vault that was never there, removes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn purge_removes_every_object_of_the_vault_and_only_of_it() {
    let sw = seaweed(true).await;
    let store = sw.store("vaults/").await;
    let vault = new_vault(&store, "v1").await;
    let sibling = new_vault(&store, "v10").await;
    let kept = blob(&sibling, "the sibling's").await;
    sibling
        .commit(&change(1, "d", vec![put("s.md", kept, None)]))
        .await
        .unwrap();
    let a = blob(&vault, "a").await;
    vault
        .commit(&change(1, "d", vec![put("a.md", a, None)]))
        .await
        .unwrap();
    vault.write_snapshot(rev(1)).await.unwrap();
    // An orphan in the trash and a GC lease, as a GC run leaves them.
    blob(&vault, "orphan").await;
    vault.run_gc("gc", NO_GRACE, soon()).await.unwrap();
    let objects = |prefix: &'static str| {
        let raw = sw.raw();
        async move {
            raw.list(Some(&object_store::path::Path::from(prefix)))
                .map_ok(|m| m.location.to_string())
                .try_collect::<Vec<_>>()
                .await
                .unwrap()
        }
    };
    let before = objects("vaults/v1").await;
    assert!(before.iter().any(|k| k.contains("/trash/")), "{before:?}");
    assert!(
        before.iter().any(|k| k.contains("/gc/lease/")),
        "{before:?}"
    );
    assert!(
        before.iter().any(|k| k.contains("/snapshots/")),
        "{before:?}"
    );
    let sibling_before = objects("vaults/v10").await;

    let removed = vault.purge().await.unwrap();
    assert_eq!(removed, u64::try_from(before.len()).unwrap());
    assert_eq!(objects("vaults/v1").await, Vec::<String>::new());
    assert!(matches!(vault.meta().await, Err(StoreError::VaultNotFound)));
    assert_eq!(objects("vaults/v10").await, sibling_before);
    assert_eq!(sibling.get_blob(&kept).await.unwrap(), b"the sibling's");

    assert_eq!(vault.purge().await.unwrap(), 0);
    assert_eq!(
        store
            .vault(support::vault_id("never"))
            .purge()
            .await
            .unwrap(),
        0
    );
    assert_no_error_logs();
}

/// R-3.5.10: a caller that keeps the lease around a sweep of its own (the server counts
/// storage under it) sweeps as `run_gc` does, and nobody else can take the lease meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_sweep_under_a_lease_the_caller_holds() {
    let sw = seaweed(true).await;
    let store = sw.store("").await;
    let vault = new_vault(&store, "v").await;
    let orphan = blob(&vault, "orphan").await;
    let lease = vault
        .acquire_gc_lease("gc", NO_GRACE.lease_ttl, soon())
        .await
        .unwrap();
    let report = vault
        .gc_under_lease(&lease, NO_GRACE, soon())
        .await
        .unwrap();
    assert_eq!(report.trashed, vec![orphan]);
    assert!(matches!(
        vault
            .acquire_gc_lease("other", NO_GRACE.lease_ttl, soon())
            .await,
        Err(StoreError::LeaseHeld { .. })
    ));
    let report = vault
        .gc_under_lease(&lease, NO_GRACE, soon())
        .await
        .unwrap();
    assert_eq!(report.purged, vec![orphan]);
    vault.release_gc_lease(lease, soon()).await.unwrap();
    assert!(vault.run_gc("other", NO_GRACE, soon()).await.is_ok());
    assert_no_error_logs();
}
