#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Instant;

use jiff::{SignedDuration, Timestamp};
use proptest::prelude::*;

use super::*;
use crate::history::{Actor, ChangeOp, History, Retention};
use crate::ids::TaskId;
use crate::vault::MemoryFs;

fn p(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

/// The events of a change of `Note.md` from `before` to `after` (`None`: absent).
fn ev(before: Option<&str>, after: Option<&str>) -> Vec<TaskEvent> {
    events(&p("Note.md"), version(before), version(after), None)
}

fn version(t: Option<&str>) -> Version<'_> {
    t.map_or(Version::Absent, Version::Text)
}

/// The events as `kind title [value] [blocker]` lines, for compact expectations.
fn show(events: &[TaskEvent]) -> Vec<String> {
    events
        .iter()
        .map(|e| {
            let mut s = format!("{:?} {}", e.kind, e.title);
            if let Some(v) = &e.value {
                let _ = write!(s, " ={v}");
            }
            if let Some(b) = &e.blocker {
                let _ = write!(s, " <{b}");
            }
            s
        })
        .collect()
}

fn kinds(before: &str, after: &str) -> Vec<String> {
    show(&ev(Some(before), Some(after)))
}

#[test]
fn r_3_3_95_the_checkbox_completes_reopens_and_cancels() {
    assert_eq!(
        kinds("- [ ] Pick hosting\n", "- [x] Pick hosting\n"),
        ["Completed Pick hosting"]
    );
    assert_eq!(
        kinds("- [x] Pick hosting\n", "- [ ] Pick hosting\n"),
        ["Reopened Pick hosting"]
    );
    assert_eq!(
        kinds("- [ ] Pick hosting\n", "- [-] Pick hosting\n"),
        ["Cancelled Pick hosting"]
    );
    assert_eq!(
        kinds("- [-] Pick hosting\n", "- [X] Pick hosting\n"),
        ["Completed Pick hosting"]
    );
}

#[test]
fn r_3_3_95_status_changes_but_not_its_letter_case() {
    assert_eq!(
        kinds(
            "- [ ] Draft copy\n",
            "- [ ] Draft copy @status(In review)\n"
        ),
        ["Status Draft copy =In review"]
    );
    assert_eq!(
        kinds(
            "- [ ] Draft copy @status(in review)\n",
            "- [ ] Draft copy\n"
        ),
        ["Status Draft copy"]
    );
    // R-3.1.65: the same status in another case is the same status; the line still changed.
    assert_eq!(
        kinds(
            "- [ ] Draft copy @status(in review)\n",
            "- [ ] Draft copy @status(In Review)\n"
        ),
        ["Edited Draft copy"]
    );
}

#[test]
fn r_3_3_95_one_event_per_assignee_added_or_taken_off() {
    assert_eq!(
        kinds(
            "- [ ] Venue @assign(sam)\n",
            "- [ ] Venue @assign(agent:claude) @assign(ann)\n"
        ),
        [
            "Assigned Venue =agent:claude",
            "Assigned Venue =ann",
            "Unassigned Venue =sam"
        ]
    );
    // R-3.3.88: an agent's name in any letter case is the same agent; a person's is exact.
    assert_eq!(
        kinds(
            "- [ ] Venue @assign(agent:Claude)\n",
            "- [ ] Venue @assign(Agent:claude)\n"
        ),
        ["Edited Venue"]
    );
    assert_eq!(
        kinds("- [ ] Venue @assign(Sam)\n", "- [ ] Venue @assign(sam)\n"),
        ["Assigned Venue =sam", "Unassigned Venue =Sam"]
    );
}

#[test]
fn r_3_3_95_blockers_added_and_taken_off() {
    assert_eq!(
        kinds(
            "- [ ] Book venue @blocked-by(t-aaaa)\n",
            "- [ ] Book venue @blocked-by(t-bbbb) @blocked-by(t-bbbb)\n"
        ),
        [
            "BlockerAdded Book venue <t-bbbb",
            "BlockerRemoved Book venue <t-aaaa"
        ]
    );
}

#[test]
fn r_3_3_95_the_due_date_set_moved_and_removed() {
    assert_eq!(
        kinds("- [ ] Draft copy\n", "- [ ] Draft copy @due(2026-12-04)\n"),
        ["Due Draft copy =2026-12-04"]
    );
    assert_eq!(
        kinds(
            "- [ ] Draft copy @due(2026-12-04)\n",
            "- [ ] Draft copy @due(2026-12-11)\n"
        ),
        ["Due Draft copy =2026-12-11"]
    );
    assert_eq!(
        kinds("- [ ] Draft copy @due(2026-12-04)\n", "- [ ] Draft copy\n"),
        ["Due Draft copy"]
    );
}

