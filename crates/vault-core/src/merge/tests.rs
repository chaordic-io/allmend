// SPDX-License-Identifier: AGPL-3.0-or-later
//! Golden cases for each merge rule (R-3.4.1 to R-3.4.16). The property tests are in
//! `tests/sync/`, but for the one on blockers, which is next to its golden case.
#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use super::*;
use crate::paths::VaultPath;

fn ctx_at(local: &str, remote: &str) -> MergeContext {
    MergeContext {
        path: VaultPath::new("notes/Plan.md").unwrap(),
        local: SideInfo {
            actor: "Laptop".into(),
            at: local.parse().unwrap(),
        },
        remote: SideInfo {
            actor: "Sam's phone".into(),
            at: remote.parse().unwrap(),
        },
        time_zone: jiff::tz::TimeZone::UTC,
    }
}

/// Local edited at 10:00, remote at 14:02: remote is the later edit.
fn ctx() -> MergeContext {
    ctx_at("2026-11-25T10:00:00Z", "2026-11-25T14:02:00Z")
}

fn m(base: &str, local: &str, remote: &str) -> MergeResult {
    merge3(base, local, remote, &ctx())
}

const LABEL: &str = "> [!conflict] Remote version — Sam's phone, 2026-11-25 14:02";

#[test]
fn r_3_4_1_one_side_unchanged_gives_the_other_byte_for_byte() {
    // R-3.4.1
    let base = "# Plan\r\n\r\n- [ ] a @id(t-aaaa)\r\n";
    let edited = "# Plan\n\n- [x]   a @id(t-aaaa)   \r\nodd\rline";
    assert_eq!(m(base, edited, base).text, edited);
    assert_eq!(m(base, base, edited).text, edited);
    assert_eq!(m(base, edited, edited).text, edited);
    assert_eq!(m(base, base, base).text, base);
    let r = m(base, edited, base);
    assert!(!r.has_conflicts());
    assert_eq!(r.stats, MergeStats::default());
}

#[test]
fn r_3_4_2_disjoint_edits_keep_untouched_bytes() {
    // R-3.4.2
    let base = "one\r\ntwo\r\nthree\r\nfour\r\nfive";
    let local = "ONE\ntwo\r\nthree\r\nfour\r\nfive";
    let remote = "one\r\ntwo\r\nthree\r\nfour\r\nFIVE\r\nsix\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, "ONE\ntwo\r\nthree\r\nfour\r\nFIVE\r\nsix\n");
    assert_eq!((r.stats.local_hunks, r.stats.remote_hunks), (1, 1));
    // A last line without terminator gets one when something follows it.
    let r = m("a\nb", "a\nb\nc", "z\nb");
    assert_eq!(r.text, "z\nb\nc");
}

#[test]
fn r_3_4_3_tasks_match_by_id_across_moves() {
    // R-3.4.3
    let base = "- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n- [ ] c @id(t-cccc)\n";
    let local = "- [ ] c @id(t-cccc)\n- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n";
    let remote =
        "- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n- [x] c @id(t-cccc) @done(2026-11-25)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [x] c @id(t-cccc) @done(2026-11-25)\n- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n"
    );
    assert!(!r.has_conflicts());
}

#[test]
fn r_3_4_3_tasks_without_id_match_by_similar_title_in_the_same_section() {
    // R-3.4.3
    let base = "# Shop\n- [ ] buy milk\n- [ ] call Bob\n";
    let local = "# Shop\n- [x] buy milk\n- [ ] call Bob\n";
    let remote = "# Shop\n- [ ] buy milk @due(2026-12-01)\n- [ ] call Bob\n";
    assert_eq!(
        m(base, local, remote).text,
        "# Shop\n- [x] buy milk @due(2026-12-01)\n- [ ] call Bob\n"
    );
    // A similar title (Dice >= 0.6) is the same task; field edits merge.
    let local = "# Shop\n- [ ] buy milk\n- [x] call Bob\n";
    let remote = "# Shop\n- [ ] buy milk\n- [ ] call Bobby @p(high)\n";
    assert_eq!(
        m(base, local, remote).text,
        "# Shop\n- [ ] buy milk\n- [x] call Bobby @p(high)\n"
    );
    assert!(doc::similarity("call Bob", "call Bobby") >= SIMILARITY_THRESHOLD);
    assert!(doc::similarity("call Bob", "water plants") < SIMILARITY_THRESHOLD);
    assert_eq!(doc::similarity("a", "b"), 0);
    assert_eq!(doc::similarity("Ab", "ab"), 1000);
}

#[test]
fn r_3_4_3_a_task_that_gains_an_id_is_still_matched() {
    // R-3.4.3
    let base = "- [ ] water plants\n";
    let local = "- [ ] water plants @id(t-wwww)\n";
    let remote = "- [x] water plants\n";
    assert_eq!(
        m(base, local, remote).text,
        "- [x] water plants @id(t-wwww)\n"
    );
    // Both sides add the same id to a new task: one task.
    let r = m(
        "",
        "- [ ] n @id(t-nnnn)\n",
        "- [ ] n @id(t-nnnn) @p(medium)\n",
    );
    assert_eq!(r.text, "- [ ] n @id(t-nnnn) @p(medium)\n");
}

#[test]
fn r_3_4_4_each_field_merges_on_its_own() {
    // R-3.4.4
    let base = "- [ ] Draft @due(2026-11-28) @p(low) @id(t-aaaa)\n";
    let local = "- [ ] Draft @due(2026-11-30) @p(low) @id(t-aaaa)\n";
    let remote = "- [x] Draft @due(2026-11-28) @p(high) @id(t-aaaa) @done(2026-11-25)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [x] Draft @due(2026-11-30) @p(high) @id(t-aaaa) @done(2026-11-25)\n"
    );
    assert_eq!(r.resolutions, []);
    // Merging is symmetric for disjoint field edits.
    assert_eq!(m(base, remote, local).text, r.text);
}

