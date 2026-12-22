// SPDX-License-Identifier: AGPL-3.0-or-later
//! Overwrite detection in the Changes feed (R-3.3.81) and Restore (R-3.10.32):
//! docs/proposals/agent-collaboration.md "Direct edits to the markdown files", step 5.

use super::*;

const PLAN: &str = "# Plan\n- [ ] Draft the outline\n";
const SAMS: &str = "# Plan\n- [ ] Draft the outline\n- [ ] Sam's idea\n";
const STALE: &str = "# Plan\n- [ ] Draft the outline @p(high)\n";

fn agent() -> Actor {
    Actor::Agent("claude".into())
}

/// A session at [`NOW`] over `PLAN`, with its clock.
fn on_clock(config: VaultConfig) -> (Session, Arc<MemoryFs>, Arc<ManualClock>) {
    let fs = Arc::new(MemoryFs::new());
    let (s, clock) = on_storage(fs.clone(), config);
    (s, fs, clock)
}

/// [`on_clock`] on any storage.
fn on_storage(fs: Arc<dyn Fs>, config: VaultConfig) -> (Session, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(NOW));
    let mut s = Session::init(
        "v1",
        fs,
        config,
        &APP,
        VaultEnv {
            clock: clock.clone(),
            id_gen: Box::new(SeededIdGen::new(7)),
        },
    )
    .unwrap()
    .with_now(now());
    write(&mut s, PLAN, &APP);
    (s, clock)
}

fn write(s: &mut Session, text: &str, actor: &Actor) {
    let expected = s.read_note(&vp("Plan.md")).ok().map(|d| d.hash);
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("Plan.md"),
            expected,
            text: text.to_owned(),
        }],
        actor,
    )
    .unwrap();
}

/// An agent writing the file directly, seen by `allmend watch --as agent:claude`.
fn outside(s: &mut Session, fs: &MemoryFs, text: Option<&str>) {
    match text {
        Some(t) => fs.write_atomic(&vp("Plan.md"), t.as_bytes()).unwrap(),
        None => fs.remove(&vp("Plan.md")).unwrap(),
    }
    s.external_changes(&[vp("Plan.md")], &agent()).unwrap();
}

fn newest(s: &Session) -> ChangeEntry {
    s.history(&HistoryFilter {
        limit: Some(1),
        ..HistoryFilter::default()
    })
    .unwrap()
    .remove(0)
}

#[test]
fn r_3_3_81_an_agent_s_stale_write_is_flagged_and_restore_keeps_both() {
    // R-3.3.81, R-3.10.32: the person added a line at 10:00; at 10:04 the agent wrote the file
    // from its copy before that. The feed flags the write; Restore merges the person's line
    // back beside the agent's edit, as the person (E13).
    let (mut s, fs, clock) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, SAMS, &APP);
    let sams = newest(&s);
    clock.advance(jiff::SignedDuration::from_mins(4));
    outside(&mut s, &fs, Some(STALE));
    let entry = newest(&s);
    assert_eq!(entry.actor, agent());
    let flag = entry.overwrote.clone().unwrap();
    assert_eq!(flag.changes.len(), 1);
    assert_eq!(flag.changes[0].id, sams.id);
    assert_eq!(flag.changes[0].actor, APP);
    assert_eq!(flag.changes[0].at, sams.at);
    assert!(!flag.restored);
    // The person's own change is never flagged.
    let feed = s.history(&HistoryFilter::default()).unwrap();
    assert!(
        feed.iter()
            .filter(|e| e.actor == APP)
            .all(|e| e.overwrote.is_none())
    );
    let restored = s.restore(entry.id.as_str(), &APP).unwrap();
    assert_eq!(restored.changes.len(), 1);
    assert_eq!(restored.merges, []);
    assert_eq!(
        s.read_note(&vp("Plan.md")).unwrap().text,
        "# Plan\n- [ ] Draft the outline @p(high)\n- [ ] Sam's idea\n"
    );
    // The restore is the person's change, undoable like any other.
    let restore = newest(&s);
    assert_eq!(restore.actor, APP);
    assert!(restore.undoable);
    // The flag stays, marked restored; restoring again writes nothing.
    let again = s
        .history(&HistoryFilter::default())
        .unwrap()
        .into_iter()
        .find(|e| e.id == entry.id)
        .unwrap();
    assert!(again.overwrote.unwrap().restored);
    assert_eq!(s.restore(entry.id.as_str(), &APP).unwrap().changes, []);
}

