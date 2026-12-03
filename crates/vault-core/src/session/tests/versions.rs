// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's version history (R-3.10.41) and the retention setting (R-3.3.100):
//! docs/proposals/version-history.md steps 1 and 2.

use proptest::prelude::*;

use super::*;
use crate::history::ChangeOp;

pub(super) const MIN: jiff::SignedDuration = jiff::SignedDuration::from_mins(1);

/// A session whose clock the test moves, at 2026-11-25 10:00 UTC.
pub(super) fn clocked() -> (Session, Arc<ManualClock>, Arc<MemoryFs>) {
    let clock = Arc::new(ManualClock::new(NOW));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let fs = Arc::new(MemoryFs::new());
    let s = Session::init(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &APP,
        env,
    )
    .unwrap()
    .with_now(now());
    (s, clock, fs)
}

pub(super) fn claude() -> Actor {
    Actor::Agent("claude".into())
}

pub(super) fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

pub(super) fn rev(s: &Session, path: &str) -> Option<ContentHash> {
    s.read_note(&vp(path)).ok().map(|d| d.hash)
}

/// Every version's change id, newest first, across the entries.
fn changes(v: &NoteVersions) -> Vec<String> {
    v.groups
        .iter()
        .flat_map(|g| g.versions.iter().map(|v| v.change.to_string()))
        .collect()
}

#[test]
fn r_3_10_41_versions_are_newest_first_grouped_per_sitting() {
    // §Q-a 2 (a): the app's three saves within minutes are one entry; Claude's edit after them
    // is another; the app's edit an hour later a third.
    let (mut s, clock, _) = clocked();
    write_text_as(&mut s, "Plan.md", "# Plan\n", &APP);
    clock.advance(MIN);
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\n", &APP);
    clock.advance(MIN);
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\nTwo\n", &APP);
    clock.advance(MIN);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\nOne\nTwo\n- [x] Book\n",
        &claude(),
    );
    clock.advance(MIN * 60);
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\n- [x] Book\n", &APP);
    let v = s.note_versions(&vp("Plan.md"), None).unwrap();
    assert_eq!(v.path, vp("Plan.md"));
    assert!(!v.more);
    let shape: Vec<(Actor, usize)> = v
        .groups
        .iter()
        .map(|g| (g.actor.clone(), g.versions.len()))
        .collect();
    assert_eq!(shape, vec![(APP, 1), (claude(), 1), (APP, 3)]);
    let all: Vec<&NoteVersion> = v.groups.iter().flat_map(|g| &g.versions).collect();
    assert!(all.windows(2).all(|w| w[0].at >= w[1].at), "newest first");
    assert!(all[0].current && all.iter().skip(1).all(|v| !v.current));
    assert_eq!(all.last().unwrap().op, ChangeOp::Create);
    assert!(all.iter().all(|v| v.available));
    // Claude's version says what it did to the task.
    assert!(
        all[1]
            .events
            .iter()
            .any(|e| e.kind == crate::history::EventKind::Completed && e.title == "Book"),
        "{:?}",
        all[1].events
    );
    // An entry spans its oldest to its newest change.
    assert_eq!(v.groups[2].start, all[4].at);
    assert_eq!(v.groups[2].end, all[2].at);
    // Paged: the newest two, and there are more.
    let page = s.note_versions(&vp("Plan.md"), Some(2)).unwrap();
    assert!(page.more);
    assert_eq!(changes(&page), changes(&v)[..2].to_vec());
}