#[test]
fn r_3_4_5_completion_wins_over_reopen() {
    // R-3.4.5
    let base = "- [x] a @id(t-aaaa) @done(2026-11-20)\n";
    let local = "- [ ] a @id(t-aaaa)\n";
    let remote = "- [x] a @id(t-aaaa) @done(2026-11-24)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, remote);
    assert_eq!(r.resolutions.len(), 1);
    let f = &r.resolutions[0];
    assert_eq!(
        (f.field.as_str(), f.winner, f.rule),
        ("status", Side::Remote, WinnerRule::CompletionOverReopen)
    );
    assert_eq!(
        (f.kept.as_str(), f.lost.as_str()),
        ("[x] @done(2026-11-24)", "[ ]")
    );
    assert_eq!(f.task, "t-aaaa");
    // The reopen loses even when it is the later edit.
    let r = merge3(base, remote, local, &ctx());
    assert_eq!(r.text, remote);
    // Cancelling also closes the task.
    let cancelled = "- [-] a @id(t-aaaa) @cancelled(2026-11-21)\n";
    let base_open = "- [ ] a @id(t-aaaa) @p(high)\n";
    let reopened_edit = "- [ ] a @id(t-aaaa) @p(medium)\n";
    let r = m(base_open, cancelled, reopened_edit);
    assert_eq!(
        r.text,
        "- [-] a @id(t-aaaa) @p(medium) @cancelled(2026-11-21)\n"
    );
}

#[test]
fn r_3_4_5_the_later_done_wins() {
    // R-3.4.5
    let base = "- [ ] a @id(t-aaaa)\n";
    let local = "- [x] a @id(t-aaaa) @done(2026-11-26)\n";
    let remote = "- [x] a @id(t-aaaa) @done(2026-11-25)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, local);
    assert_eq!(r.resolutions[0].rule, WinnerRule::LaterDone);
    assert_eq!(r.resolutions[0].lost, "[x] @done(2026-11-25)");
    assert_eq!(merge3(base, remote, local, &ctx()).text, local);
    // A time on the same day counts.
    let l2 = "- [x] a @id(t-aaaa) @done(2026-11-25T09:00)\n";
    let r2 = "- [x] a @id(t-aaaa) @done(2026-11-25T18:00)\n";
    assert_eq!(m(base, l2, r2).text, r2);
    // Completion instants in UTC (R-3.1.46): the later instant wins, also against an offset
    // value, and a date-only completion loses to a stamped one of the same day.
    let l3 = "- [x] a @id(t-aaaa) @done(2026-11-25T16:52Z)\n";
    let r3 = "- [x] a @id(t-aaaa) @done(2026-11-25T18:00+02:00)\n";
    assert_eq!(m(base, l3, r3).text, l3);
    let r4 = "- [x] a @id(t-aaaa) @done(2026-11-25)\n";
    assert_eq!(m(base, r4, l3).text, l3);
    assert_eq!(m(base, l3, r4).text, l3);
    // Done against cancelled: the later edit decides.
    let c = "- [-] a @id(t-aaaa) @cancelled(2026-11-25)\n";
    let r = m(base, local, c);
    assert_eq!(r.text, c);
    assert_eq!(r.resolutions[0].rule, WinnerRule::LaterEdit);
}

/// Each field a rule decided: its name, the kept and the lost value.
fn resolved(r: &MergeResult) -> Vec<(&str, &str, &str)> {
    r.resolutions
        .iter()
        .map(|f| (f.field.as_str(), f.kept.as_str(), f.lost.as_str()))
        .collect()
}

#[test]
fn r_3_4_6_a_status_clash_goes_to_the_later_edit_and_is_reported_as_at_status() {
    // R-3.4.6, R-3.1.65: `@status` is single-valued like `@due`; its resolution is named
    // `@status`, apart from the checkbox's `status` (R-3.4.5).
    let base = "- [ ] a @status(Waiting) @id(t-aaaa)\n";
    let local = "- [ ] a @status(Blocked) @id(t-aaaa)\n";
    let remote = "- [ ] a @status(In progress) @id(t-aaaa)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, remote);
    let fields = resolved(&r);
    assert_eq!(
        fields,
        [("@status", " @status(In progress)", " @status(Blocked)")]
    );
    // One side sets it, the other completes: both are kept, the status then ignored
    // (R-3.1.65); nothing is lost.
    let done = "- [x] a @status(Waiting) @done(2026-11-25) @id(t-aaaa)\n";
    let r = m(base, done, remote);
    assert_eq!(
        r.text,
        "- [x] a @status(In progress) @done(2026-11-25) @id(t-aaaa)\n"
    );
}

#[test]
fn r_3_4_6_dates_and_priority_later_edit_wins_and_the_loser_is_reported() {
    // R-3.4.6
    let base = "- [ ] a @due(2026-11-28) @p(low) @id(t-aaaa)\n";
    let local = "- [ ] a @due(2026-11-29) @p(medium) @id(t-aaaa)\n";
    let remote = "- [ ] a @due(2026-12-05) @p(high) @id(t-aaaa)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, remote);
    let fields = resolved(&r);
    assert_eq!(
        fields,
        [
            ("due", " @due(2026-12-05)", " @due(2026-11-29)"),
            ("p", " @p(high)", " @p(medium)")
        ]
    );
    assert!(r.resolutions.iter().all(|f| f.winner == Side::Remote));
    // Local is later now.
    let r = merge3(
        base,
        local,
        remote,
        &ctx_at("2026-11-25T15:00:00Z", "2026-11-25T14:02:00Z"),
    );
    assert_eq!(r.text, local);
    // Same time: the higher value wins, whichever side it is on.
    let same = ctx_at("2026-11-25T14:00:00Z", "2026-11-25T14:00:00Z");
    let a = merge3(base, local, remote, &same).text;
    let b = merge3(base, remote, local, &same).text;
    assert_eq!(a, b);
    // A removed token against a changed one.
    let removed = "- [ ] a @p(low) @id(t-aaaa)\n";
    assert_eq!(m(base, removed, remote).text, remote);
    assert_eq!(
        merge3(base, remote, removed, &ctx()).text,
        "- [ ] a @p(high) @id(t-aaaa)\n"
    );
}

#[test]
fn r_3_4_6_indentation_clash_goes_to_the_later_edit() {
    // R-3.4.6
    let base = "- [ ] p @id(t-pppp)\n- [ ] a @id(t-aaaa)\n";
    let local = "- [ ] p @id(t-pppp)\n  - [ ] a @id(t-aaaa) @p(high)\n";
    let remote = "- [ ] p @id(t-pppp)\n    - [ ] a @id(t-aaaa) @p(high)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, remote);
    assert_eq!(r.resolutions[0].field, "indent");
}