#[test]
fn r_3_3_81_only_recent_changes_count_and_the_window_is_configurable() {
    // R-3.3.81 (assumed 2026-11-29, not confirmed): 10 minutes by default, `overwrite_minutes`
    // in config.toml; 0 flags nothing.
    let (mut s, fs, clock) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, SAMS, &APP);
    clock.advance(jiff::SignedDuration::from_mins(11));
    outside(&mut s, &fs, Some(STALE));
    assert_eq!(newest(&s).overwrote, None);

    let mut config = VaultConfig::new("Personal", "UTC");
    config.overwrite_minutes = Some(0);
    let (mut s, fs, _) = on_clock(config);
    write(&mut s, SAMS, &APP);
    outside(&mut s, &fs, Some(STALE));
    assert_eq!(newest(&s).overwrote, None);

    let mut config = VaultConfig::new("Personal", "UTC");
    config.overwrite_minutes = Some(30);
    let (mut s, fs, clock) = on_clock(config);
    write(&mut s, SAMS, &APP);
    clock.advance(jiff::SignedDuration::from_mins(29));
    outside(&mut s, &fs, Some(STALE));
    assert!(newest(&s).overwrote.is_some());
}

#[test]
fn r_3_3_81_an_author_removing_its_own_text_is_never_flagged() {
    // R-3.3.81: the agent added a line and took it out again; and a person's own edits are no
    // outside writes at all.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    outside(&mut s, &fs, Some(SAMS));
    outside(&mut s, &fs, Some(PLAN));
    assert_eq!(newest(&s).overwrote, None);
    write(&mut s, SAMS, &APP);
    write(&mut s, PLAN, &APP);
    assert_eq!(newest(&s).overwrote, None);
    // Nothing to restore: refused, nothing written.
    let id = newest(&s).id;
    assert_eq!(s.restore(id.as_str(), &APP).unwrap_err().code, "invalid");
    assert_eq!(s.restore("c-nope", &APP).unwrap_err().code, "invalid");
}

#[test]
fn r_3_3_81_a_writer_removing_its_own_text_keeps_the_other_s_change_unflagged() {
    // R-3.3.81, R-3.10.32 (review vault-core-vault-history#2): the person adds task B; the
    // agent adds a line Y; then the agent gives B a priority (keeping the person's change in
    // another form) and deletes its own Y. Nothing is flagged. Had the agent dropped B as
    // well, the write is flagged, and Restore brings B back but not the agent's Y.
    let v0 = "# Plan\n- [ ] A @id(t-aaa1)\n";
    let v1 = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\n";
    let v2 = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\nY\n";
    let v3 = "# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @p(high) @id(t-bbb1)\n";
    // The person writes `v1` over `v0`, then the agent `v2` and, two minutes later, `last`.
    let run = |last: &str| {
        let (mut s, fs, clock) = on_clock(VaultConfig::new("Personal", "UTC"));
        write(&mut s, v0, &APP);
        clock.advance(jiff::SignedDuration::from_mins(11));
        write(&mut s, v1, &APP);
        let sams = newest(&s);
        for text in [v2, last] {
            clock.advance(jiff::SignedDuration::from_mins(2));
            outside(&mut s, &fs, Some(text));
        }
        (s, sams)
    };
    assert_eq!(newest(&run(v3).0).overwrote, None);

    let (mut s, sams) = run(v0);
    let entry = newest(&s);
    let flag = entry.overwrote.clone().unwrap();
    assert_eq!(flag.changes.len(), 1);
    assert_eq!(flag.changes[0].id, sams.id);
    s.restore(entry.id.as_str(), &APP).unwrap();
    assert_eq!(s.read_note(&vp("Plan.md")).unwrap().text, v1);
    // Back as it was: the feed marks it restored without the agent's Y.
    let again = s
        .history(&HistoryFilter::default())
        .unwrap()
        .into_iter()
        .find(|e| e.id == entry.id)
        .unwrap();
    assert!(again.overwrote.unwrap().restored);
}