#[test]
fn r_3_3_95_an_outcome_written_or_changed() {
    let open = "- [ ] Which venue?\n";
    let done = "- [x] Which venue?\n  Outcome: the barn\n";
    assert_eq!(
        kinds(open, done),
        ["Completed Which venue?", "Outcome Which venue?"]
    );
    let changed = "- [x] Which venue?\n  Outcome: the mill\n";
    assert_eq!(kinds(done, changed), ["Outcome Which venue?"]);
    // Taking the Outcome away is an edit, not an Outcome.
    assert_eq!(kinds(done, "- [x] Which venue?\n"), ["Edited Which venue?"]);
}

#[test]
fn r_3_3_95_edited_only_when_nothing_else_names_the_change() {
    assert_eq!(
        kinds(
            "- [ ] Pick hosting @id(t-aaaa)\n",
            "- [ ] Pick a host @id(t-aaaa)\n"
        ),
        ["Edited Pick a host"]
    );
    assert_eq!(
        kinds(
            "- [ ] Pick hosting\n  notes\n",
            "- [ ] Pick hosting\n  more notes\n"
        ),
        ["Edited Pick hosting"]
    );
    // A completion that also renames is the completion.
    assert_eq!(
        kinds(
            "- [ ] Pick hosting @id(t-aaaa)\n",
            "- [x] Pick a host @id(t-aaaa)\n"
        ),
        ["Completed Pick a host"]
    );
    // Moving a task unchanged is no event.
    assert_eq!(
        kinds("- [ ] A\n- [ ] B\n", "- [ ] B\n- [ ] A\n"),
        Vec::<String>::new()
    );
}

#[test]
fn r_3_3_95_created_tasks_carry_their_fields_and_removed_ones_their_old_title() {
    let after = "# Plan\n\n- [x] Pick hosting @assign(agent:claude) @blocked-by(t-aaaa) @due(2026-12-01)\n  Outcome: Fly\n- [-] Old idea\n";
    assert_eq!(
        show(&ev(Some("# Plan\n"), Some(after))),
        [
            "Created Pick hosting",
            "Completed Pick hosting",
            "Assigned Pick hosting =agent:claude",
            "BlockerAdded Pick hosting <t-aaaa",
            "Due Pick hosting =2026-12-01",
            "Outcome Pick hosting",
            "Created Old idea",
            "Cancelled Old idea",
        ]
    );
    assert_eq!(
        show(&ev(Some("- [ ] Gone @id(t-cccc)\n"), None)),
        ["Removed Gone"]
    );
    let removed = &ev(Some("- [ ] Gone @id(t-cccc)\n"), Some(""))[0];
    assert_eq!(removed.task.as_deref(), Some("t-cccc"));
}

#[test]
fn r_3_3_95_context_given_lists_the_bullets_added() {
    // R-3.3.95, context-packs.md §3.7: the bullets added to a task's Context list, not those
    // already there; a created task with a list gets them all.
    let before = "- [ ] Draft shortlist @id(t-aaaa)\n  Context:\n    - [[Venues]]\n";
    let after = "- [ ] Draft shortlist @id(t-aaaa)\n  Context:\n    - [[Venues]]\n    - [[Budget]] \u{2014} the cap\n    - Call before noon\n";
    let out = ev(Some(before), Some(after));
    assert_eq!(show(&out), ["Context Draft shortlist"]);
    assert_eq!(
        out[0].context,
        ["[[Budget]] \u{2014} the cap", "Call before noon"]
    );
    let created = ev(Some(""), Some(before));
    assert_eq!(
        show(&created),
        ["Created Draft shortlist", "Context Draft shortlist"]
    );
    assert_eq!(created[1].context, ["[[Venues]]"]);
    // Taking a bullet off is an edit.
    assert_eq!(kinds(after, before), ["Edited Draft shortlist"]);
}

#[test]
fn r_3_3_95_tasks_match_as_the_merge_matches_them() {
    // R-3.4.3: a task that gains an id is the same task; a renamed one in the same section by
    // a similar title too.
    assert_eq!(
        kinds("- [ ] Pick hosting\n", "- [ ] Pick hosting @id(t-aaaa)\n"),
        ["Edited Pick hosting"]
    );
    assert_eq!(
        kinds(
            "## A\n- [ ] Pick the hosting\n",
            "## A\n- [x] Pick the hostings\n"
        ),
        ["Completed Pick the hostings"]
    );
    // Different ids are different tasks.
    assert_eq!(
        kinds("- [ ] Same @id(t-aaaa)\n", "- [ ] Same @id(t-bbbb)\n"),
        ["Created Same", "Removed Same"]
    );
}