#[test]
fn r_3_4_7_repeatable_and_unknown_tokens_merge_as_sets() {
    // R-3.4.7
    let base = "- [ ] a @assign(sam) @assign(kim) @x(1) @id(t-aaaa)\n";
    let local = "- [ ] a @assign(sam) @assign(lee) @x(1) @id(t-aaaa)\n";
    let remote = "- [ ] a @assign(kim) @assign(ana) @x(2) @id(t-aaaa)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [ ] a @assign(ana) @assign(lee) @x(2) @id(t-aaaa)\n"
    );
    assert_eq!(r.resolutions, []);
    let r = m(
        base,
        local,
        "- [ ] a @assign(sam) @assign(kim) @x(1) @y @id(t-aaaa)\n",
    );
    assert_eq!(
        r.text,
        "- [ ] a @assign(sam) @assign(lee) @x(1) @y @id(t-aaaa)\n"
    );
}

#[test]
fn r_3_4_7_blockers_merge_as_a_set() {
    // R-3.4.7, R-3.1.70: one side adds a blocker, the other removes another: both happen.
    let base = "- [ ] a @blocked-by(t-1111) @blocked-by(t-2222) @id(t-aaaa)\n";
    let local = "- [ ] a @blocked-by(t-1111) @blocked-by(t-2222) @blocked-by(t-3333) @id(t-aaaa)\n";
    let remote = "- [ ] a @blocked-by(t-2222) @id(t-aaaa)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [ ] a @blocked-by(t-2222) @blocked-by(t-3333) @id(t-aaaa)\n"
    );
    assert_eq!(r.resolutions, []);
}

proptest::proptest! {
    /// R-3.4.7, R-3.1.70: the merge never drops a blocker either side kept or added: every id
    /// in local or remote that neither side removed from the base, and every id a side added,
    /// is in the result, whatever else both sides changed on the line.
    #[test]
    fn r_3_4_7_the_merge_never_drops_a_blocker_id(
        base in proptest::collection::btree_set(0u8..6, 0..4),
        local in proptest::collection::btree_set(0u8..6, 0..4),
        remote in proptest::collection::btree_set(0u8..6, 0..4),
        local_title in proptest::bool::ANY,
        remote_p in proptest::bool::ANY,
    ) {
        let line = |title: &str, ids: &std::collections::BTreeSet<u8>, p: bool| {
            let mut l = format!("- [ ] {title}");
            for i in ids {
                l = format!("{l} @blocked-by(t-{i:04})");
            }
            if p {
                l.push_str(" @p(high)");
            }
            l.push_str(" @id(t-aaaa)\n");
            l
        };
        let b = line("Ship it", &base, false);
        let l = line(if local_title { "Ship it now" } else { "Ship it" }, &local, false);
        let r = line("Ship it", &remote, remote_p);
        let merged = m(&b, &l, &r);
        let task = crate::format::ParsedNote::parse(VaultPath::new("a.md").unwrap(), merged.text.clone());
        let got: std::collections::BTreeSet<String> = task.tasks[0].blocked_by().into_iter().map(str::to_owned).collect();
        let want: std::collections::BTreeSet<String> = local
            .iter()
            .chain(&remote)
            .filter(|i| (local.contains(i) && remote.contains(i)) || !base.contains(i))
            .map(|i| format!("t-{i:04}"))
            .collect();
        proptest::prop_assert_eq!(got, want, "{}", merged.text);
    }
}

#[test]
fn r_3_4_8_titles_merge_word_by_word() {
    // R-3.4.8
    let base = "- [ ] Write the report @id(t-aaaa)\n";
    let local = "- [ ] Write the final report @id(t-aaaa)\n";
    let remote = "- [ ] Write the report today @id(t-aaaa) @p(high)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [ ] Write the final report today @id(t-aaaa) @p(high)\n"
    );
    assert!(!r.has_conflicts());
}

#[test]
fn r_3_4_8_a_title_clash_keeps_both_in_a_callout_under_the_task() {
    // R-3.4.8, R-3.4.13
    let base = "- [ ] Call Bob @id(t-aaaa)\n  - [ ] sub @id(t-ssss)\n- [ ] next @id(t-nnnn)\n";
    let local = "- [ ] Call Robert @id(t-aaaa)\n  - [ ] sub @id(t-ssss)\n- [ ] next @id(t-nnnn)\n";
    let remote =
        "- [ ] Call Bobby @id(t-aaaa) @p(high)\n  - [ ] sub @id(t-ssss)\n- [ ] next @id(t-nnnn)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        format!(
            "- [ ] Call Robert @id(t-aaaa) @p(high)\n  {LABEL}\n  > - [ ] Call Bobby @id(t-aaaa) @p(high)\n\n  - [ ] sub @id(t-ssss)\n- [ ] next @id(t-nnnn)\n"
        )
    );
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].kind, ConflictKind::Title);
    assert_eq!(r.conflicts[0].line, 2);
    // The quoted line is not a task: the note still has each id once.
    let parsed = crate::format::ParsedNote::parse(VaultPath::new("n.md").unwrap(), r.text);
    let ids: Vec<String> = parsed
        .tasks
        .iter()
        .filter_map(|t| Some(t.id()?.to_string()))
        .collect();
    assert_eq!(ids, ["t-aaaa", "t-ssss", "t-nnnn"]);
}

#[test]
fn r_3_4_9_deleted_on_one_side_and_edited_on_the_other_is_kept() {
    // R-3.4.9
    let base = "- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n- [ ] c @id(t-cccc)\n";
    let local = "- [ ] a @id(t-aaaa)\n- [ ] c @id(t-cccc)\n";
    let remote = "- [ ] a @id(t-aaaa)\n- [x] b @id(t-bbbb)\n- [ ] c @id(t-cccc)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, remote);
    assert_eq!(r.kept_edits.len(), 1);
    assert_eq!(r.kept_edits[0].deleted_by, Side::Local);
    assert_eq!(m(base, remote, local).text, remote);
    // A deletion of an untouched task stands.
    let r = m(
        base,
        local,
        "- [ ] a @id(t-aaaa) @p(high)\n- [ ] b @id(t-bbbb)\n- [ ] c @id(t-cccc)\n",
    );
    assert_eq!(
        r.text,
        "- [ ] a @id(t-aaaa) @p(high)\n- [ ] c @id(t-cccc)\n"
    );
}

#[test]
fn r_3_4_14_deleting_a_task_line_keeps_the_lines_the_deleting_side_kept_under_it() {
    // R-3.4.14 (E13): the remote deletes only the line of `book draft w1x21` and adds a due date
    // to `milk w1x23` under it, while the local moves the tasks after it. The merge dropped the
    // deleted task's whole subtree, edit included (found by
    // r_3_4_14_no_text_is_lost_with_raw_line_edits, seed 4010528789848906663).
    let base = include_str!("golden/delete-task-line/base.md");
    let local = include_str!("golden/delete-task-line/local.md");
    let remote = include_str!("golden/delete-task-line/remote.md");
    for r in [m(base, local, remote), m(base, remote, local)] {
        assert!(r.text.contains("    milk bug w1x22\n"), "{}", r.text);
        assert!(
            r.text
                .contains("- [ ] milk w1x23 @assign(sam) @due(2026-12-04)"),
            "{}",
            r.text
        );
        assert!(!r.text.contains("@id(t-1014)"), "{}", r.text);
    }
}