#[test]
fn r_3_10_32_restore_leaves_the_writer_s_own_text_out_when_the_edits_cannot_be_told_apart() {
    // R-3.3.81, R-3.10.32 (review question Q15,
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): the person
    // adds B and a note `Plan A.`; the agent adds its own item Y, then edits the person's note;
    // the person rewrites that note; the agent writes the file back to before B. The person's
    // second edit is on the line the agent edited, so the person's edits cannot be merged apart
    // and the whole range is used, without the agent's own Y: Restore must not bring Y back.
    // The agent's edit the person built on cannot be taken out, and stays in the person's form.
    let v0 = "# Plan\n- [ ] A @id(t-aaa1)\n";
    let notes = |y: &str, note: &str| {
        format!("# Plan\n- [ ] A @id(t-aaa1)\n- [ ] B @id(t-bbb1)\n{y}\n## Notes\n\n{note}\n")
    };
    let (mut s, fs, clock) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, v0, &APP);
    clock.advance(jiff::SignedDuration::from_mins(11));
    write(&mut s, &notes("", "Plan A."), &APP);
    for text in [
        notes("- Y\n", "Plan A."),
        notes("- Y\n", "Plan A, checked."),
    ] {
        clock.advance(jiff::SignedDuration::from_mins(1));
        outside(&mut s, &fs, Some(&text));
    }
    clock.advance(jiff::SignedDuration::from_mins(1));
    write(&mut s, &notes("- Y\n", "Plan B."), &APP);
    clock.advance(jiff::SignedDuration::from_mins(1));
    outside(&mut s, &fs, Some(v0));
    let entry = newest(&s);
    let flag = entry.overwrote.clone().unwrap();
    assert_eq!(flag.changes.len(), 2);
    assert!(!flag.restored);
    let r = s.restore(entry.id.as_str(), &APP).unwrap();
    assert_eq!(r.merges, []);
    assert_eq!(
        s.read_note(&vp("Plan.md")).unwrap().text,
        notes("", "Plan B.")
    );
    assert!(entry_now(&s, &entry.id).overwrote.unwrap().restored);
}

#[test]
fn r_3_10_32_a_removed_note_is_restored_with_what_it_had() {
    // R-3.10.32: the agent deleted the note right after the person's edit; Restore writes the
    // version the delete replaced.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, SAMS, &APP);
    outside(&mut s, &fs, None);
    let entry = newest(&s);
    assert!(entry.overwrote.as_ref().is_some_and(|o| !o.restored));
    s.restore(entry.id.as_str(), &APP).unwrap();
    assert_eq!(s.read_note(&vp("Plan.md")).unwrap().text, SAMS);
}

#[test]
fn r_3_10_32_text_restore_cannot_reconcile_is_kept_both_ways() {
    // R-3.10.32, E13: both changed the same line; the restore keeps both in a conflict callout
    // and names it.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, "# Plan\n\nThe plan is A.\n", &APP);
    write(&mut s, "# Plan\n\nThe plan is B, says Sam.\n", &APP);
    outside(
        &mut s,
        &fs,
        Some("# Plan\n\nThe plan is C, says the agent.\n"),
    );
    let entry = newest(&s);
    assert!(entry.overwrote.is_some());
    let r = s.restore(entry.id.as_str(), &APP).unwrap();
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    assert!(text.contains("The plan is B, says Sam."));
    assert!(text.contains("The plan is C, says the agent."));
    assert_eq!(r.merges.len(), 1);
}