#[test]
fn r_3_10_41_a_notes_versions_are_its_own_letter_case_aside() {
    // History isolation: another note's changes never show, not one whose path differs only in
    // letter case, nor one with a similar name; a path given in other letter case finds the
    // note as the vault spells it.
    let (mut s, _, _) = clocked();
    write_text_as(&mut s, "PLAN.md", "# Old plan\n", &APP);
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("PLAN.md"),
        }],
        &APP,
    )
    .unwrap();
    write_text_as(&mut s, "Plans.md", "# Plans\n", &APP);
    write_text_as(&mut s, "Work/Plan.md", "# Work plan\n", &APP);
    write_text_as(&mut s, "Plan.md", "# Plan\n", &claude());
    write_text_as(&mut s, "Plan.md", "# Plan\n\nMore\n", &APP);
    let v = s.note_versions(&vp("plan.md"), None).unwrap();
    assert_eq!(v.path, vp("Plan.md"));
    let all: Vec<&NoteVersion> = v.groups.iter().flat_map(|g| &g.versions).collect();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|x| x.path == vp("Plan.md")));
    // And another note's change can be neither read nor restored through this note.
    let other = s.note_versions(&vp("Plans.md"), None).unwrap();
    let foreign = other.groups[0].versions[0].change.to_string();
    assert_eq!(
        s.read_version(&vp("Plan.md"), &foreign).unwrap_err().code,
        "notFound"
    );
    assert_eq!(
        s.restore_version(&vp("Plan.md"), &foreign, rev(&s, "Plan.md"), &APP)
            .unwrap_err()
            .code,
        "notFound"
    );
    assert_eq!(
        s.note_versions(&vp("Nothing.md"), None).unwrap_err().code,
        "notFound"
    );
    assert_eq!(
        s.read_version(&vp("Plan.md"), "not-a-change")
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[test]
fn r_3_10_41_versions_follow_renames() {
    let (mut s, _, _) = clocked();
    write_text_as(&mut s, "Draft.md", "# Draft\n", &APP);
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Draft.md"),
            to: vp("Notes/Plan.md"),
        }],
        &APP,
    )
    .unwrap();
    write_text_as(&mut s, "Notes/Plan.md", "# Draft\n\nMore\n", &APP);
    let v = s.note_versions(&vp("Notes/Plan.md"), None).unwrap();
    let all: Vec<&NoteVersion> = v.groups.iter().flat_map(|g| &g.versions).collect();
    let ops: Vec<ChangeOp> = all.iter().map(|x| x.op).collect();
    assert_eq!(
        ops,
        vec![ChangeOp::Modify, ChangeOp::Rename, ChangeOp::Create]
    );
    assert_eq!(all[1].from, Some(vp("Draft.md")));
    let first = all[2].change.to_string();
    assert_eq!(
        s.read_version(&vp("Notes/Plan.md"), &first).unwrap().text,
        "# Draft\n"
    );
}

#[test]
fn r_3_10_41_restore_is_a_change_that_undo_takes_back() {
    // §Q-a 3 (a): restoring writes the old text as a new change naming the version; undoing it
    // gives back the text before.
    let (mut s, clock, _) = clocked();
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\nTwo\nThree\n", &APP);
    let first = s.note_versions(&vp("Plan.md"), None).unwrap().groups[0].versions[0]
        .change
        .to_string();
    clock.advance(MIN * 30);
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\n2\nThree\n", &claude());
    let before = text(&s, "Plan.md");
    let r = s
        .restore_version(&vp("Plan.md"), &first, rev(&s, "Plan.md"), &APP)
        .unwrap();
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nOne\nTwo\nThree\n");
    assert_eq!(r.files.len(), 1);
    let change = r.change.clone().unwrap();
    let newest = &s.note_versions(&vp("Plan.md"), None).unwrap().groups[0].versions[0];
    assert_eq!(newest.change, change);
    assert_eq!(newest.actor, APP);
    assert_eq!(
        newest.restores.as_ref().map(ToString::to_string),
        Some(first.clone())
    );
    assert!(newest.restores_at.is_some());
    // The feed lists it as a change by the app, undoable.
    let feed = s.history(&HistoryFilter::default()).unwrap();
    assert_eq!(feed[0].id, change);
    assert!(feed[0].undoable);
    s.undo(change.as_str(), &APP).unwrap();
    assert_eq!(text(&s, "Plan.md"), before);
    // A version the note already has writes nothing.
    let same = s
        .restore_version(&vp("Plan.md"), &first, rev(&s, "Plan.md"), &APP)
        .unwrap();
    let again = s
        .restore_version(&vp("Plan.md"), &first, rev(&s, "Plan.md"), &APP)
        .unwrap();
    assert!(same.change.is_some());
    assert_eq!(again.change, None);
}