#[test]
fn r_3_1_4_a_merge_keeps_a_leading_byte_order_mark() {
    // R-3.1.4 (docs/decisions/2026-11-27-a-leading-byte-order-mark-is-invisible.md): edits keep
    // the BOM; it belongs to no line, so the line merge used to drop it.
    let (base, local, remote) = (
        "\u{FEFF}# A\nx\n",
        "\u{FEFF}# A\nx\ny\n",
        "\u{FEFF}# B\nx\n",
    );
    for r in [m(base, local, remote), m(base, remote, local)] {
        assert_eq!(r.text, "\u{FEFF}# B\nx\ny\n");
    }
    // Undoing local's `y` on a head that also has remote's heading.
    let r = undo3(base, local, "\u{FEFF}# B\nx\ny\n", &ctx());
    assert_eq!(r.text, "\u{FEFF}# B\nx\n");
    // A side that added or removed it wins, as for any field.
    assert_eq!(
        m("# A\nx\n", "\u{FEFF}# A\nx\ny\n", "# B\nx\n").text,
        "\u{FEFF}# B\nx\ny\n"
    );
    assert_eq!(m(base, "# A\nx\ny\n", remote).text, "# B\nx\ny\n");
}

#[test]
fn r_3_4_9_a_task_moved_unchanged_and_deleted_whole_stays_deleted() {
    // R-3.4.9: a deletion of something the other side did not edit stands. Local moved task p
    // with its note below q, unchanged; remote deleted p and its note. The note used to come
    // back under q.
    both_ways_clean(
        "- [ ] p @id(t-aaaa)\n  note\n- [ ] q @id(t-bbbb)\n",
        "- [ ] q @id(t-bbbb)\n- [ ] p @id(t-aaaa)\n  note\n",
        "- [ ] q @id(t-bbbb)\n",
        "- [ ] q @id(t-bbbb)\n",
    );
}

/// Merges both ways and checks that the result is `expected` with nothing reported as kept.
fn both_ways_clean(base: &str, a: &str, b: &str, expected: &str) {
    for (local, remote) in [(a, b), (b, a)] {
        let r = m(base, local, remote);
        assert_eq!(r.text, expected, "local:\n{local}\nremote:\n{remote}");
        assert!(r.kept_edits.is_empty(), "{:?}", r.kept_edits);
        assert!(!r.has_conflicts());
    }
}

#[test]
fn r_3_4_9_a_deleted_task_stays_deleted_when_the_other_side_inserts_next_to_it() {
    // R-3.4.9: regression, the inserting side's whole stretch used to be kept, task a with it.
    both_ways_clean(
        "- [ ] a @id(t-aaaa)\n- [ ] c @id(t-cccc)\n",
        "- [ ] c @id(t-cccc)\n",
        "- [ ] a @id(t-aaaa)\n- [ ] new @id(t-nnnn)\n- [ ] c @id(t-cccc)\n",
        "- [ ] new @id(t-nnnn)\n- [ ] c @id(t-cccc)\n",
    );
    // Plain lines the inserting side left alone stay deleted too.
    both_ways_clean("x\ny\nz\n", "z\n", "x\ny\nnew\nz\n", "new\nz\n");
}

#[test]
fn r_3_4_11_a_deleted_key_stays_deleted_when_the_other_side_adds_one_next_to_it() {
    // R-3.4.11: regression, the removed key `b` used to come back.
    both_ways_clean(
        "---\na: 1\nb: 1\n---\nbody\n",
        "---\na: 1\n---\nbody\n",
        "---\na: 1\nb: 1\nd: 1\n---\nbody\n",
        "---\na: 1\nd: 1\n---\nbody\n",
    );
    // A key replaced on one side and kept next to an added key on the other: the
    // replacement and the addition, not the removed key (the distinct-keys union).
    both_ways_clean(
        "---\na: 1\nb: 1\n---\nbody\n",
        "---\na: 1\nc: 1\n---\nbody\n",
        "---\na: 1\nb: 1\nd: 1\n---\nbody\n",
        "---\na: 1\nc: 1\nd: 1\n---\nbody\n",
    );
}

#[test]
fn r_3_4_9_of_two_adjacent_deleted_tasks_only_the_edited_one_is_kept() {
    // R-3.4.9
    let base =
        "- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n- [ ] c @id(t-cccc)\n- [ ] d @id(t-dddd)\n";
    let local = "- [ ] a @id(t-aaaa)\n- [ ] d @id(t-dddd)\n";
    let remote =
        "- [ ] a @id(t-aaaa)\n- [x] b @id(t-bbbb)\n- [ ] c @id(t-cccc)\n- [ ] d @id(t-dddd)\n";
    let expected = "- [ ] a @id(t-aaaa)\n- [x] b @id(t-bbbb)\n- [ ] d @id(t-dddd)\n";
    for (l, r, deleted_by) in [(local, remote, Side::Local), (remote, local, Side::Remote)] {
        let out = m(base, l, r);
        assert_eq!(out.text, expected);
        assert!(!out.text.contains("t-cccc"));
        assert_eq!(out.kept_edits.len(), 1);
        assert_eq!(out.kept_edits[0].deleted_by, deleted_by);
        assert_eq!(out.kept_edits[0].text, "- [x] b @id(t-bbbb)\n");
    }
}

#[test]
fn r_3_4_9_deleted_and_edited_inside_a_wider_change_keeps_the_subtree() {
    // R-3.4.9
    let base = "intro\n- [ ] a @id(t-aaaa)\n  - [ ] s @id(t-ssss)\n  note\nend\n";
    let local = "INTRO\nend\n";
    let remote = "intro\n- [ ] a @id(t-aaaa)\n  - [x] s @id(t-ssss)\n  note\nend\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [ ] a @id(t-aaaa)\n  - [x] s @id(t-ssss)\n  note\nINTRO\nend\n"
    );
    assert!(!r.has_conflicts());
    assert_eq!(r.kept_edits[0].deleted_by, Side::Local);
}