#[test]
fn r_3_10_2_overwrite_shapes_are_the_app_s() {
    // R-3.10.2: field names follow app/src/core/types.ts.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, SAMS, &APP);
    outside(&mut s, &fs, Some(STALE));
    let entry = newest(&s);
    assert_eq!(json_fields(&entry), app_type_fields("ChangeEntry"));
    let flag = entry.overwrote.as_ref().unwrap();
    assert_eq!(json_fields(flag), app_type_fields("Overwrite"));
    assert_eq!(
        json_fields(&flag.changes[0]),
        app_type_fields("OverwrittenChange")
    );
}

/// The note after Sam's line was overwritten by the agent's stale write, with that write's
/// feed entry.
fn overwritten(s: &mut Session, fs: &MemoryFs) -> ChangeEntry {
    write(s, SAMS, &APP);
    outside(s, fs, Some(STALE));
    let entry = newest(s);
    assert!(entry.overwrote.is_some());
    entry
}

#[test]
fn r_3_10_32_an_unknown_change_is_not_found() {
    // R-3.10.32: a well-formed id no record has is `notFound`.
    let (mut s, _, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    let err = s.restore("c-0000000000000000000000", &APP).unwrap_err();
    assert_eq!(err.code, "notFound");
}

#[test]
fn r_3_10_32_a_change_to_a_file_that_is_no_note_is_never_restored() {
    // R-3.3.81, R-3.10.32: only a write that modified or removed a note can have replaced
    // anything; an attachment's bytes are never merged as text. Restore refuses it and writes
    // nothing.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    let csv = vp("data.csv");
    let sam = Actor::User("sam".into());
    fs.write_atomic(&csv, b"a,b\n").unwrap();
    s.external_changes(std::slice::from_ref(&csv), &sam)
        .unwrap();
    fs.write_atomic(&csv, b"a,b\nsam,1\n").unwrap();
    s.external_changes(std::slice::from_ref(&csv), &sam)
        .unwrap();
    fs.write_atomic(&csv, b"a,b\nagent,\xff\n").unwrap();
    s.external_changes(std::slice::from_ref(&csv), &agent())
        .unwrap();
    let entry = newest(&s);
    assert_eq!(entry.actor, agent());
    assert_eq!(entry.overwrote, None);
    let before = s.history(&HistoryFilter::default()).unwrap().len();
    assert_eq!(
        s.restore(entry.id.as_str(), &APP).unwrap_err().code,
        "invalid"
    );
    assert_eq!(fs.read(&csv).unwrap().unwrap(), b"a,b\nagent,\xff\n");
    assert_eq!(s.history(&HistoryFilter::default()).unwrap().len(), before);
}

#[test]
fn r_3_10_32_a_version_no_longer_kept_is_a_conflict() {
    // R-3.3.81, R-3.10.32: once the version before the overwritten change is compacted away
    // the feed flags nothing, and Restore is `conflict`, writing nothing.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    let entry = overwritten(&mut s, &fs);
    let sams = s
        .vault
        .history()
        .get(&entry.overwrote.unwrap().changes[0].id)
        .unwrap()
        .unwrap();
    fs.remove(&crate::history::blob_path(&sams.before.unwrap()))
        .unwrap();
    assert_eq!(newest(&s).overwrote, None);
    assert_eq!(
        s.restore(entry.id.as_str(), &APP).unwrap_err().code,
        "conflict"
    );
    assert_eq!(s.read_note(&vp("Plan.md")).unwrap().text, STALE);
}

#[test]
fn r_3_10_32_a_change_kept_in_another_form_counts_as_restored() {
    // R-3.10.32: `restored` once merging the overwritten text back would change nothing, even
    // when its line is not in the note as it was: the person re-added Sam's task with a
    // priority, so the line differs (it keeps its `@id`) and the merge leaves the note as it is.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(
        &mut s,
        &format!("{PLAN}- [ ] Sam's idea @id(t-sam1)\n"),
        &APP,
    );
    outside(&mut s, &fs, Some(STALE));
    let entry = newest(&s);
    assert!(entry.overwrote.as_ref().is_some_and(|o| !o.restored));
    write(
        &mut s,
        &format!("{STALE}- [ ] Sam's idea @p(low) @id(t-sam1)\n"),
        &APP,
    );
    let flag = s
        .history(&HistoryFilter::default())
        .unwrap()
        .into_iter()
        .find(|e| e.id == entry.id)
        .unwrap()
        .overwrote
        .unwrap();
    assert!(flag.restored);
}