#[test]
fn r_3_10_41_a_stale_restore_writes_nothing() {
    let (mut s, _, _) = clocked();
    write_text_as(&mut s, "Plan.md", "# Plan\n", &APP);
    let first = s.note_versions(&vp("Plan.md"), None).unwrap().groups[0].versions[0]
        .change
        .to_string();
    let seen = rev(&s, "Plan.md");
    write_text_as(&mut s, "Plan.md", "# Plan\n\nNew\n", &claude());
    let e = s
        .restore_version(&vp("Plan.md"), &first, seen, &APP)
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nNew\n");
    // A note that exists is never restored as if deleted.
    assert_eq!(
        s.restore_version(&vp("Plan.md"), &first, None, &APP)
            .unwrap_err()
            .code,
        "conflict"
    );
}

#[test]
fn r_3_10_41_a_compacted_away_version_is_unavailable() {
    let (mut s, _, fs) = clocked();
    write_text_as(&mut s, "Plan.md", "# Plan\n", &APP);
    write_text_as(&mut s, "Plan.md", "# Plan\n\nMore\n", &APP);
    let v = s.note_versions(&vp("Plan.md"), None).unwrap();
    let old = &v.groups[0].versions[1];
    fs.remove(&crate::history::blob_path(&old.hash.unwrap()))
        .unwrap();
    let v = s.note_versions(&vp("Plan.md"), None).unwrap();
    assert!(!v.groups[0].versions[1].available);
    let id = old.change.to_string();
    assert_eq!(
        s.read_version(&vp("Plan.md"), &id).unwrap_err().code,
        "unavailable"
    );
    assert_eq!(
        s.restore_version(&vp("Plan.md"), &id, rev(&s, "Plan.md"), &APP)
            .unwrap_err()
            .code,
        "unavailable"
    );
}

#[test]
fn r_3_10_41_deleted_notes_and_their_restore() {
    // "Recently deleted" (step 4) reads this: notes deleted within retention, newest first;
    // restoring one brings it back at its path, or beside another note that took it since.
    let (mut s, clock, _) = clocked();
    write_text_as(&mut s, "Old.md", "# Ancient\n", &APP);
    s.apply_ops(&[Op::DeleteNote { path: vp("Old.md") }], &APP)
        .unwrap();
    clock.advance(jiff::SignedDuration::from_hours(31 * 24));
    write_text_as(&mut s, "Plan.md", "# The plan\n\nText\n", &APP);
    write_text_as(&mut s, "Gone.md", "# Gone\n", &APP);
    write_text_as(&mut s, "Moved.md", "# Moved\n", &APP);
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Moved.md"),
            to: vp("There.md"),
        }],
        &APP,
    )
    .unwrap();
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Gone.md"),
        }],
        &claude(),
    )
    .unwrap();
    clock.advance(MIN);
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Plan.md"),
        }],
        &APP,
    )
    .unwrap();
    let deleted = s.deleted_notes(None).unwrap();
    let listed: Vec<(&str, Option<&str>, &Actor)> = deleted
        .iter()
        .map(|d| (d.path.as_str(), d.title.as_deref(), &d.actor))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("Plan.md", Some("The plan"), &APP),
            ("Gone.md", Some("Gone"), &claude()),
        ],
        "renamed notes and those deleted before retention are not listed"
    );
    // With an earlier `since`, the old one too.
    assert_eq!(
        s.deleted_notes(Some("2000-01-01T00:00:00Z")).unwrap().len(),
        3
    );
    assert_eq!(
        s.deleted_notes(Some("yesterday")).unwrap_err().code,
        "invalid"
    );
    // Plan.md comes back where it was; its versions, the delete among them, stay its own.
    let plan = deleted[0].change.to_string();
    let r = s
        .restore_version(&vp("Plan.md"), &plan, None, &APP)
        .unwrap();
    assert_eq!(r.created, Some(vp("Plan.md")));
    assert_eq!(text(&s, "Plan.md"), "# The plan\n\nText\n");
    assert!(
        !s.deleted_notes(None)
            .unwrap()
            .iter()
            .any(|d| d.path == vp("Plan.md"))
    );
    // Someone made another gone.md since: Gone.md comes back beside it, dated today.
    write_text_as(&mut s, "gone.md", "# Someone else's\n", &APP);
    let gone = deleted[1].change.to_string();
    let r = s
        .restore_version(&vp("Gone.md"), &gone, None, &APP)
        .unwrap();
    let back = vp("Gone (restored 2026-11-25).md");
    assert_eq!(r.created, Some(back.clone()));
    assert_eq!(text(&s, back.as_str()), "# Gone\n");
    assert_eq!(text(&s, "gone.md"), "# Someone else's\n");
    // Undo removes the restored note again.
    s.undo(r.change.unwrap().as_str(), &APP).unwrap();
    assert!(s.read_note(&back).is_err());
}