#[test]
fn r_3_4_9_moves_follow_the_side_that_moved() {
    // R-3.4.9
    let base = "# A\n- [ ] t @id(t-tttt)\n  desc\n# B\n- [ ] u @id(t-uuuu)\n";
    let local = "# A\n# B\n- [ ] u @id(t-uuuu)\n- [ ] t @id(t-tttt)\n  desc\n";
    let remote = "# A\n- [ ] t @id(t-tttt) @due(2026-12-01)\n  desc\n# B\n- [x] u @id(t-uuuu)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "# A\n# B\n- [x] u @id(t-uuuu)\n- [ ] t @id(t-tttt) @due(2026-12-01)\n  desc\n"
    );
    assert!(!r.has_conflicts());
    assert_eq!(merge3(base, remote, local, &ctx()).text, r.text);
}

#[test]
fn r_3_4_10_non_task_text_merges_by_lines() {
    // R-3.4.10
    let base = "# T\n\npara one\n\npara two\n";
    // Both append at the end: both kept, in content order whichever side is local.
    let a = m(
        base,
        "# T\n\npara one\n\npara two\nlocal end\n",
        "# T\n\npara one\n\npara two\nremote end\n",
    );
    assert_eq!(
        a.text,
        "# T\n\npara one\n\npara two\nlocal end\nremote end\n"
    );
    let b = m(
        base,
        "# T\n\npara one\n\npara two\nremote end\n",
        "# T\n\npara one\n\npara two\nlocal end\n",
    );
    assert_eq!(a.text, b.text);
    assert_eq!(a.stats.unions, 1);
    // The same change on both sides once.
    let same = "# T\n\npara 1\n\npara two\n";
    let r = m(base, &format!("{same}x\n"), &format!("{same}y\n"));
    assert_eq!(r.text, format!("{same}x\ny\n"));
    // One side's text containing the other's: the longer one.
    let r = m(
        base,
        "# T\n\nnew\n\npara two\n",
        "# T\n\nnew\nmore\n\npara two\n",
    );
    assert_eq!(r.text, "# T\n\nnew\nmore\n\npara two\n");
}

#[test]
fn r_3_4_10_and_13_a_clash_becomes_a_callout_at_the_hunk() {
    // R-3.4.10, R-3.4.13
    let base = "# T\n\nOriginal paragraph.\nnext\n";
    let local = "# T\n\nMy paragraph.\nnext\n";
    let remote = "# T\n\nOriginal paragraph as Sam wrote it…\n\nwith a blank\nnext\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        format!(
            "# T\n\nMy paragraph.\n{LABEL}\n> Original paragraph as Sam wrote it…\n>\n> with a blank\n\nnext\n"
        )
    );
    assert_eq!(r.conflicts.len(), 1);
    let c = &r.conflicts[0];
    assert_eq!((c.kind, c.line), (ConflictKind::Text, 4));
    assert_eq!(c.local, "My paragraph.\n");
    assert_eq!(
        c.remote,
        "Original paragraph as Sam wrote it…\n\nwith a blank\n"
    );
    // Deleted on one side, edited on the other: the edit is kept without a callout.
    let r = m(base, "# T\n\nnext\n", remote);
    assert_eq!(r.text, remote);
    assert_eq!(r.kept_edits.len(), 1);
}

#[test]
fn r_3_4_13_callouts_are_separated_from_what_follows() {
    // R-3.4.13
    let base = "a\nb\nc\nd\ne\n";
    let local = "A\nb\nc\nD\ne\n";
    let remote = "AA\nb\nc\nDD\ne\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        format!("A\n{LABEL}\n> AA\n\nb\nc\nD\n{LABEL}\n> DD\n\ne\n")
    );
    assert_eq!(
        r.conflicts.iter().map(|c| c.line).collect::<Vec<_>>(),
        [2, 8]
    );
    // At the end of a file without a final newline.
    let r = m("x", "y", "z");
    assert_eq!(r.text, format!("y\n{LABEL}\n> z\n"));
    // Control characters in the actor's name do not break the label line.
    let mut c = ctx();
    c.remote.actor = "Sam\nphone".into();
    let r = merge3("x", "y", "z", &c);
    assert!(r.text.contains("— Sam phone, "));
}

/// The first and last line of each table the core reads in `text`.
fn tables_in(text: &str) -> Vec<(u32, u32)> {
    let note =
        crate::format::ParsedNote::parse(VaultPath::new("notes/Plan.md").unwrap(), text.to_owned());
    note.blocks
        .iter()
        .filter(|b| b.kind == crate::format::BlockKind::Table)
        .map(|b| (b.line, b.last_line))
        .collect()
}

#[test]
fn r_3_4_13_a_conflict_inside_a_table_goes_after_the_table() {
    // R-3.4.13 (docs/proposals/visual-tables.md §Q7 (a), assumed 2026-12-02, not confirmed): two
    // devices edit the same row; a callout between the rows would end the table, so it goes
    // after the table's last line. Both versions are kept and the table still parses whole.
    let base = "# T\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |\n\nafter\n";
    let local = "# T\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | x |\n| 5 | 6 |\n\nafter\n";
    let remote = "# T\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| y | 4 |\n| 5 | 6 |\n\nafter\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        format!(
            "# T\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | x |\n| 5 | 6 |\n{LABEL}\n> | y | 4 |\n\nafter\n"
        )
    );
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(
        (r.conflicts[0].line, r.conflicts[0].remote.as_str()),
        (8, "| y | 4 |\n")
    );
    assert_eq!(tables_in(&r.text), [(3, 7)]);
    // Clashes in two rows: both callouts after the table, in order.
    let local2 = local.replace("| 5 | 6 |", "| 5 | p |");
    let remote2 = remote.replace("| 5 | 6 |", "| q | 6 |");
    let r = m(base, &local2, &remote2);
    assert_eq!(
        r.text,
        format!(
            "# T\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | x |\n| 5 | p |\n{LABEL}\n> | y | 4 |\n> | q | 6 |\n\nafter\n"
        )
    );
    // On the table's last line, and at the end of a file: right after it, as before.
    let r = m(
        "| a |\n|---|\n| 1 |",
        "| a |\n|---|\n| 2 |",
        "| a |\n|---|\n| 3 |",
    );
    assert_eq!(r.text, format!("| a |\n|---|\n| 2 |\n{LABEL}\n> | 3 |\n"));
    // A table followed directly by text: the callout goes before that text.
    let base = "| a |\n|---|\n| 1 |\n| 2 |\n> quote\n";
    let r = m(
        base,
        &base.replace("| 1 |", "| L |"),
        &base.replace("| 1 |", "| R |"),
    );
    assert_eq!(
        r.text,
        format!("| a |\n|---|\n| L |\n| 2 |\n{LABEL}\n> | R |\n\n> quote\n")
    );
}