#[test]
fn r_3_10_32_a_write_in_between_is_merged_on_the_retry() {
    // R-3.10.32, E13: another program writes the note between Restore's read and its write;
    // the restore reads again and merges onto that, losing neither.
    let fs = Arc::new(crate::vault::TestFs::default());
    let (mut s, _) = on_storage(fs.clone(), VaultConfig::new("Personal", "UTC"));
    let entry = overwritten(&mut s, &fs.inner);
    let meddled = "# Plan\n- [ ] Draft the outline @p(high)\n- [ ] Written meanwhile\n";
    fs.on_later_read("Plan.md", 1, "Plan.md", meddled);
    s.restore(entry.id.as_str(), &APP).unwrap();
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    assert!(text.contains("- [ ] Written meanwhile"), "{text}");
    assert!(text.contains("- [ ] Sam's idea"), "{text}");
    assert!(
        fs.trigger.lock().unwrap().is_none(),
        "the write in between happened"
    );
}

#[test]
fn r_3_3_81_a_feed_reads_each_version_once() {
    // R-3.3.81: a page of the feed shares one scan, so a version several entries look at is
    // read once, not once per entry.
    let fs = Arc::new(crate::vault::TestFs::default());
    let (mut s, clock) = on_storage(fs.clone(), VaultConfig::new("Personal", "UTC"));
    write(&mut s, SAMS, &APP);
    for n in 0..6 {
        clock.advance(jiff::SignedDuration::from_secs(30));
        outside(&mut s, &fs.inner, Some(&format!("{STALE}agent {n}\n")));
    }
    let versions: std::collections::HashSet<ContentHash> = s
        .vault
        .history()
        .records()
        .unwrap()
        .iter()
        .flat_map(|r| [r.before, r.after])
        .flatten()
        .collect();
    let before = fs.reads_under(crate::history::BLOBS_DIR);
    let feed = s.history(&HistoryFilter::default()).unwrap();
    assert!(feed.iter().any(|e| e.overwrote.is_some()));
    let reads = fs.reads_under(crate::history::BLOBS_DIR) - before;
    assert!(
        reads <= versions.len(),
        "{reads} reads of {} versions",
        versions.len()
    );
}

#[test]
fn r_3_3_81_a_feed_reads_the_log_once_however_many_entries_are_flagged() {
    // R-3.3.81, R-3.10.32: where each flagged entry's note is now comes from the log the
    // feed's scan indexed, so the log is not read again per flagged entry.
    let fs = Arc::new(crate::vault::TestFs::default());
    let (mut s, clock) = on_storage(fs.clone(), VaultConfig::new("Personal", "UTC"));
    for n in 0..4 {
        clock.advance(jiff::SignedDuration::from_secs(30));
        write(&mut s, &format!("{SAMS}- [ ] Sam's idea {n}\n"), &APP);
        clock.advance(jiff::SignedDuration::from_secs(30));
        outside(&mut s, &fs.inner, Some(&format!("{STALE}agent {n}\n")));
    }
    let log_reads = || {
        fs.read_paths
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.as_str() == crate::history::LOG_PATH)
            .count()
    };
    // The reads of the log a feed read makes, and how many of its entries are flagged.
    let read = |limit: Option<usize>| {
        let before = log_reads();
        let feed = s
            .history(&HistoryFilter {
                limit,
                ..HistoryFilter::default()
            })
            .unwrap();
        let flagged = feed.iter().filter(|e| e.overwrote.is_some()).count();
        (log_reads() - before, flagged)
    };
    let (one, one_flagged) = read(Some(1));
    let (all, all_flagged) = read(None);
    assert_eq!((one_flagged, all_flagged), (1, 4));
    assert_eq!(
        one, all,
        "the log is read as often for 4 flagged entries as for 1"
    );
}