#[test]
fn r_3_3_95_a_claim_note_comes_first_without_a_diff() {
    let claim = ClaimNote {
        task: TaskId::parse("t-aaaa").unwrap(),
        action: ClaimAction::Claim,
        by: Some("agent:claude".into()),
        instance: None,
        assigned: false,
    };
    let before = "- [ ] Venue @id(t-aaaa)\n";
    let after = "- [ ] Venue @id(t-aaaa) @hold(agent:claude 2026-11-30T10:00Z)\n";
    let out = events(
        &p("N.md"),
        Version::Text(before),
        Version::Text(after),
        Some(&claim),
    );
    assert_eq!(out[0].kind, EventKind::Claimed);
    assert_eq!(out[0].title, "Venue");
    assert_eq!(out[0].task.as_deref(), Some("t-aaaa"));
    // Unreadable versions still give the claim, with no title.
    let release = ClaimNote {
        action: ClaimAction::Release,
        ..claim
    };
    let out = events(
        &p("N.md"),
        Version::Unknown,
        Version::Text(after),
        Some(&release),
    );
    assert_eq!(show(&out), ["Released "]);
}

#[test]
fn r_3_3_95_no_task_events_for_files_that_are_not_notes_or_cannot_be_read() {
    let task = "- [ ] Looks like a task\n";
    assert_eq!(
        events(&p("data.txt"), Version::Absent, Version::Text(task), None),
        []
    );
    assert_eq!(
        events(&p("N.md"), Version::Unknown, Version::Text(task), None),
        []
    );
    assert_eq!(
        events(&p("N.md"), Version::Text(task), Version::Unknown, None),
        []
    );
    // The extension in any letter case is a note.
    assert_eq!(
        events(&p("N.MD"), Version::Absent, Version::Text(task), None).len(),
        1
    );
}

// --- The cache (R-3.3.96) ---

/// A note's text from task specs: (title index, status, assignee, due, blocker, outcome).
type TaskSpec = (u8, u8, Option<u8>, Option<u8>, Option<u8>, bool);

fn render(tasks: &[TaskSpec]) -> String {
    let mut s = String::from("# Plan\n\n");
    for &(title, status, assign, due, blocker, outcome) in tasks {
        let mark = [' ', 'x', '-'][usize::from(status % 3)];
        let _ = write!(s, "- [{mark}] Task number {title}");
        if let Some(a) = assign {
            let _ = write!(
                s,
                " @assign({})",
                ["sam", "agent:claude", "ann"][usize::from(a % 3)]
            );
        }
        if let Some(d) = due {
            let _ = write!(s, " @due(2026-12-{:02})", 1 + d % 28);
        }
        if let Some(b) = blocker {
            let _ = write!(s, " @blocked-by(t-{:04x})", u16::from(b) + 0xa000);
        }
        s.push('\n');
        if outcome {
            let _ = writeln!(s, "  Outcome: answer {title}");
        }
    }
    s
}

fn spec() -> impl Strategy<Value = TaskSpec> {
    (
        0..12u8,
        0..3u8,
        proptest::option::of(0..3u8),
        proptest::option::of(0..28u8),
        proptest::option::of(0..4u8),
        any::<bool>(),
    )
}

/// Writes each version of `Note.md` in turn as a change, a minute apart from `start`, and
/// returns the history and its records.
fn history_of(
    versions: &[Option<String>],
    start: &str,
) -> (Arc<MemoryFs>, History, Vec<ChangeRecord>) {
    let fs = Arc::new(MemoryFs::new());
    let history = History::new(fs.clone());
    let start: Timestamp = start.parse().unwrap();
    let mut prev: Option<ContentHash> = None;
    for (n, v) in versions.iter().enumerate() {
        let after = v
            .as_ref()
            .map(|t| history.store_blob(t.as_bytes()).unwrap());
        if prev.is_none() && after.is_none() {
            continue;
        }
        let time = start + SignedDuration::from_mins(i64::try_from(n).unwrap());
        history
            .append(&ChangeRecord {
                id: ChangeId::new(time, n as u64),
                time,
                actor: Actor::Agent("claude".into()),
                op: ChangeOp::between(prev.as_ref(), after.as_ref()),
                path: p("Note.md"),
                from: None,
                before: prev,
                after,
                undoes: None,
                restores: None,
                merged: 0,
                merge: None,
                conflicts: Vec::new(),
                claim: None,
                agent: None,
                coauthors: Vec::new(),
                session: None,
                extra: BTreeMap::new(),
            })
            .unwrap();
        prev = after;
    }
    let records = history.records().unwrap();
    (fs, history, records)
}

