// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native tests of the storage bridge. Each names the `docs/SPEC.md` rule it pins. A plain map
//! stands in for the browser storage and drives [`Flush`](crate::mirror::Flush) the way the
//! JavaScript bindings do.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use std::collections::BTreeMap;
use std::sync::Arc;

use jiff::Timestamp;
use proptest::prelude::*;
use test_support::json_fields;
use vault_core::history::Actor;
use vault_core::ids::SeededIdGen;
use vault_core::paths::VaultPath;
use vault_core::session::Session;
use vault_core::session::api::{HistoryFilter, Op, TaskAddress};
use vault_core::vault::{ContentHash, Fs, ManualClock, VaultConfig, VaultEnv};

use crate::mirror::{Known, Listed, MirrorFs, Pending, RefreshPlan, Verdict};

pub(crate) type Storage = BTreeMap<VaultPath, Vec<u8>>;

fn vp(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

/// Writes one change to `storage` the way the JavaScript adapters do (storage.ts): a rename
/// fails when the target exists or the source is missing, a removal fails when the file is
/// missing.
fn perform(storage: &mut Storage, change: Pending) -> Result<(), String> {
    match change {
        Pending::Write { path, data } => {
            storage.insert(path, data);
        }
        Pending::Append { path, data } => storage.entry(path).or_default().extend(data),
        Pending::Rename { from, to } => {
            if storage.contains_key(&to) {
                return Err(format!("{to} already exists"));
            }
            let d = storage
                .remove(&from)
                .ok_or(format!("{from} does not exist"))?;
            storage.insert(to, d);
        }
        Pending::Remove { path } => {
            storage
                .remove(&path)
                .ok_or(format!("{path} does not exist"))?;
        }
        // A map of files holds no folders; `r_3_10_15_*` drive folders into a `MemoryFs`.
        Pending::CreateFolder { .. } | Pending::RemoveFolder { .. } => {}
    }
    Ok(())
}

/// Flushes `mirror` into `storage` as the bindings do (`flush_locked`): on a failed step the
/// rest is put back; follow-ups and conflicts are taken in either way. Returns the conflicts
/// and whether a step failed.
fn try_drive(mirror: &MirrorFs, storage: &mut Storage) -> (Vec<VaultPath>, Result<(), String>) {
    let mut flush = mirror.begin_flush();
    let mut result = Ok(());
    while let Some(step) = flush.next_step() {
        let now = step.check.as_ref().and_then(|p| storage.get(p).cloned());
        let target = step
            .check_target
            .as_ref()
            .and_then(|t| storage.get(t).cloned());
        match flush
            .check(mirror, now.as_deref(), target.as_deref())
            .unwrap()
        {
            Verdict::Write => {}
            Verdict::Conflict | Verdict::Skip => continue,
        }
        if let Err(e) = perform(storage, step.change) {
            result = Err(e);
            break;
        }
        flush.done(mirror);
    }
    for p in flush.follow_ups() {
        mirror.adopt(p, storage.get(p).map(Vec::as_slice)).unwrap();
    }
    let conflicts = flush
        .conflicts()
        .iter()
        .chain(flush.follow_ups())
        .cloned()
        .collect();
    if result.is_err() {
        mirror.requeue(flush);
    }
    (conflicts, result)
}

/// [`try_drive`] that must not fail; returns the conflicts.
pub(crate) fn drive(mirror: &MirrorFs, storage: &mut Storage) -> Vec<VaultPath> {
    let (conflicts, result) = try_drive(mirror, storage);
    result.unwrap();
    conflicts
}

fn mirror_of(storage: &Storage) -> MirrorFs {
    MirrorFs::load(storage.iter().map(|(p, d)| (p.clone(), d.clone())), []).unwrap()
}

fn contents(m: &MirrorFs, paths: &[VaultPath]) -> Storage {
    paths
        .iter()
        .filter_map(|p| Some((p.clone(), m.read(p).unwrap()?)))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// R-3.12.1 mirror, R-3.12.2 flush

#[test]
fn the_mirror_journals_every_change() {
    // R-3.12.1
    let m = mirror_of(&BTreeMap::from([
        (vp("a.md"), b"a".to_vec()),
        (vp(".allmend/local/x"), b"x".to_vec()),
    ]));
    assert!(!m.has_pending());
    assert_eq!(
        m.read(&vp(".allmend/local/x")).unwrap(),
        Some(b"x".to_vec())
    );
    assert_eq!(m.list().unwrap().files, [vp("a.md")]);
    m.write_atomic(&vp("b.md"), b"b").unwrap();
    m.append(&vp(".allmend/local/log"), b"1").unwrap();
    m.rename(&vp("b.md"), &vp("c.md")).unwrap();
    m.remove(&vp("c.md")).unwrap();
    let h = ContentHash::of(b"a");
    assert!(matches!(
        m.swap(&vp("a.md"), Some(&h), Some(b"a2")).unwrap(),
        vault_core::vault::SwapOutcome::Swapped { .. }
    ));
    assert!(matches!(
        m.swap(&vp("a.md"), Some(&h), Some(b"a3")).unwrap(),
        vault_core::vault::SwapOutcome::Mismatch { .. }
    ));
    m.swap(&vp("a.md"), Some(&ContentHash::of(b"a2")), None)
        .unwrap();
    m.swap(&vp("zz.md"), None, None).unwrap();
    assert_eq!(
        m.read_from(&vp(".allmend/local/log"), 0).unwrap(),
        Some(b"1".to_vec())
    );
    let mut count = 0;
    m.with_lock(&mut || {
        count += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(count, 1);
    let steps: Vec<Pending> = {
        let mut f = m.begin_flush();
        let mut v = Vec::new();
        while let Some(s) = f.next_step() {
            v.push(s.change);
            f.done(&m);
        }
        v
    };
    assert_eq!(
        steps,
        [
            Pending::Write {
                path: vp("b.md"),
                data: b"b".to_vec()
            },
            Pending::Append {
                path: vp(".allmend/local/log"),
                data: b"1".to_vec()
            },
            Pending::Rename {
                from: vp("b.md"),
                to: vp("c.md")
            },
            Pending::Remove { path: vp("c.md") },
            Pending::Write {
                path: vp("a.md"),
                data: b"a2".to_vec()
            },
            Pending::Remove { path: vp("a.md") },
        ]
    );
    assert!(!m.has_pending());
}

#[test]
fn flush_writes_in_order_and_checks_only_notes() {
    // R-3.12.2
    let mut storage = BTreeMap::from([(vp("a.md"), b"a".to_vec())]);
    let m = mirror_of(&storage);
    m.write_atomic(&vp("a.md"), b"a2").unwrap();
    m.write_atomic(&vp("new.md"), b"n").unwrap();
    m.append(&vp(".allmend/local/history/log.jsonl"), b"l1\n")
        .unwrap();
    m.rename(&vp("new.md"), &vp("moved.md")).unwrap();
    assert_eq!(drive(&m, &mut storage), Vec::<VaultPath>::new());
    assert_eq!(
        storage,
        BTreeMap::from([
            (vp(".allmend/local/history/log.jsonl"), b"l1\n".to_vec()),
            (vp("a.md"), b"a2".to_vec()),
            (vp("moved.md"), b"n".to_vec()),
        ])
    );
    // A second flush starts from what the first one wrote.
    m.write_atomic(&vp("a.md"), b"a3").unwrap();
    assert_eq!(drive(&m, &mut storage).len(), 0);
    assert_eq!(storage[&vp("a.md")], b"a3");
    assert_eq!(m.stored(&vp("new.md")), Some(None));
    assert_eq!(m.stored(&vp("moved.md")), Some(Some(ContentHash::of(b"n"))));
    let local = Pending::Append {
        path: vp(".allmend/local/a"),
        data: vec![],
    };
    assert_eq!(local.checked_path(), None);
    assert_eq!(
        Pending::Write {
            path: vp(".allmend/local/a"),
            data: vec![]
        }
        .checked_path(),
        None
    );
}

#[test]
fn flush_never_overwrites_a_note_changed_outside_the_tab() {
    // R-3.12.2
    let mut storage = BTreeMap::from([(vp("a.md"), b"a".to_vec()), (vp("b.md"), b"b".to_vec())]);
    let m = mirror_of(&storage);
    m.write_atomic(&vp("a.md"), b"mine").unwrap();
    m.rename(&vp("a.md"), &vp("c.md")).unwrap();
    m.write_atomic(&vp("b.md"), b"b2").unwrap();
    m.write_atomic(&vp("new.md"), b"mine too").unwrap();
    // Another program changed a.md and created new.md meanwhile.
    storage.insert(vp("a.md"), b"theirs".to_vec());
    storage.insert(vp("new.md"), b"theirs too".to_vec());
    let conflicts = drive(&m, &mut storage);
    // c.md, the target of the rename that was not written, follows the storage too.
    assert_eq!(conflicts, [vp("a.md"), vp("new.md"), vp("c.md")]);
    assert_eq!(m.read(&vp("c.md")).unwrap(), None);
    assert_eq!(storage[&vp("a.md")], b"theirs");
    assert_eq!(storage[&vp("new.md")], b"theirs too");
    assert!(
        !storage.contains_key(&vp("c.md")),
        "the rename of a conflicted note is skipped"
    );
    assert_eq!(storage[&vp("b.md")], b"b2");
    // The mirror took the stored versions.
    assert_eq!(m.read(&vp("a.md")).unwrap(), Some(b"theirs".to_vec()));
    assert_eq!(m.read(&vp("new.md")).unwrap(), Some(b"theirs too".to_vec()));
    // A note removed outside the tab is a conflict too, and the mirror drops it.
    let m2 = mirror_of(&storage);
    m2.write_atomic(&vp("b.md"), b"b3").unwrap();
    storage.remove(&vp("b.md"));
    assert_eq!(drive(&m2, &mut storage), [vp("b.md")]);
    assert_eq!(m2.read(&vp("b.md")).unwrap(), None);
    assert!(!storage.contains_key(&vp("b.md")));
}

#[test]
fn observe_adopts_only_real_changes() {
    // R-3.12.3
    let m = mirror_of(&BTreeMap::from([(vp("a.md"), b"a".to_vec())]));
    assert!(!m.observe(&vp("a.md"), Some(b"a")).unwrap());
    assert!(m.observe(&vp("a.md"), Some(b"b")).unwrap());
    assert_eq!(m.read(&vp("a.md")).unwrap(), Some(b"b".to_vec()));
    assert!(m.observe(&vp("x.md"), Some(b"x")).unwrap());
    assert_eq!(m.stored_paths(), [vp("a.md"), vp("x.md")]);
    assert!(m.observe(&vp("a.md"), None).unwrap());
    assert!(!m.observe(&vp("a.md"), None).unwrap());
    assert_eq!(m.stored_paths(), [vp("x.md")]);
    assert!(!m.has_pending(), "adopting never journals");
}

fn arb_path() -> impl Strategy<Value = VaultPath> {
    prop::sample::select(vec!["a.md", "b.md", "c.md", "d/e.md", ".allmend/local/log"]).prop_map(vp)
}

#[derive(Debug, Clone)]
enum FsOp {
    Write(VaultPath, Vec<u8>),
    Append(VaultPath, Vec<u8>),
    Rename(VaultPath, VaultPath),
    Remove(VaultPath),
}

fn arb_op() -> impl Strategy<Value = FsOp> {
    let data = prop::collection::vec(any::<u8>(), 0..4);
    prop_oneof![
        (arb_path(), data.clone()).prop_map(|(p, d)| FsOp::Write(p, d)),
        (arb_path(), data).prop_map(|(p, d)| FsOp::Append(p, d)),
        (arb_path(), arb_path()).prop_map(|(a, b)| FsOp::Rename(a, b)),
        arb_path().prop_map(FsOp::Remove),
    ]
}

fn run(m: &MirrorFs, op: &FsOp) {
    let _ = match op {
        FsOp::Write(p, d) => m.write_atomic(p, d),
        FsOp::Append(p, d) => m.append(p, d),
        FsOp::Rename(a, b) => m.rename(a, b),
        FsOp::Remove(p) => m.remove(p),
    };
}

/// Storage with a.md and b.md, and a mirror of it after `ops`.
fn two_notes_after(ops: &[FsOp]) -> (Storage, MirrorFs) {
    let storage: Storage =
        BTreeMap::from([(vp("a.md"), b"a".to_vec()), (vp("b.md"), b"b".to_vec())]);
    let m = mirror_of(&storage);
    for op in ops {
        run(&m, op);
    }
    (storage, m)
}

const ALL: [&str; 5] = ["a.md", "b.md", "c.md", "d/e.md", ".allmend/local/log"];

proptest! {
    /// R-3.12.2: with nothing changed outside the tab, a flush makes the storage equal the
    /// mirror, whatever the changes and however they are split across flushes.
    #[test]
    fn flushed_storage_equals_the_mirror(
        ops in prop::collection::vec(arb_op(), 0..12),
        split in 0usize..12,
    ) {
        let mut storage: Storage = BTreeMap::from([(vp("a.md"), b"a".to_vec())]);
        let m = mirror_of(&storage);
        for (i, op) in ops.iter().enumerate() {
            if i == split {
                prop_assert_eq!(drive(&m, &mut storage).len(), 0);
            }
            run(&m, op);
        }
        prop_assert_eq!(drive(&m, &mut storage).len(), 0);
        let paths: Vec<VaultPath> = ALL.map(vp).to_vec();
        prop_assert_eq!(contents(&m, &paths), storage);
    }

    /// R-3.12.2: a note changed outside the tab keeps the outside version, in the storage and in
    /// the mirror, and every other file ends as the mirror has it.
    #[test]
    fn outside_changes_survive_a_flush(
        ops in prop::collection::vec(arb_op(), 1..10),
        outside in prop::sample::select(vec!["a.md", "b.md"]),
    ) {
        let (mut storage, m) = two_notes_after(&ops);
        let outside = vp(outside);
        storage.insert(outside.clone(), b"outside".to_vec());
        let conflicts = drive(&m, &mut storage);
        let touched = ops.iter().any(|op| match op {
            FsOp::Write(p, _) | FsOp::Append(p, _) | FsOp::Remove(p) => *p == outside,
            FsOp::Rename(a, b) => *a == outside || *b == outside,
        });
        // After the flush and a refresh (R-3.12.3), the mirror and the storage agree.
        let paths: Vec<VaultPath> = ALL.map(vp).to_vec();
        for p in &paths {
            m.observe(p, storage.get(p).map(Vec::as_slice)).unwrap();
        }
        prop_assert_eq!(contents(&m, &paths), storage.clone());
        if conflicts.contains(&outside) {
            prop_assert_eq!(storage.get(&outside).map(Vec::as_slice), Some(&b"outside"[..]));
            prop_assert_eq!(m.read(&outside).unwrap(), Some(b"outside".to_vec()));
        } else {
            prop_assert!(!touched || ops.iter().all(|op| !matches!(op, FsOp::Write(p, _) | FsOp::Remove(p) if *p == outside)));
        }
    }
}

#[test]
fn a_rename_onto_a_file_created_outside_the_tab_is_a_conflict_not_a_blocked_flush() {
    // R-3.12.2, E13: another tab or program created the rename's target meanwhile.
    let mut storage = BTreeMap::from([(vp("a.md"), b"a".to_vec())]);
    let m = mirror_of(&storage);
    m.rename(&vp("a.md"), &vp("b.md")).unwrap();
    m.write_atomic(&vp("c.md"), b"c").unwrap();
    storage.insert(vp("b.md"), b"theirs".to_vec());
    let conflicts = drive(&m, &mut storage);
    assert_eq!(conflicts, [vp("a.md"), vp("b.md")]);
    assert!(!m.has_pending(), "nothing is left to block later flushes");
    assert_eq!(storage[&vp("c.md")], b"c", "later steps are written");
    assert_eq!(storage[&vp("b.md")], b"theirs");
    // The mirror takes the storage's version of both paths.
    assert_eq!(m.read(&vp("a.md")).unwrap(), Some(b"a".to_vec()));
    assert_eq!(m.read(&vp("b.md")).unwrap(), Some(b"theirs".to_vec()));
    // A copy left at the target by a rename that failed half-way is handled the same way.
    let mut storage = BTreeMap::from([(vp("x.md"), b"x".to_vec())]);
    let m = mirror_of(&storage);
    m.rename(&vp("x.md"), &vp("y.md")).unwrap();
    storage.insert(vp("y.md"), b"x".to_vec());
    assert_eq!(drive(&m, &mut storage), [vp("x.md"), vp("y.md")]);
    assert_eq!(drive(&m, &mut storage).len(), 0);
}

#[test]
fn conflicts_found_before_a_failing_step_are_still_reported() {
    // R-3.12.2: a.md conflicts, then a later step fails; the conflict was adopted into the
    // mirror and must still be reported (as `flush_locked` does), and the failed step is put
    // back.
    let mut storage = BTreeMap::from([
        (vp("a.md"), b"a".to_vec()),
        (vp(".allmend/local/x"), b"x".to_vec()),
    ]);
    let m = mirror_of(&storage);
    m.write_atomic(&vp("a.md"), b"mine").unwrap();
    m.remove(&vp(".allmend/local/x")).unwrap();
    storage.insert(vp("a.md"), b"theirs".to_vec());
    storage.remove(&vp(".allmend/local/x"));
    let (conflicts, result) = try_drive(&m, &mut storage);
    assert!(result.is_err());
    assert_eq!(conflicts, [vp("a.md")]);
    assert!(m.has_pending(), "the failed removal is put back");
    assert_eq!(m.read(&vp("a.md")).unwrap(), Some(b"theirs".to_vec()));
}

fn arb_outside() -> impl Strategy<Value = Vec<(VaultPath, Option<Vec<u8>>)>> {
    prop::collection::vec(
        (arb_path(), prop::option::of(Just(b"outside".to_vec()))),
        0..3,
    )
}

proptest! {
    /// R-3.12.2, E13: whatever another program does meanwhile (creating files at rename
    /// targets, changing or removing notes), a flush never fails on it, a second flush has
    /// nothing left to do, and every path not reported as a conflict ends as the mirror has it.
    #[test]
    fn outside_changes_never_block_the_flush(
        ops in prop::collection::vec(arb_op(), 1..10),
        outside in arb_outside(),
    ) {
        let (mut storage, m) = two_notes_after(&ops);
        for (p, d) in &outside {
            if vault_core::vault::is_local(p.as_str()) {
                continue;
            }
            match d {
                Some(d) => { storage.insert(p.clone(), d.clone()); }
                None => { storage.remove(p); }
            }
        }
        let (conflicts, result) = try_drive(&m, &mut storage);
        prop_assert!(result.is_ok(), "{:?}", result);
        let (again, result) = try_drive(&m, &mut storage);
        prop_assert!(result.is_ok() && again.is_empty());
        prop_assert!(!m.has_pending());
        for p in ALL.map(vp) {
            if !conflicts.contains(&p) && !outside.iter().any(|(o, _)| *o == p) {
                prop_assert_eq!(m.read(&p).unwrap(), storage.get(&p).cloned(), "{}", p);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The session over the mirror

/// A fixed clock and ids from `seed`, so runs are repeatable.
pub(crate) fn seeded_env(seed: u64) -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(Timestamp::constant(1_795_600_000, 0))),
        id_gen: Box::new(SeededIdGen::new(seed)),
    }
}

/// A new vault "Web" on an empty mirror, created by the app.
fn new_session(env: VaultEnv) -> (Arc<MirrorFs>, Session) {
    let mirror = Arc::new(MirrorFs::default());
    let s = Session::init(
        "v1",
        mirror.clone(),
        VaultConfig::new("Web", "UTC"),
        &Actor::App,
        env,
    )
    .unwrap();
    (mirror, s)
}

/// The app rewrites `Inbox.md` with `text`, expecting the version it last read.
fn write_inbox(s: &mut Session, text: &str) {
    let inbox = vp("Inbox.md");
    let hash = s.read_note(&inbox).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: inbox,
            expected: Some(hash),
            text: text.into(),
        }],
        &Actor::App,
    )
    .unwrap();
}

#[test]
fn a_session_over_the_mirror_flushes_and_takes_in_outside_edits() {
    // R-3.12.1, R-3.12.2, R-3.12.3, R-3.12.5
    let env = || seeded_env(3);
    let (mirror, mut s) = new_session(env());
    let mut storage = Storage::new();
    assert_eq!(drive(&mirror, &mut storage).len(), 0);
    assert!(storage.contains_key(&vp(".allmend/config.toml")));
    // Opening what was flushed finds the same vault.
    let reopened = Session::open("v1", Arc::new(mirror_of(&storage)), env()).unwrap();
    assert_eq!(reopened.list_notes(None), s.list_notes(None));
    // This tab edits the inbox while an agent rewrites it in the folder.
    let inbox = vp("Inbox.md");
    write_inbox(&mut s, "# Inbox\n\n- [ ] Mine\n");
    storage.insert(inbox.clone(), b"# Inbox\n\n- [ ] Theirs\n".to_vec());
    let conflicts = drive(&mirror, &mut storage);
    assert_eq!(conflicts, std::slice::from_ref(&inbox));
    s.external_changes(&conflicts, &Actor::External).unwrap();
    assert_eq!(drive(&mirror, &mut storage).len(), 0);
    assert_eq!(
        s.read_note(&inbox).unwrap().text,
        "# Inbox\n\n- [ ] Theirs\n"
    );
    assert_eq!(storage[&inbox], b"# Inbox\n\n- [ ] Theirs\n");
    // The tab's edit is in history, after-blob included, so it can be brought back.
    let feed = s
        .history(&HistoryFilter {
            path: Some(inbox.clone()),
            limit: Some(2),
            ..HistoryFilter::default()
        })
        .unwrap();
    assert_eq!(
        (feed[0].actor.clone(), feed[1].actor.clone()),
        (Actor::External, Actor::App)
    );
    let task = TaskAddress {
        vault: "v1".into(),
        path: inbox.clone(),
        line: 3,
        id: None,
    };
    s.apply_ops(
        &[Op::Complete {
            task,
            outcome: None,
            option: None,
        }],
        &Actor::App,
    )
    .unwrap();
    assert_eq!(drive(&mirror, &mut storage).len(), 0);
    assert!(
        String::from_utf8(storage[&inbox].clone())
            .unwrap()
            .contains("- [x] Theirs")
    );
}

#[test]
fn intents_cover_every_unflushed_note_until_a_flush_completes() {
    // R-3.12.6
    let mut storage: Storage =
        BTreeMap::from([(vp("a.md"), b"a".to_vec()), (vp("b.md"), b"b".to_vec())]);
    let m = mirror_of(&storage);
    m.write_atomic(&vp("a.md"), b"a1").unwrap();
    m.write_atomic(&vp("a.md"), b"a2").unwrap();
    m.rename(&vp("b.md"), &vp("c.md")).unwrap();
    m.append(&vp(".allmend/local/log"), b"x").unwrap();
    m.write_atomic(&vp("d.md"), b"d").unwrap();
    m.remove(&vp("d.md")).unwrap();
    let intents = m.intents();
    let summary: Vec<(&str, Option<&str>, Option<&str>)> = intents
        .iter()
        .map(|i| (i.path.as_str(), i.base.as_deref(), i.text.as_deref()))
        .collect();
    assert_eq!(
        summary,
        [
            ("a.md", Some("a"), Some("a2")),
            ("b.md", Some("b"), None),
            ("c.md", None, Some("b"))
        ]
    );
    // A flush that fails part-way puts the rest back, with the bases.
    let mut flush = m.begin_flush();
    let first = flush.next_step().unwrap();
    assert_eq!(
        flush
            .check(&m, storage.get(&vp("a.md")).map(Vec::as_slice), None)
            .unwrap(),
        Verdict::Write
    );
    if let Pending::Write { path, data } = first.change {
        storage.insert(path, data);
    }
    flush.done(&m);
    assert_eq!(
        m.intents(),
        Vec::new(),
        "the flush holds the bases while it runs"
    );
    m.requeue(flush);
    assert!(m.has_pending());
    assert_eq!(m.intents(), intents);
    assert_eq!(drive(&m, &mut storage).len(), 0);
    assert_eq!(m.intents(), Vec::new());
    assert_eq!(storage.get(&vp("c.md")).map(Vec::as_slice), Some(&b"b"[..]));
}

#[test]
fn a_flush_cut_short_is_replayed_at_the_next_open() {
    // R-3.12.6, R-3.10.9
    let (mirror, mut s) = new_session(seeded_env(5));
    let mut storage = Storage::new();
    drive(&mirror, &mut storage);
    let inbox = vp("Inbox.md");
    write_inbox(&mut s, "# Inbox\n\n- [ ] Keep me\n");
    // The write-ahead copy is taken, then the tab dies before anything reaches the storage.
    let wal = mirror.intents();
    drop(s);
    // Reopen from the storage, which never saw the write, and replay.
    let reopened = Arc::new(mirror_of(&storage));
    let mut s = Session::open("v1", reopened.clone(), seeded_env(5)).unwrap();
    assert!(!s.read_note(&inbox).unwrap().text.contains("Keep me"));
    s.replay(&wal, &Actor::App).unwrap();
    assert_eq!(drive(&reopened, &mut storage).len(), 0);
    assert_eq!(storage[&inbox], b"# Inbox\n\n- [ ] Keep me\n");
}

#[test]
fn attachments_stay_out_of_the_write_ahead_copy() {
    // R-3.12.6: the copy holds notes only. An attachment (bytes that are not text) never enters
    // it, so a flush cut short never writes it back as lossy text, and an attachment in a copy
    // an earlier version wrote is skipped rather than failing the replay at every open.
    let (mirror, mut s) = new_session(seeded_env(6));
    let mut storage = Storage::new();
    drive(&mirror, &mut storage);
    let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0xff, 0xfe, 0x00, 0x80];
    let added = s
        .add_attachment(&vp("Inbox.md"), "x.png", &png, &Actor::App)
        .unwrap();
    write_inbox(&mut s, "# Inbox\n\n![[attachments/x.png]]\n");
    let wal = mirror.intents();
    let paths: Vec<&str> = wal.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["Inbox.md"]);
    // The flush completes for the attachment, then the tab dies before the note lands.
    storage.insert(added.path.clone(), png.clone());
    drop(s);
    let reopened = Arc::new(mirror_of(&storage));
    let mut s = Session::open("v1", reopened.clone(), seeded_env(6)).unwrap();
    // A legacy entry for the attachment, as lossy text, is skipped.
    let mut legacy = wal.clone();
    legacy.push(vault_core::session::api::NoteIntent {
        path: added.path.clone(),
        base: None,
        text: Some(String::from_utf8_lossy(&png).into_owned()),
    });
    s.replay(&legacy, &Actor::App).unwrap();
    assert_eq!(drive(&reopened, &mut storage).len(), 0);
    assert_eq!(storage[&added.path], png);
    assert!(String::from_utf8_lossy(&storage[&vp("Inbox.md")]).contains("![[attachments/x.png]]"));
}