/// The feed entry with `id`, as the feed shows it now.
fn entry_now(s: &Session, id: &crate::history::ChangeId) -> ChangeEntry {
    s.history(&HistoryFilter::default())
        .unwrap()
        .into_iter()
        .find(|e| e.id == *id)
        .unwrap()
}

/// The notes holding the plan (the vault's starter notes aside), by path.
fn note_paths(s: &Session) -> Vec<VaultPath> {
    let mut paths: Vec<VaultPath> = s
        .notes
        .iter()
        .filter(|(_, n)| n.source().contains("Draft the outline"))
        .map(|(p, _)| p.clone())
        .collect();
    paths.sort();
    paths
}

/// Restores `entry` after `op` moved the note to `to`: Sam's line comes back in the note at
/// `to`, no note is written at the old path, and the feed marks the entry restored.
fn restores_onto_the_moved_note(op: Op, to: &str) {
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    let entry = overwritten(&mut s, &fs);
    s.apply_ops(&[op], &APP).unwrap();
    let flag = entry_now(&s, &entry.id).overwrote.unwrap();
    assert!(!flag.restored);
    s.restore(entry.id.as_str(), &APP).unwrap();
    assert_eq!(
        s.read_note(&vp(to)).unwrap().text,
        "# Plan\n- [ ] Draft the outline @p(high)\n- [ ] Sam's idea\n"
    );
    assert_eq!(fs.read(&vp("Plan.md")).unwrap(), None, "no duplicate");
    assert_eq!(note_paths(&s), vec![vp(to)]);
    assert!(entry_now(&s, &entry.id).overwrote.unwrap().restored);
    // Restoring again writes nothing.
    assert_eq!(s.restore(entry.id.as_str(), &APP).unwrap().changes, []);
}

#[test]
fn r_3_10_32_restore_after_a_rename_merges_onto_the_renamed_note() {
    // R-3.10.32, review question Q13 (vault-core-session#13,
    // docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md): the person renamed
    // the note after the agent's stale write; Restore follows the note to its new name instead
    // of writing a second note at the old one, and the feed marks the entry restored after.
    restores_onto_the_moved_note(
        Op::RenameNote {
            path: vp("Plan.md"),
            to: vp("Roadmap.md"),
        },
        "Roadmap.md",
    );
}

#[test]
fn r_3_10_32_restore_after_a_move_merges_onto_the_moved_note() {
    // R-3.10.32 (review question Q13): likewise for a move into a folder, and
    // across both a move and a rename.
    restores_onto_the_moved_note(
        Op::MoveNote {
            path: vp("Plan.md"),
            folder: "Projects".into(),
        },
        "Projects/Plan.md",
    );
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    let entry = overwritten(&mut s, &fs);
    s.apply_ops(
        &[Op::MoveNote {
            path: vp("Plan.md"),
            folder: "Projects".into(),
        }],
        &APP,
    )
    .unwrap();
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Projects/Plan.md"),
            to: vp("Projects/Roadmap.md"),
        }],
        &APP,
    )
    .unwrap();
    s.restore(entry.id.as_str(), &APP).unwrap();
    assert!(
        s.read_note(&vp("Projects/Roadmap.md"))
            .unwrap()
            .text
            .contains("- [ ] Sam's idea")
    );
    assert_eq!(note_paths(&s), vec![vp("Projects/Roadmap.md")]);
}