#[test]
fn r_3_4_13_a_conflict_goes_after_rows_either_side_added_past_the_table_end() {
    // R-3.4.13 (docs/proposals/visual-tables.md §Q7 (a), assumed 2026-12-02, not confirmed):
    // both sides edit row 2 and one of them appends a row 4. The unchanged row 3 is the table's
    // last line in the other version, yet the merged table goes on to row 4, so the callout goes
    // after row 4, and the table holds every row.
    let base = "| a |\n| --- |\n| 1 |\n| 2 |\n| 3 |\n\nafter\n";
    let edited = |row2: &str, append: bool| {
        let rows = if append { "| 3 |\n| 4 |\n" } else { "| 3 |\n" };
        format!("| a |\n| --- |\n| 1 |\n| {row2} |\n{rows}\nafter\n")
    };
    for (local, remote, kept) in [
        (edited("x", true), edited("y", false), "x"),
        (edited("x", false), edited("y", true), "x"),
    ] {
        let r = m(base, &local, &remote);
        assert_eq!(
            r.text,
            format!("| a |\n| --- |\n| 1 |\n| {kept} |\n| 3 |\n| 4 |\n{LABEL}\n> | y |\n\nafter\n"),
            "local {local:?}, remote {remote:?}"
        );
        assert_eq!(tables_in(&r.text), [(1, 6)]);
    }
}

#[test]
fn r_3_4_11_frontmatter_merges_by_key() {
    // R-3.4.11
    let base = "---\ntitle: Plan\nstatus: draft\ntags: [a]\n---\nbody\n";
    let local = "---\ntitle: Plan v2\nstatus: draft\ntags: [a]\n---\nbody\n";
    let remote = "---\ntitle: Plan\nstatus: active\ntags: [a]\nowner: sam\n---\nbody\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "---\ntitle: Plan v2\nstatus: active\ntags: [a]\nowner: sam\n---\nbody\n"
    );
    // Reordered keys keep their edits.
    let reordered = "---\ntags: [a]\ntitle: Plan\nstatus: done\n---\nbody\n";
    let r = m(base, local, reordered);
    assert_eq!(
        r.text,
        "---\ntags: [a]\ntitle: Plan v2\nstatus: done\n---\nbody\n"
    );
}

#[test]
fn r_3_4_11_a_frontmatter_clash_goes_in_a_callout_after_the_frontmatter() {
    // R-3.4.11, R-3.4.13
    let base = "---\nstatus: draft\n---\nbody\n";
    let local = "---\nstatus: active\n---\nbody\n";
    let remote = "---\nstatus: done\n---\nbody\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        format!("---\nstatus: active\n---\n{LABEL}\n> status: done\n\nbody\n")
    );
    assert_eq!(r.conflicts[0].kind, ConflictKind::Frontmatter);
    // Invalid YAML is merged as lines; a clash in it still goes after the frontmatter.
    let base = "---\na: [\n---\nbody\n";
    let r = m(base, "---\na: [1\n---\nbody\n", "---\na: [2\n---\nbody\n");
    assert_eq!(
        r.text,
        format!("---\na: [1\n---\n{LABEL}\n> a: [2\n\nbody\n")
    );
    // Without a closing fence in the result, the callout goes at the end.
    let r = m("---\na: 1\n---\n", "---\na: 2\n---\n", "---\na: 3\n---\n");
    assert_eq!(r.text, format!("---\na: 2\n---\n{LABEL}\n> a: 3\n"));
}

#[test]
fn r_3_4_11_deleted_key_against_edited_key_keeps_the_edit() {
    // R-3.4.11, R-3.4.9
    let base = "---\na: 1\nb: 2\nc: 3\n---\n";
    let local = "---\na: 1\nc: 3\n---\n";
    let remote = "---\na: 1\nb: 20\nc: 3\n---\n";
    assert_eq!(m(base, local, remote).text, remote);
    let local = "---\na: 10\nc: 3\n---\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, "---\na: 10\nb: 20\nc: 3\n---\n");
}

#[test]
fn r_3_4_12_recurrence_duplicates_keep_the_lowest_id() {
    // R-3.4.12
    let base = "- [ ] Water @every(week) @id(t-aaaa)\n";
    let local = "- [x] Water @every(week) @done(2026-11-25) @id(t-aaaa)\n- [ ] Water @every(week) @prev(t-aaaa) @id(t-zzzz)\n";
    let remote = "- [x] Water @every(week) @done(2026-11-25) @id(t-aaaa)\n- [ ] Water @every(week) @prev(t-aaaa) @id(t-bbbb)\n";
    let r = m(base, local, remote);
    assert_eq!(r.text, remote);
    assert_eq!(r.dropped_duplicates.len(), 1);
    let d = &r.dropped_duplicates[0];
    assert_eq!(
        (d.prev.as_str(), d.kept.as_str(), d.dropped.as_str()),
        ("t-aaaa", "t-bbbb", "t-zzzz")
    );
    assert_eq!(
        d.text,
        "- [ ] Water @every(week) @prev(t-aaaa) @id(t-zzzz)\n"
    );
    assert_eq!(merge3(base, remote, local, &ctx()).text, remote);
    assert!(!r.has_conflicts());
}

#[test]
fn r_3_10_7_an_undo_that_drops_a_recurrence_duplicate_is_not_clean() {
    // R-3.10.7, R-3.4.12 (review vault-core-vault-history#2): undoing the removal of successor
    // `t-bbbb` on top of a note that since gained `t-zzzz` would drop `t-zzzz`, with no
    // conflict and no winner rule, so only `dropped_duplicates` tells it apart.
    let done = "- [x] Water @every(week) @done(2026-11-25) @id(t-aaaa)\n";
    let before = format!("{done}- [ ] Water @every(week) @prev(t-aaaa) @id(t-bbbb)\n");
    let head = format!("{done}- [ ] Water @every(week) @prev(t-aaaa) @id(t-zzzz)\n");
    let r = undo3(&before, done, &head, &ctx());
    assert!(r.conflicts.is_empty() && r.resolutions.is_empty());
    assert_eq!(r.dropped_duplicates.len(), 1);
    assert!(!r.is_clean_undo());
    assert_eq!(clean_undo(&before, done, &head, &ctx()), None);
    // Without the other successor the undo is clean and brings `t-bbbb` back.
    assert_eq!(
        clean_undo(&before, done, done, &ctx()),
        Some(before.clone())
    );
    // An edit since on other lines is kept.
    let edited = format!("# Garden\n{done}");
    assert_eq!(
        clean_undo(&before, done, &edited, &ctx()),
        Some(format!("# Garden\n{before}"))
    );
}