#[cfg(unix)]
#[test]
fn r_3_10_41_a_restore_into_a_folder_that_cannot_be_checked_fails_rather_than_hangs() {
    // Regression: `Shared` became a symlink after `Shared/Plan.md` was deleted, so the storage
    // refuses every name in it; the restore tried numbered names without end. Now it fails with
    // the storage's reason and writes nothing.
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let fs = Arc::new(crate::vault::NativeFs::new(dir.path()));
    let (mut s, _) = session_on(
        fs,
        &[("Shared/Plan.md", "# Plan\n"), ("Keep.md", "# Keep\n")],
    );
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Shared/Plan.md"),
        }],
        &APP,
    )
    .unwrap();
    let change = s.deleted_notes(None).unwrap()[0].change.to_string();
    let shared = dir.path().join("Shared");
    if shared.exists() {
        std::fs::remove_dir_all(&shared).unwrap();
    }
    std::os::unix::fs::symlink(elsewhere.path(), &shared).unwrap();
    let e = s
        .restore_version(&vp("Shared/Plan.md"), &change, None, &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid", "{e:?}");
    assert!(
        std::fs::read_dir(elsewhere.path())
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn r_3_3_100_history_days_is_set_through_an_op_and_drives_compaction() {
    let (mut s, clock, fs) = clocked();
    assert_eq!(s.summary().history_days, 30);
    let r = s
        .apply_ops(&[Op::SetHistoryDays { days: Some(90) }], &APP)
        .unwrap();
    assert_eq!(s.summary().history_days, 90);
    let config = String::from_utf8(fs.read(&vp(".allmend/config.toml")).unwrap().unwrap()).unwrap();
    assert!(config.contains("history_days = 90\n"), "{config}");
    // One change by the app, undoable.
    let change = r.change.unwrap();
    let feed = s.history(&HistoryFilter::default()).unwrap();
    assert_eq!(feed[0].id, change);
    assert_eq!(feed[0].actor, APP);
    // Outside the range: refused, nothing written.
    for days in [29, 0, 3651] {
        let e = s
            .apply_ops(&[Op::SetHistoryDays { days: Some(days) }], &APP)
            .unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some("days")), "{days}");
    }
    assert_eq!(s.summary().history_days, 90);
    // Compaction keeps every change for 90 days: a 40-day-old run of edits stays as it is.
    write_text_as(&mut s, "Plan.md", "# Plan\n", &APP);
    write_text_as(&mut s, "Plan.md", "# Plan\n\nA\n", &APP);
    clock.advance(jiff::SignedDuration::from_hours(40 * 24));
    let kept = s.vault.compact_history_if_due().unwrap();
    assert!(kept.is_none(), "nothing older than 90 days: {kept:?}");
    let v = s.note_versions(&vp("Plan.md"), None).unwrap();
    assert_eq!(v.groups[0].versions.len(), 2);
    // Back to the default (the key removed): the same edits are merged into one day.
    s.apply_ops(&[Op::SetHistoryDays { days: None }], &APP)
        .unwrap();
    assert!(
        !String::from_utf8(fs.read(&vp(".allmend/config.toml")).unwrap().unwrap())
            .unwrap()
            .contains("history_days")
    );
    clock.advance(jiff::SignedDuration::from_hours(25));
    let report = s.vault.compact_history_if_due().unwrap().unwrap();
    assert!(report.records_after < report.records_before, "{report:?}");
    let v = s.note_versions(&vp("Plan.md"), None).unwrap();
    let merged = &v.groups[0].versions[0];
    assert_eq!(merged.merged, 2);
    assert_eq!(merged.op, ChangeOp::Create);
}