/// The field names of `interface name` in `ts`.
fn ts_fields(ts: &str, name: &str) -> Vec<String> {
    let start = ts.find(&format!("export interface {name} {{")).unwrap();
    let body = &ts[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find('}').unwrap()];
    let mut fields: Vec<String> = body
        .lines()
        .filter_map(|l| l.trim().split_once(':').map(|(k, _)| k.trim().to_owned()))
        .collect();
    fields.sort();
    fields
}

#[test]
fn the_typescript_shapes_match_the_serde_shapes() {
    // E2: the generated d.ts declares the reports and intents the client and the write-ahead
    // copy use; a field renamed in Rust must fail here, not at runtime.
    use crate::mirror::{FlushReport, REPORTS_TS, RefreshReport};
    use vault_core::session::api::NoteIntent;
    assert_eq!(
        ts_fields(REPORTS_TS, "FlushReport"),
        json_fields(&FlushReport::default())
    );
    assert_eq!(
        ts_fields(REPORTS_TS, "RefreshReport"),
        json_fields(&RefreshReport::default())
    );
    let intent = NoteIntent {
        path: vp("a.md"),
        base: None,
        text: Some("x".into()),
    };
    assert_eq!(ts_fields(REPORTS_TS, "NoteIntent"), json_fields(&intent));
}