#[test]
fn r_3_10_32_restore_after_the_note_was_deleted_is_a_conflict() {
    // R-3.10.32 (review question Q13): the note was renamed and then deleted
    // since the write; Restore is `conflict` and writes nothing, and the feed offers no
    // Restore for the entry.
    let (mut s, fs, _) = on_clock(VaultConfig::new("Personal", "UTC"));
    let entry = overwritten(&mut s, &fs);
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Plan.md"),
            to: vp("Roadmap.md"),
        }],
        &APP,
    )
    .unwrap();
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Roadmap.md"),
        }],
        &APP,
    )
    .unwrap();
    let before = s.history(&HistoryFilter::default()).unwrap().len();
    let err = s.restore(entry.id.as_str(), &APP).unwrap_err();
    assert_eq!(err.code, "conflict");
    assert_eq!(err.message, "the note was deleted since");
    assert_eq!(note_paths(&s), Vec::<VaultPath>::new());
    assert_eq!(fs.read(&vp("Plan.md")).unwrap(), None);
    assert_eq!(s.history(&HistoryFilter::default()).unwrap().len(), before);
    assert_eq!(entry_now(&s, &entry.id).overwrote, None);
}

#[test]
fn r_3_3_81_a_note_moved_onto_the_path_is_never_put_down_to_the_one_before() {
    // R-3.3.81 (E13): the person edits Plan.md and moves it away; another note is renamed to
    // Plan.md. An outside write removing a line both notes have is no overwrite of the person's
    // edit to the other note: the walk back over the path ends where this note arrived.
    let (mut s, fs, clock) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, "# Plan\n## Tasks\n- [ ] Draft the outline\n", &APP);
    clock.advance(jiff::SignedDuration::from_mins(1));
    s.apply_ops(
        &[Op::MoveNote {
            path: vp("Plan.md"),
            folder: "Archive".into(),
        }],
        &APP,
    )
    .unwrap();
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("Draft.md"),
            expected: None,
            text: "# Draft\n## Tasks\n- [ ] Other\n".to_owned(),
        }],
        &APP,
    )
    .unwrap();
    clock.advance(jiff::SignedDuration::from_mins(1));
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Draft.md"),
            to: vp("Plan.md"),
        }],
        &APP,
    )
    .unwrap();
    clock.advance(jiff::SignedDuration::from_mins(1));
    outside(&mut s, &fs, Some("# Draft\n- [ ] Other\n"));
    let entry = newest(&s);
    assert_eq!(entry.actor, agent());
    assert_eq!(entry.overwrote, None);
    let err = s.restore(entry.id.as_str(), &APP).unwrap_err();
    assert_eq!(err.code, "invalid");
}

#[test]
fn r_3_10_32_an_outside_write_recorded_before_the_session_reads_it_is_not_shown_restored() {
    // R-3.3.81, R-3.10.32 (regression: the desktop's watcher records an outside write in
    // history on its own thread, and the feed could be read before the session took the file
    // in; the flag then compared with the session's older text, which still had the person's
    // line, and said "restored"). The flag compares with the note as it is on disk.
    let (mut s, fs, clock) = on_clock(VaultConfig::new("Personal", "UTC"));
    write(&mut s, SAMS, &APP);
    clock.advance(jiff::SignedDuration::from_mins(4));
    fs.write_atomic(&vp("Plan.md"), STALE.as_bytes()).unwrap();
    // Recorded, as the watcher does, but not yet read into the session.
    s.vault()
        .observe(&vp("Plan.md"), &Actor::External)
        .unwrap()
        .unwrap();
    let entry = newest(&s);
    assert_eq!(entry.actor, Actor::External);
    assert!(!entry.overwrote.unwrap().restored);
}