#[test]
fn r_3_4_12_done_duplicates_and_tasks_without_ids_are_not_deduplicated() {
    // R-3.4.12
    let base = "- [ ] W @id(t-aaaa)\n";
    let local = "- [ ] W @id(t-aaaa)\n- [x] W @prev(t-aaaa) @id(t-zzzz)\n";
    let remote = "- [ ] W @id(t-aaaa)\n- [ ] W @prev(t-aaaa) @id(t-bbbb)\n";
    let r = m(base, local, remote);
    assert_eq!(r.dropped_duplicates, []);
    assert!(r.text.contains("t-zzzz") && r.text.contains("t-bbbb"));
}

#[test]
fn r_3_4_15_binary_last_writer_wins_and_the_loser_is_copied() {
    // R-3.4.15
    let mut c = ctx();
    c.path = VaultPath::new("img/photo.png").unwrap();
    let none = |_: &VaultPath| false;
    assert_eq!(
        merge_binary(Some(b"a"), b"b", b"a", &c, &none).unwrap(),
        BinaryMerge::Take { side: Side::Local }
    );
    assert_eq!(
        merge_binary(Some(b"a"), b"a", b"c", &c, &none).unwrap(),
        BinaryMerge::Take { side: Side::Remote }
    );
    assert_eq!(
        merge_binary(None, b"x", b"x", &c, &none).unwrap(),
        BinaryMerge::Take { side: Side::Local }
    );
    let r = merge_binary(Some(b"a"), b"b", b"c", &c, &none).unwrap();
    assert_eq!(
        r,
        BinaryMerge::Conflict {
            winner: Side::Remote,
            copy: VaultPath::new("img/photo (conflict 2026-11-25).png").unwrap()
        }
    );
    // A tie is broken by content, the same on both devices.
    let tie = ctx_at("2026-11-25T10:00:00Z", "2026-11-25T10:00:00Z");
    let mut tie_c = tie.clone();
    tie_c.path = c.path.clone();
    let a = merge_binary(None, b"b", b"c", &tie_c, &none).unwrap();
    let b = merge_binary(None, b"c", b"b", &tie_c, &none).unwrap();
    assert!(matches!(
        a,
        BinaryMerge::Conflict {
            winner: Side::Remote,
            ..
        }
    ));
    assert!(matches!(
        b,
        BinaryMerge::Conflict {
            winner: Side::Local,
            ..
        }
    ));
    let later_local = ctx_at("2026-11-26T10:00:00Z", "2026-11-25T10:00:00Z");
    let mut ll = later_local.clone();
    ll.path = VaultPath::new("a.pdf").unwrap();
    assert_eq!(
        merge_binary(None, b"b", b"c", &ll, &none).unwrap(),
        BinaryMerge::Conflict {
            winner: Side::Local,
            copy: VaultPath::new("a (conflict 2026-11-25).pdf").unwrap()
        }
    );
}

#[test]
fn r_3_4_15_conflict_copy_names() {
    // R-3.4.15
    let d = jiff::civil::date(2026, 11, 25);
    let p = |s: &str| VaultPath::new(s).unwrap();
    let none = |_: &VaultPath| false;
    assert_eq!(
        conflict_copy_path(&p("Makefile"), d, &none).unwrap(),
        p("Makefile (conflict 2026-11-25)")
    );
    assert_eq!(
        conflict_copy_path(&p(".hidden"), d, &none).unwrap(),
        p(".hidden (conflict 2026-11-25)")
    );
    assert_eq!(
        conflict_copy_path(&p("a/b.tar.gz"), d, &none).unwrap(),
        p("a/b.tar (conflict 2026-11-25).gz")
    );
    let taken = |q: &VaultPath| {
        q.as_str() == "x (conflict 2026-11-25).png" || q.as_str() == "x (conflict 2026-11-25 2).png"
    };
    assert_eq!(
        conflict_copy_path(&p("x.png"), d, &taken).unwrap(),
        p("x (conflict 2026-11-25 3).png")
    );
    let long = format!("{}.png", "é".repeat(125));
    let c = conflict_copy_path(&p(&long), d, &none).unwrap();
    assert!(c.as_str().len() <= 255 && c.as_str().ends_with(" (conflict 2026-11-25).png"));
    let long_ext = format!("a.{}", "x".repeat(250));
    let c = conflict_copy_path(&p(&long_ext), d, &none).unwrap();
    assert_eq!(c, p("(conflict 2026-11-25)"));
}

#[test]
fn a_copy_name_gives_up_when_every_name_is_taken() {
    // R-3.10.41: a restore whose folder cannot be checked (every name "taken") must fail, not
    // hang. Regression: the loop over numbered names had no bound.
    let d = jiff::civil::date(2026, 12, 1);
    let path = VaultPath::new("Shared/Plan.md").unwrap();
    let tries = std::cell::Cell::new(0u64);
    let all = |_: &VaultPath| {
        tries.set(tries.get() + 1);
        true
    };
    assert_eq!(
        tagged_copy_path(&path, "restored", d, &all),
        Err(crate::paths::PathError::NoFreeName("Shared/Plan.md".into()))
    );
    assert_eq!(tries.get(), MAX_COPY_ATTEMPTS);
    // The last name tried is still free when only the ones before it are taken.
    let last = format!("Shared/Plan (restored 2026-12-01 {MAX_COPY_ATTEMPTS}).md");
    let but_last = |q: &VaultPath| q.as_str() != last;
    assert_eq!(
        tagged_copy_path(&path, "restored", d, &but_last)
            .unwrap()
            .as_str(),
        last
    );
}

#[test]
fn r_3_4_16_undo_reverts_a_change_on_top_of_later_edits() {
    // R-3.4.16
    let before = "- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb)\n";
    let after = "- [x] a @id(t-aaaa) @done(2026-11-25)\n- [ ] b @id(t-bbbb)\n";
    let head = "- [x] a @id(t-aaaa) @done(2026-11-25)\n- [ ] b @id(t-bbbb) @p(high)\nnew line\n";
    let r = undo3(before, after, head, &ctx());
    assert_eq!(
        r.text,
        "- [ ] a @id(t-aaaa)\n- [ ] b @id(t-bbbb) @p(high)\nnew line\n"
    );
    // Undoing when nothing happened since gives the before-version.
    assert_eq!(undo3(before, after, after, &ctx()).text, before);
    // Undoing an added line.
    let r = undo3("x\n", "x\ny\n", "w\nx\ny\n", &ctx());
    assert_eq!(r.text, "w\nx\n");
}