#[test]
fn r_3_6_32_the_browser_zone_is_its_intl_name_else_its_offset() {
    use crate::zone::zone_from;
    use jiff::tz::{Offset, TimeZone};
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    assert_eq!(zone_from(Some("Europe/Berlin"), 0.0), berlin);
    // `getTimezoneOffset` is UTC minus local time: -60 is UTC+1, 300 is UTC-5.
    let fixed = |h: i8| TimeZone::fixed(Offset::constant(h));
    assert_eq!(zone_from(Some("Nowhere/Unknown"), -60.0), fixed(1));
    assert_eq!(zone_from(None, 300.0), fixed(-5));
    assert_eq!(
        zone_from(None, -330.0),
        TimeZone::fixed(Offset::from_seconds(19_800).unwrap())
    );
    // An offset no zone has, or no number at all, falls back to UTC.
    for minutes in [100_000.0, -100_000.0, f64::NAN, f64::INFINITY, 1e300] {
        assert_eq!(zone_from(None, minutes), TimeZone::UTC, "{minutes}");
    }
}

// ---------------------------------------------------------------------------------------------
// R-3.10.15 empty folders in the browser storage

#[test]
fn r_3_10_15_empty_folders_load_flush_and_refresh() {
    // "New folder" makes a real, empty folder (product owner, 2026-11-27): the mirror keeps it,
    // journals it unchecked, and takes in folders made or removed outside the tab.
    let mirror = MirrorFs::load([(vp("n/a.md"), b"# A\n".to_vec())], [vp("e"), vp("e/f")]).unwrap();
    assert_eq!(mirror.empty_folders().unwrap(), [vp("e"), vp("e/f")]);
    assert!(!mirror.has_pending());
    mirror.create_folder(&vp("g")).unwrap();
    mirror.remove_folder(&vp("e/f")).unwrap();
    let storage = vault_core::vault::MemoryFs::new();
    let mut flush = mirror.begin_flush();
    let mut steps = Vec::new();
    while let Some(step) = flush.next_step() {
        assert_eq!(
            (step.check.as_ref(), step.check_target.as_ref()),
            (None, None)
        );
        assert_eq!(flush.check(&mirror, None, None).unwrap(), Verdict::Write);
        match &step.change {
            Pending::CreateFolder { path } => storage.create_folder(path).unwrap(),
            Pending::RemoveFolder { path } => storage.remove_folder(path).unwrap_or(()),
            other => panic!("unexpected {other:?}"),
        }
        steps.push(step.change);
        flush.done(&mirror);
    }
    assert_eq!(
        steps,
        [
            Pending::CreateFolder { path: vp("g") },
            Pending::RemoveFolder { path: vp("e/f") },
        ]
    );
    assert_eq!(storage.empty_folders().unwrap(), [vp("g")]);
    // A refresh takes in what the storage holds now.
    assert!(!mirror.observe_folders([vp("e"), vp("g")]).unwrap());
    assert!(mirror.observe_folders([vp("h/i")]).unwrap());
    assert_eq!(mirror.empty_folders().unwrap(), [vp("h"), vp("h/i")]);
    // A file where a folder is reported is refused, not overwritten.
    assert!(mirror.observe_folders([vp("n/a.md")]).is_err());
}