/// Distinct texts made of a few lines, for the property tests.
fn texts() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop::collection::vec(
            prop_oneof![
                Just("# Plan".to_owned()),
                Just("- [ ] A".to_owned()),
                Just("- [x] B".to_owned()),
                Just(String::new()),
                "[a-e ]{1,8}"
            ],
            0..6,
        )
        .prop_map(|lines| {
            lines.iter().fold(String::new(), |mut t, l| {
                t.push_str(l);
                t.push('\n');
                t
            })
        }),
        1..6,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn r_3_10_41_every_version_reads_back_as_written_and_restore_then_undo_returns(
        writes in texts(),
        pick in 0usize..8,
        authors in prop::collection::vec(any::<bool>(), 6),
    ) {
        // R-3.10.41, E13: each version reads back as exactly the text written then; versions
        // are in time order; restoring any version gives exactly its text, and undoing the
        // restore gives back the text before it.
        let (mut s, clock, _) = clocked();
        let mut written: Vec<String> = Vec::new();
        for (i, t) in writes.iter().enumerate() {
            let actor = if authors[i] { APP } else { claude() };
            let before = rev(&s, "Plan.md");
            write_text_as(&mut s, "Plan.md", t, &actor);
            if rev(&s, "Plan.md") != before {
                written.push(t.clone());
            }
            clock.advance(MIN * 7);
        }
        let v = s.note_versions(&vp("Plan.md"), None).unwrap();
        let all: Vec<&NoteVersion> = v.groups.iter().flat_map(|g| &g.versions).collect();
        prop_assert!(all.windows(2).all(|w| w[0].change > w[1].change && w[0].at >= w[1].at));
        let read: Vec<String> = all
            .iter()
            .rev()
            .map(|x| s.read_version(&vp("Plan.md"), x.change.as_str()).unwrap().text)
            .collect();
        prop_assert_eq!(&read, &written);
        let chosen = all[pick % all.len()].change.to_string();
        let target = s.read_version(&vp("Plan.md"), &chosen).unwrap().text;
        let before = text(&s, "Plan.md");
        let r = s
            .restore_version(&vp("Plan.md"), &chosen, rev(&s, "Plan.md"), &APP)
            .unwrap();
        prop_assert_eq!(text(&s, "Plan.md"), target);
        if let Some(change) = r.change {
            s.undo(change.as_str(), &APP).unwrap();
        }
        prop_assert_eq!(text(&s, "Plan.md"), before);
    }
}

#[test]
fn r_3_10_41_shapes_match_the_app() {
    // R-3.10.2, R-3.3.100: the op and the answers in the JSON `app/src/core/types.ts` reads.
    let op: Op =
        serde_json::from_value(serde_json::json!({ "kind": "set_history_days", "days": 90 }))
            .unwrap();
    assert_eq!(op, Op::SetHistoryDays { days: Some(90) });
    let op: Op =
        serde_json::from_value(serde_json::json!({ "kind": "set_history_days", "days": null }))
            .unwrap();
    assert_eq!(op, Op::SetHistoryDays { days: None });
    let (mut s, _, _) = clocked();
    write_text_as(&mut s, "Plan.md", "# Plan\n", &APP);
    let v = serde_json::to_value(s.note_versions(&vp("Plan.md"), None).unwrap()).unwrap();
    assert_eq!(
        json_fields(&v),
        ["groups", "more", "path", "vault"]
            .map(str::to_owned)
            .to_vec()
    );
    let version = &v["groups"][0]["versions"][0];
    assert_eq!(
        json_fields(version),
        [
            "actor",
            "at",
            "available",
            "change",
            "current",
            "events",
            "from",
            "hash",
            "merged",
            "op",
            "path",
            "restores",
            "restores_at",
            "undoes"
        ]
        .map(str::to_owned)
        .to_vec()
    );
    assert_eq!(
        json_fields(&v["groups"][0]),
        ["actor", "end", "start", "versions"]
            .map(str::to_owned)
            .to_vec()
    );
    let change = version["change"].as_str().unwrap().to_owned();
    let t = serde_json::to_value(s.read_version(&vp("Plan.md"), &change).unwrap()).unwrap();
    assert_eq!(
        json_fields(&t),
        ["change", "compare", "hash", "parsed", "path", "text"]
            .map(str::to_owned)
            .to_vec()
    );
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Plan.md"),
        }],
        &APP,
    )
    .unwrap();
    let d = serde_json::to_value(&s.deleted_notes(None).unwrap()[0]).unwrap();
    assert_eq!(
        json_fields(&d),
        ["actor", "change", "deleted_at", "path", "title", "vault"]
            .map(str::to_owned)
            .to_vec()
    );
}