#[test]
fn json_shape_of_the_result() {
    let r = m(
        "- [ ] a @p(high) @id(t-aaaa)\n",
        "- [ ] a @p(medium) @id(t-aaaa)\n",
        "- [ ] a @p(low) @id(t-aaaa)\n",
    );
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["resolutions"][0]["winner"], "remote");
    assert_eq!(v["resolutions"][0]["rule"], "later_edit");
    let b = serde_json::to_value(BinaryMerge::Take { side: Side::Local }).unwrap();
    assert_eq!(b, serde_json::json!({"kind": "take", "side": "local"}));
}

#[test]
fn r_3_4_11_different_keys_replacing_one_key_are_both_kept() {
    // R-3.4.11
    let base = "---\nx: 1\n---\nbody\n";
    let r = m(base, "---\ny: 2\n---\nbody\n", "---\nz: 3\n---\nbody\n");
    assert_eq!(r.text, "---\ny: 2\nz: 3\n---\nbody\n");
    assert!(!r.has_conflicts());
    // Plain lines in the frontmatter that clash go after it, quoting the merged entries
    // that are nowhere else.
    let base = "---\n# c\nx: 1\n---\nbody\n";
    let r = m(
        base,
        "---\n# local\ny: 2\n---\nbody\n",
        "---\n# remote\nz: 3\n---\nbody\n",
    );
    assert_eq!(
        r.text,
        format!("---\n# local\ny: 2\n---\n{LABEL}\n> # remote\n> z: 3\n\nbody\n")
    );
    // Two clashing keys: two callouts, kept apart by a blank line.
    let base = "---\na: 1\nb: 1\n---\n";
    let r = m(base, "---\na: 2\nb: 2\n---\n", "---\na: 3\nb: 3\n---\n");
    assert_eq!(
        r.text,
        format!("---\na: 2\nb: 2\n---\n{LABEL}\n> a: 3\n\n{LABEL}\n> b: 3\n")
    );
    assert_eq!(
        r.conflicts.iter().map(|c| c.line).collect::<Vec<_>>(),
        [5, 8]
    );
}

#[test]
fn r_3_4_13_a_blank_line_after_a_callout_is_not_doubled() {
    // R-3.4.13
    let r = m("a\n\nb\n", "A\n\nb\n", "AA\n\nb\n");
    assert_eq!(r.text, format!("A\n{LABEL}\n> AA\n\nb\n"));
    // Remote text that is only blank lines needs no callout.
    let r = m("a\nb\nc\n", "a\nB\nc\n", "a\n\n\nc\n");
    assert_eq!(r.text, "a\nB\nc\n");
    assert!(!r.has_conflicts());
}

#[test]
fn r_3_4_2_a_lone_cr_is_never_joined_with_a_following_lf() {
    // R-3.4.2
    let r = m("z\n", "\u{1}\rz\n", "\nz\n");
    assert_eq!(r.text, "\u{1}\r\n\nz\n");
    let r = m("a\rx\rb\r", "a\rx\rB\r", "A\rx\rb\r");
    assert_eq!(r.text, "A\rx\rB\r");
}

#[test]
fn r_3_4_9_a_task_moved_into_a_clash_stays_a_task() {
    // R-3.4.9, R-3.4.13
    let base = "- [ ] t @id(t-tttt)\n\none\ntwo\n";
    let local = "- [x] t @id(t-tttt) @done(2026-11-25)\n\nONE\ntwo\n";
    let remote = "\n- [ ] t more @id(t-tttt)\n  sub line\n# uno\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        format!(
            "\nONE\ntwo\n- [x] t more @done(2026-11-25) @id(t-tttt)\n  sub line\n{LABEL}\n> # uno\n"
        )
    );
}

#[test]
fn r_3_4_9_both_moving_a_task_keeps_it_twice_rather_than_lose_a_place() {
    // R-3.4.9
    let base = "- [ ] t @id(t-tttt)\na\nb\nc\n";
    let local = "a\n- [ ] t @id(t-tttt)\nb\nc\n";
    let remote = "a\nb\nc\n- [ ] t @id(t-tttt) @p(high)\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "a\n- [ ] t @id(t-tttt) @p(high)\nb\nc\n- [ ] t @id(t-tttt) @p(high)\n"
    );
}

#[test]
fn r_3_4_3_many_tasks_without_ids_match_quickly() {
    // R-3.4.3
    fn lines(n: usize, f: impl Fn(usize) -> String) -> String {
        (0..n).fold(String::new(), |mut s, i| {
            s.push_str(&f(i));
            s
        })
    }
    let base = lines(3000, |i| format!("- [ ] buy thing {i}\n"));
    let local = base.replace("- [ ] buy thing 5\n", "- [ ] buy thing 5 now\n");
    let remote = base.replace("- [ ] buy thing 5\n", "- [x] buy thing 5\n");
    let r = m(&base, &local, &remote);
    assert_eq!(
        r.text,
        base.replace("- [ ] buy thing 5\n", "- [x] buy thing 5 now\n")
    );
    // A section with too many changed titles on both sides is merged as lines.
    let base = lines(250, |i| format!("- [ ] item {i}\n"));
    let local = lines(250, |i| format!("- [ ] item {i} a\n"));
    let remote = lines(250, |i| format!("- [ ] item {i} b\n"));
    let r = m(&base, &local, &remote);
    assert!(r.text.starts_with("- [ ] item 0 a\n"));
    assert_eq!(r.conflicts.len(), 1);
}

#[test]
fn r_3_4_9_rescue_keeps_the_deleted_parent_of_an_edited_subtask() {
    // R-3.4.9
    let base = "x\n- [ ] p @id(t-pppp)\n  - [ ] s @id(t-ssss)\ny\n";
    let local = "X\ny\n";
    let remote = "x\n- [ ] p @id(t-pppp)\n  - [ ] s @id(t-ssss) @p(high)\ny\n";
    let r = m(base, local, remote);
    assert_eq!(
        r.text,
        "- [ ] p @id(t-pppp)\n  - [ ] s @id(t-ssss) @p(high)\nX\ny\n"
    );
    // And the other way round.
    let r = m(base, remote, local);
    assert_eq!(
        r.text,
        "- [ ] p @id(t-pppp)\n  - [ ] s @id(t-ssss) @p(high)\nX\ny\n"
    );
}