#[test]
fn r_3_10_15_a_folder_the_mirror_leaves_out_is_not_new_on_every_refresh() {
    // Regression: the mirror leaves out `.allmend/local/` in any letter case and temporary
    // names, which the browser storage reported as empty folders, so every refresh found them
    // new and told the app its folders changed, every few seconds.
    let mirror = MirrorFs::default();
    let stored = [vp(".Allmend/Local/x"), vp("a/x.allmend-tmp-1"), vp("e")];
    assert!(mirror.observe_folders(stored.clone()).unwrap());
    assert!(!mirror.observe_folders(stored).unwrap());
    assert_eq!(mirror.empty_folders().unwrap(), [vp("e")]);
}

#[test]
fn r_3_10_15_create_folder_through_the_session_on_the_mirror() {
    // R-3.10.14, R-3.10.15: the web client's tree shows the folder before and after a reopen.
    let mirror = Arc::new(MirrorFs::default());
    let mut s = Session::init(
        "v1",
        mirror.clone(),
        VaultConfig::new("Web", "UTC"),
        &Actor::App,
        VaultEnv {
            clock: Arc::new(ManualClock::new(Timestamp::UNIX_EPOCH)),
            id_gen: Box::new(SeededIdGen::new(1)),
        },
    )
    .unwrap();
    let r = s
        .apply_ops(
            &[Op::CreateFolder {
                path: "Ideas".into(),
            }],
            &Actor::App,
        )
        .unwrap();
    assert_eq!(r.created, Some(vp("Ideas")));
    let tree = s.list_folders(None).unwrap();
    assert!(tree.iter().any(|f| f.path == "Ideas"));
    let reopened = MirrorFs::load([], mirror.empty_folders().unwrap()).unwrap();
    assert_eq!(reopened.empty_folders().unwrap(), [vp("Ideas")]);
}