/// The activity recomputed from the records' versions alone (the pure function).
fn recomputed(versions: &[Option<String>], records: &[ChangeRecord]) -> Vec<Vec<TaskEvent>> {
    let text = |h: Option<&ContentHash>| match h {
        None => Read::Absent,
        Some(h) => versions
            .iter()
            .flatten()
            .find(|t| ContentHash::of(t.as_bytes()) == *h)
            .map_or(Read::Unknown, |t| Read::Text(t.clone())),
    };
    records
        .iter()
        .map(|r| {
            let (b, a) = (text(r.before.as_ref()), text(r.after.as_ref()));
            events(&r.path, b.as_version(), a.as_version(), None)
        })
        .collect()
}

/// The cache files of the records' days that exist, in day order (`Fs::list` leaves out
/// `.allmend/local/`, R-3.3.1).
fn activity_files(fs: &MemoryFs, records: &[ChangeRecord]) -> Vec<VaultPath> {
    let mut days: Vec<String> = records.iter().map(day_of).collect();
    days.sort();
    days.dedup();
    days.iter()
        .filter_map(|d| day_path(d))
        .filter(|f| fs.exists(f).unwrap())
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// R-3.3.95: a version against itself does nothing.
    #[test]
    fn r_3_3_95_the_same_version_gives_no_events(tasks in proptest::collection::vec(spec(), 0..8)) {
        let text = render(&tasks);
        prop_assert!(ev(Some(&text), Some(&text)).is_empty());
    }

    /// R-3.3.95: a created note creates each of its tasks, a deleted one removes each.
    #[test]
    fn r_3_3_95_created_and_removed_mirror_each_other(tasks in proptest::collection::vec(spec(), 0..8)) {
        let text = render(&tasks);
        let n = ParsedNote::parse(p("Note.md"), &text).tasks.len();
        let count = |e: &[TaskEvent], k| e.iter().filter(|e| e.kind == k).count();
        prop_assert_eq!(count(&ev(None, Some(&text)), EventKind::Created), n);
        let gone = ev(Some(&text), None);
        prop_assert_eq!(count(&gone, EventKind::Removed), n);
        prop_assert_eq!(gone.len(), n);
    }

    /// R-3.3.96: whatever the edits, the cache (cold, warm, damaged, from older rules, or
    /// deleted) gives what recomputing from history gives.
    #[test]
    fn r_3_3_96_the_cache_equals_a_recomputation(
        notes in proptest::collection::vec(
            proptest::option::of(proptest::collection::vec(spec(), 0..6)), 1..10),
        garbage in proptest::collection::vec(any::<u8>(), 0..40),
    ) {
        let versions: Vec<Option<String>> = notes.iter().map(|n| n.as_deref().map(render)).collect();
        // Across midnight, so two days' files are written.
        let (fs, history, records) = history_of(&versions, "2026-11-30T23:55:00Z");
        let want = recomputed(&versions, &records);
        prop_assert_eq!(&history.activity(&records), &want, "cold");
        prop_assert_eq!(&history.activity(&records), &want, "warm");
        // Another process reads the files the first wrote.
        let other = History::new(fs.clone());
        prop_assert_eq!(&other.activity(&records), &want, "from the files");
        // Damage and older rules count for nothing.
        for f in activity_files(&fs, &records) {
            let mut bytes = fs.read(&f).unwrap().unwrap();
            let stale = String::from_utf8(bytes.clone()).unwrap()
                .replace(&format!("\"v\":{RULES_VERSION}"), "\"v\":0")
                .replace("\"kind\":\"", "\"kind\":\"x");
            bytes.extend_from_slice(&garbage);
            bytes.push(b'\n');
            fs.write_atomic(&f, &[stale.as_bytes(), &bytes].concat()).unwrap();
        }
        let damaged = History::new(fs.clone());
        prop_assert_eq!(&damaged.activity(&records), &want, "damaged");
        for f in activity_files(&fs, &records) {
            fs.remove(&f).unwrap();
        }
        let fresh = History::new(fs.clone());
        prop_assert_eq!(&fresh.activity(&records), &want, "deleted");
    }
}