#[test]
fn r_3_10_41_compare_with_current_lists_the_lines_both_ways() {
    let (mut s, _, _) = clocked();
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\nTwo\n", &APP);
    let first = s.note_versions(&vp("Plan.md"), None).unwrap().groups[0].versions[0]
        .change
        .to_string();
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\n2\nThree\n", &APP);
    let t = s.read_version(&vp("Plan.md"), &first).unwrap();
    let shown: Vec<(DiffKind, &str)> = t
        .compare
        .iter()
        .map(|l| (l.kind, l.text.as_str()))
        .collect();
    assert_eq!(
        shown,
        vec![
            (DiffKind::Same, "# Plan"),
            (DiffKind::Same, ""),
            (DiffKind::Same, "One"),
            (DiffKind::Removed, "Two"),
            (DiffKind::Added, "2"),
            (DiffKind::Added, "Three"),
        ]
    );
}

proptest! {
    #[test]
    fn r_3_10_41_a_comparison_holds_both_texts(old in texts(), new in texts()) {
        // R-3.10.41: the same and removed lines are the older text, the same and added lines the
        // newer, each in order: a comparison drops no line of either.
        for (a, b) in old.iter().zip(&new) {
            let diff = crate::session::versions::line_diff(a, b);
            let side = |keep: DiffKind| -> Vec<String> {
                diff.iter()
                    .filter(|l| l.kind == DiffKind::Same || l.kind == keep)
                    .map(|l| l.text.clone())
                    .collect()
            };
            prop_assert_eq!(side(DiffKind::Removed), a.lines().map(str::to_owned).collect::<Vec<_>>());
            prop_assert_eq!(side(DiffKind::Added), b.lines().map(str::to_owned).collect::<Vec<_>>());
        }
    }
}

#[test]
fn r_3_10_41_a_file_that_is_not_a_note_has_no_versions_to_read_or_restore() {
    // Regression (review vault-core-session#1): version history covers notes only. A deleted
    // image restored through it came back as lossy UTF-8 text, recorded as a restore.
    let (mut s, _, fs) = clocked();
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 0xff, 0xfe, 0x00, 0x80];
    s.add_file("img", "logo.png", png, &APP).unwrap();
    s.apply_ops(
        &[Op::DeleteFile {
            path: vp("img/logo.png"),
        }],
        &APP,
    )
    .unwrap();
    let delete = s
        .vault
        .history()
        .records()
        .unwrap()
        .into_iter()
        .rfind(|r| r.op == ChangeOp::Delete && r.path == vp("img/logo.png"))
        .unwrap()
        .id
        .to_string();
    let count = s.vault.history().records().unwrap().len();
    let err = s
        .restore_version(&vp("img/logo.png"), &delete, None, &APP)
        .unwrap_err();
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("img/logo.png"), "{}", err.message);
    assert_eq!(
        fs.read(&vp("img/logo.png")).unwrap(),
        None,
        "nothing written"
    );
    assert_eq!(s.vault.history().records().unwrap().len(), count);
    assert_eq!(
        s.read_version(&vp("img/logo.png"), &delete)
            .unwrap_err()
            .code,
        "invalid"
    );
    assert_eq!(
        s.note_versions(&vp("img/logo.png"), None).unwrap_err().code,
        "invalid"
    );
}