// ---------------------------------------------------------------------------------------------
// R-3.10.25, R-3.10.26 files in folders in the browser storage

#[test]
fn r_3_10_26_files_added_renamed_and_listed_through_the_mirror() {
    // The web build's `addFile` and the file ops go through the same session as on desktop: the
    // bytes reach the storage as they are, a rename moves them there, and the tree lists them.
    let (mirror, mut s) = new_session(seeded_env(9));
    let mut storage = Storage::new();
    drive(&mirror, &mut storage);
    let pdf: Vec<u8> = vec![b'%', b'P', b'D', b'F', 0xff, 0x00, 0x80];
    let added = s.add_file("Docs", "Report.pdf", &pdf, &Actor::App).unwrap();
    assert_eq!(added.path, vp("Docs/Report.pdf"));
    drive(&mirror, &mut storage);
    assert_eq!(storage[&added.path], pdf);
    let tree = s.list_folders(None).unwrap();
    let docs = tree.iter().find(|f| f.path == "Docs").unwrap();
    assert_eq!(docs.files[0].size, 7);
    s.apply_ops(
        &[Op::RenameFile {
            path: added.path.clone(),
            name: "Report 2026.pdf".into(),
        }],
        &Actor::App,
    )
    .unwrap();
    drive(&mirror, &mut storage);
    assert!(!storage.contains_key(&added.path));
    assert_eq!(storage[&vp("Docs/Report 2026.pdf")], pdf);
    // A name taken in the folder is refused and nothing is written.
    let e = s
        .add_file("Docs", "report 2026.PDF", b"other", &Actor::App)
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(drive(&mirror, &mut storage).len(), 0);
}