#[test]
fn r_3_3_96_one_file_per_utc_day_with_one_line_per_record() {
    let versions = vec![
        Some("- [ ] A\n".to_owned()),
        Some("- [x] A\n".to_owned()),
        Some("- [x] A\n- [ ] B\n".to_owned()),
    ];
    let (fs, history, records) = history_of(&versions, "2026-11-30T23:59:00Z");
    let out = history.activity(&records);
    assert_eq!(show(&out[1]), ["Completed A"]);
    let files = activity_files(&fs, &records);
    assert_eq!(
        files,
        [
            p(".allmend/local/activity/2026-11-30.jsonl"),
            p(".allmend/local/activity/2026-12-01.jsonl")
        ]
    );
    let day2 = String::from_utf8(fs.read(&files[1]).unwrap().unwrap()).unwrap();
    assert_eq!(day2.lines().count(), 2);
    assert!(day2.contains("\"kind\":\"created\""), "{day2}");
    // Asked again, nothing more is appended.
    let _ = history.activity(&records);
    let again = String::from_utf8(fs.read(&files[1]).unwrap().unwrap()).unwrap();
    assert_eq!(again, day2);
}

#[test]
fn r_3_3_96_a_missing_blob_gives_no_task_events_and_is_no_error() {
    let versions = vec![Some("- [ ] A\n".to_owned()), Some("- [x] A\n".to_owned())];
    let (fs, history, records) = history_of(&versions, "2026-11-30T10:00:00Z");
    fs.remove(&crate::history::blob_path(
        records[1].after.as_ref().unwrap(),
    ))
    .unwrap();
    let out = history.activity(&records);
    assert_eq!(show(&out[0]), ["Created A"]);
    assert_eq!(out[1], []);
}

#[test]
fn r_3_3_96_a_version_that_fails_to_read_once_is_not_cached() {
    let versions = vec![Some("- [ ] A\n".to_owned()), Some("- [x] A\n".to_owned())];
    let (fs, history, records) = history_of(&versions, "2026-11-30T10:00:00Z");
    let blob = crate::history::blob_path(records[1].after.as_ref().unwrap());
    let bytes = fs.read(&blob).unwrap().unwrap();
    fs.remove(&blob).unwrap();
    assert_eq!(history.activity(&records)[1], []);
    // The blob reads again: the same process and another one both give the real events.
    fs.write_atomic(&blob, &bytes).unwrap();
    assert_eq!(show(&history.activity(&records)[1]), ["Completed A"]);
    assert_eq!(
        show(&History::new(fs.clone()).activity(&records)[1]),
        ["Completed A"]
    );
}

#[test]
fn r_3_3_96_a_compacted_record_gives_the_events_of_its_whole_day() {
    let versions = vec![
        Some("- [ ] A\n- [ ] B\n".to_owned()),
        Some("- [x] A\n- [ ] B\n".to_owned()),
        Some("- [x] A\n- [ ] B @due(2026-12-01)\n".to_owned()),
    ];
    let (fs, history, records) = history_of(&versions, "2026-10-01T10:00:00Z");
    // Cached one by one first.
    assert_eq!(history.activity(&records).len(), 3);
    let report = history
        .compact(
            "2026-11-30T10:00:00Z".parse().unwrap(),
            &Retention::default(),
        )
        .unwrap();
    assert!(report.records_after < report.records_before, "{report:?}");
    let merged = History::new(fs.clone()).records().unwrap();
    assert_eq!(merged.len(), 1);
    // From nothing to the last version: the old lines no longer count.
    assert_eq!(
        show(&history.activity(&merged)[0]),
        ["Created A", "Completed A", "Created B", "Due B =2026-12-01"]
    );
}