// ---------------------------------------------------------------------------------------------
// R-3.12.3 the refresh's plan (2026-12-09: a file seen before at the same size and time is not
// normalised again)

/// The plan as the refresh worked it out before: every listed name made a vault path, then
/// compared by its name's size and time.
fn plan_by_normalising_every_name(
    mirror: &MirrorFs,
    listed: &[Listed],
    known: &BTreeMap<String, Known>,
) -> RefreshPlan {
    let mut seen = std::collections::BTreeSet::new();
    let mut read = Vec::new();
    for s in listed {
        let Ok(p) = VaultPath::new(&s.path) else {
            continue;
        };
        seen.insert(p.clone());
        if known
            .get(&s.path)
            .is_some_and(|k| (k.size, k.modified) == (s.size, s.modified))
        {
            continue;
        }
        read.push((s.clone(), p));
    }
    let gone = mirror
        .stored_paths()
        .into_iter()
        .filter(|p| !seen.contains(p))
        .collect();
    RefreshPlan { read, gone }
}

const NAMES: &[&str] = &[
    "a.md",
    "b/c.md",
    "Cafe\u{301}.md",
    "Café.md",
    ".allmend/local/history/log.jsonl",
    "../bad.md",
    "x/",
];

fn arb_listing() -> impl Strategy<Value = Vec<Listed>> {
    prop::collection::btree_map(prop::sample::select(NAMES.to_vec()), (0u8..3, 0u8..3), 0..7)
        .prop_map(|m| {
            m.into_iter()
                .map(|(path, (size, modified))| Listed {
                    path: path.to_owned(),
                    size: f64::from(size),
                    modified: f64::from(modified),
                })
                .collect()
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// R-3.12.3: the plan is the one normalising every name gives, whatever the walks before
    /// saw (sizes and times kept or changed, files added and removed, a name in either Unicode
    /// form, a name that is no vault path).
    #[test]
    fn r_3_12_3_the_refresh_plans_as_normalising_every_name_would(
        before in arb_listing(),
        now in arb_listing(),
    ) {
        let files: Vec<(VaultPath, Vec<u8>)> = before
            .iter()
            .filter_map(|s| Some((VaultPath::new(&s.path).ok()?, b"x".to_vec())))
            .collect();
        let mirror = MirrorFs::load(files, []).unwrap();
        let known: BTreeMap<String, Known> = before
            .iter()
            .filter_map(|s| {
                let path = VaultPath::new(&s.path).ok()?;
                Some((s.path.clone(), Known { size: s.size, modified: s.modified, path }))
            })
            .collect();
        let expected = plan_by_normalising_every_name(&mirror, &now, &known);
        prop_assert_eq!(mirror.plan_refresh(now, &known), expected);
    }
}

#[test]
fn r_3_12_3_unchanged_files_are_not_read_and_removed_ones_go() {
    let listed = |entries: &[(&str, f64)]| -> Vec<Listed> {
        entries
            .iter()
            .map(|(path, modified)| Listed {
                path: (*path).to_owned(),
                size: 1.0,
                modified: *modified,
            })
            .collect()
    };
    let mirror = MirrorFs::load(
        [(vp("a.md"), b"a".to_vec()), (vp("b.md"), b"b".to_vec())],
        [],
    )
    .unwrap();
    let known: BTreeMap<String, Known> = ["a.md", "b.md"]
        .iter()
        .map(|p| {
            (
                (*p).to_owned(),
                Known {
                    size: 1.0,
                    modified: 1.0,
                    path: vp(p),
                },
            )
        })
        .collect();
    let plan = mirror.plan_refresh(listed(&[("a.md", 1.0), ("c.md", 1.0)]), &known);
    let read: Vec<&str> = plan.read.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(read, ["c.md"]);
    assert_eq!(plan.gone, [vp("b.md")]);
    let plan = mirror.plan_refresh(listed(&[("a.md", 2.0), ("b.md", 1.0)]), &known);
    let read: Vec<&str> = plan.read.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(read, ["a.md"]);
    assert!(plan.gone.is_empty(), "{plan:?}");
}

#[test]
fn r_3_6_24_the_web_vault_lists_conflicts_and_resolves_one_as_the_app_asks() {
    // R-3.6.24, R-3.12.1: a callout in a note of the browser's vault is listed by the session
    // the bindings' `conflicts` reads, and the app's `resolve_conflict` op, as JSON, resolves it.
    let (mirror, mut s) = new_session(seeded_env(9));
    let mut storage = Storage::new();
    let note = vp("Plan.md");
    let merged = "# Plan\n\nbooked\n> [!conflict] Remote version — device:phone, 2026-11-25 14:02\n> cancelled\n\nend\n";
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: note.clone(),
            expected: None,
            text: merged.into(),
        }],
        &Actor::App,
    )
    .unwrap();
    let list = s.conflicts().unwrap();
    assert_eq!(list.len(), 1, "{list:#?}");
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "resolve_conflict",
        "vault": "v1",
        "path": "Plan.md",
        "conflict": list[0].id,
        "keep": "both",
    }))
    .unwrap();
    s.apply_ops(&[op], &Actor::App).unwrap();
    drive(&mirror, &mut storage);
    assert_eq!(storage[&note], b"# Plan\n\nbooked\ncancelled\n\nend\n");
    assert_eq!(s.conflicts().unwrap().len(), 0);
}