/// A week of one agent: 5,000 changes over 50 notes of 40 tasks, in a fresh history.
fn agent_week() -> (Arc<MemoryFs>, Vec<ChangeRecord>) {
    let fs = Arc::new(MemoryFs::new());
    let history = History::new(fs.clone());
    let start: Timestamp = "2026-11-23T08:00:00Z".parse().unwrap();
    let mut notes: Vec<Vec<TaskSpec>> = (0..50u8)
        .map(|n| {
            (0..40u8)
                .map(|t| (t, 0, Some(n % 3), None, None, false))
                .collect()
        })
        .collect();
    let mut prev: Vec<Option<ContentHash>> = vec![None; 50];
    for i in 0..5_000u32 {
        let n = (i % 50) as usize;
        let t = ((i / 50) % 40) as usize;
        let task = &mut notes[n][t];
        task.1 = (task.1 + 1) % 3;
        task.3 = Some(u8::try_from(i % 28).unwrap());
        let text = render(&notes[n]);
        let after = history.store_blob(text.as_bytes()).unwrap();
        let time = start + SignedDuration::from_secs(i64::from(i) * 120);
        let path = p(&format!("Notes/Note {n}.md"));
        history
            .append(&ChangeRecord::test_write(
                time,
                u64::from(i),
                Actor::Agent("claude".into()),
                path,
                prev[n],
                after,
            ))
            .unwrap();
        prev[n] = Some(after);
    }
    let records = history.records().unwrap();
    assert_eq!(records.len(), 5_000);
    (fs, records)
}

fn completions(all: &[Vec<TaskEvent>]) -> usize {
    all.iter()
        .flatten()
        .filter(|e| e.kind == EventKind::Completed)
        .count()
}

/// R-3.3.96: a week of one agent is counted the same cold (parsing each version), warm (from
/// the day files another process wrote) and again (from the days read). Its timings are the
/// release benchmark below: timed here, in the parallel, instrumented debug run, they measured
/// the machine (8.7 s against 20 times the budget on 2026-12-03; SPEC R-3.6.154).
#[test]
fn r_3_3_96_a_week_of_one_agent_counts_the_same_cold_and_warm() {
    let (fs, records) = agent_week();
    let done = completions(&History::new(fs.clone()).activity(&records));
    assert!(done > 1_000, "{done}");
    let warm = History::new(fs.clone());
    assert_eq!(completions(&warm.activity(&records)), done);
    assert_eq!(completions(&warm.activity(&records)), done);
}

/// R-3.3.96's budget: a week of one agent, 5,000 changes over 50 notes of 40 tasks, computed and
/// counted under 400 ms cold and 20 ms warm in a release build. Cold is bound by parsing each
/// version once (about 210 ms of the 307 ms measured on 2026-11-30). Run by `make scale`: a
/// release build, one test at a time; the cold and the warm runs each judged by the best of 3,
/// since a busy machine only ever adds time (decision
/// 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_3_96_a_week_of_one_agent_within_budget() {
    // Cold: the first call of a fresh history, which writes the day files, so each of the 3 tries
    // has a history of its own (the same week built anew); the best is judged. The last one's
    // files serve the warm runs.
    let mut colds = Vec::new();
    let mut last = None;
    for _ in 0..3 {
        let (fs, records) = agent_week();
        let cold = History::new(fs.clone());
        let t0 = Instant::now();
        let done = completions(&cold.activity(&records));
        colds.push(t0.elapsed().as_millis());
        assert!(done > 1_000, "{done}");
        if let Some((_, _, before)) = &last {
            assert_eq!(done, *before);
        }
        last = Some((fs, records, done));
    }
    let (fs, records, done) = last.expect("three cold tries");
    let cold_ms = colds.iter().copied().min().unwrap_or(u128::MAX);

    // Warm: another process, the cache files written: its first call reads the day files. Each
    // of the 3 tries is a new process's first call; the best is judged.
    let mut warm_ms = u128::MAX;
    let mut again_ms = u128::MAX;
    for _ in 0..3 {
        let warm = History::new(fs.clone());
        let t1 = Instant::now();
        assert_eq!(completions(&warm.activity(&records)), done);
        warm_ms = warm_ms.min(t1.elapsed().as_millis());
        // And again in that process, from the days it has read.
        let t2 = Instant::now();
        assert_eq!(completions(&warm.activity(&records)), done);
        again_ms = again_ms.min(t2.elapsed().as_millis());
    }

    eprintln!(
        "perf: activity of 5,000 changes: cold {colds:?} ms (best {cold_ms}), best warm {warm_ms} ms, best again {again_ms} ms"
    );
    let ms = |n: u128| std::time::Duration::from_millis(u64::try_from(n).unwrap_or(u64::MAX));
    test_support::bench::within(
        "activity cold",
        ms(cold_ms),
        std::time::Duration::from_millis(400),
    );
    test_support::bench::within(
        "activity warm",
        ms(warm_ms),
        std::time::Duration::from_millis(20),
    );
    test_support::bench::within(
        "activity again",
        ms(again_ms),
        std::time::Duration::from_millis(20),
    );
}
