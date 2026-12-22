// SPDX-License-Identifier: AGPL-3.0-or-later
//! The decision handoff (docs/proposals/agent-collaboration.md "Summary" 5, step 4): an
//! Outcome written on completion (R-3.1.71), and a blocked task's detail giving each blocker's
//! answer (R-3.10.31).

use super::*;
use crate::model::TaskStatus::{Done, Open};

const QUESTION: &str = "# Plan\n- [ ] Pick a store @blocked-by(t-ask1) @id(t-work)\n- [ ] Which store? @assign(sam) @id(t-ask1)\n  We need one for the sync log.\n  - [x] Postgres\n  - [ ] SQLite\n  - [x] Other: see [[Store notes]]\n";

const NOTES: &str = "# Store notes\nPostgres, for the sharing work.\n";

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

fn complete_with(s: &mut Session, line: u32, outcome: Option<&str>) -> ApplyResult {
    s.apply_ops(
        &[Op::Complete {
            task: at("Plan.md", line),
            outcome: outcome.map(str::to_owned),
            option: None,
        }],
        &APP,
    )
    .unwrap()
}

#[test]
fn r_3_10_31_completing_with_an_outcome_writes_it_in_one_change() {
    // R-3.1.71, R-3.10.31: the Outcome goes above the options, in the same change as the
    // completion, so one undo takes both back.
    let (mut s, _) = session(&[("Plan.md", QUESTION), ("Store notes.md", NOTES)]);
    let asking = s.get_task(&at("Plan.md", 3)).unwrap();
    assert!(asking.task.blocking);
    assert!(!s.get_task(&at("Plan.md", 2)).unwrap().task.blocking);
    let done = complete_with(&mut s, 3, Some("Postgres; see [[Store notes]]"));
    assert_eq!(done.changes.len(), 1);
    let after = text(&s, "Plan.md");
    let lines: Vec<&str> = after.lines().collect();
    assert!(lines[2].starts_with("- [x] Which store? @assign(sam) @done("));
    assert_eq!(lines[3], "  We need one for the sync log.");
    assert_eq!(lines[4], "  Outcome: Postgres; see [[Store notes]]");
    assert_eq!(lines[5], "  - [x] Postgres");
    // Nothing else changed.
    assert_eq!(lines[1], QUESTION.lines().nth(1).unwrap());
    s.undo(done.change.as_ref().unwrap().as_str(), &APP)
        .unwrap();
    assert_eq!(text(&s, "Plan.md"), QUESTION);
}

#[test]
fn r_3_10_31_the_blocked_task_reads_the_answer_in_one_call() {
    // R-3.10.31: the blocked task's detail gives the blocker's Outcome, its ticked options and
    // the notes they link to, with a short note's text.
    let (mut s, _) = session(&[("Plan.md", QUESTION), ("Store notes.md", NOTES)]);
    complete_with(&mut s, 3, Some("Postgres, see [[Store notes]]"));
    let work = s.get_task(&at("Plan.md", 2)).unwrap();
    assert!(!work.task.blocked);
    assert_eq!(work.answers.len(), 1);
    let a = &work.answers[0];
    assert_eq!(a.id, "t-ask1");
    assert_eq!(a.outcome.as_deref(), Some("Postgres, see [[Store notes]]"));
    let ticked: Vec<(&str, crate::model::TaskStatus)> = a
        .ticked
        .iter()
        .map(|t| (t.title.as_str(), t.status))
        .collect();
    assert_eq!(
        ticked,
        [("Postgres", Done), ("Other: see [[Store notes]]", Done)]
    );
    // The note is linked twice (Outcome and option) and listed once, with its text.
    assert_eq!(a.notes.len(), 1);
    assert_eq!(a.notes[0].path, vp("Store notes.md"));
    assert_eq!(a.notes[0].title, "Store notes");
    assert_eq!(a.notes[0].text.as_deref(), Some(NOTES));
    // The question's own detail has its Outcome.
    let question = s.get_task(&at("Plan.md", 3)).unwrap();
    assert_eq!(
        question.outcome.as_deref(),
        Some("Postgres, see [[Store notes]]")
    );
    // Backlinks show which task the note answered: the Outcome line's task (R-3.2.23).
    let back = s
        .backlinks(&vp("Store notes.md"))
        .into_iter()
        .find(|b| b.excerpt.contains("Outcome:"))
        .unwrap();
    assert_eq!(back.task.as_ref().unwrap().title, "Which store?");
    assert_eq!(back.line, 5);
}

#[test]
fn r_3_10_31_a_long_note_comes_without_its_text() {
    // R-3.10.31 (assumed 2026-11-29, not confirmed): a note over 4 KiB is named, not given.
    let long = format!("# Store notes\n{}\n", "x".repeat(ANSWER_NOTE_TEXT_BYTES));
    let (mut s, _) = session(&[("Plan.md", QUESTION), ("Store notes.md", &long)]);
    complete_with(&mut s, 3, None);
    let work = s.get_task(&at("Plan.md", 2)).unwrap();
    let a = &work.answers[0];
    assert_eq!(a.outcome, None);
    assert_eq!(a.notes.len(), 1);
    assert_eq!(a.notes[0].text, None);
}

#[test]
fn r_3_1_71_reopening_and_completing_again_replaces_the_outcome() {
    // R-3.1.71 (assumed 2026-11-29, not confirmed): one Outcome per task; completing again
    // with another text replaces it, and without one (Skip) keeps it.
    let (mut s, _) = session(&[("Plan.md", QUESTION)]);
    complete_with(&mut s, 3, Some("first"));
    s.apply_ops(
        &[Op::Reopen {
            task: at("Plan.md", 3),
        }],
        &APP,
    )
    .unwrap();
    complete_with(&mut s, 3, None);
    assert_eq!(
        s.get_task(&at("Plan.md", 3)).unwrap().outcome.as_deref(),
        Some("first")
    );
    s.apply_ops(
        &[Op::Reopen {
            task: at("Plan.md", 3),
        }],
        &APP,
    )
    .unwrap();
    complete_with(&mut s, 3, Some("second"));
    let after = text(&s, "Plan.md");
    assert_eq!(after.matches("Outcome:").count(), 1);
    assert!(after.contains("  Outcome: second\n"));
}

#[test]
fn r_3_10_31_an_outcome_with_a_line_break_is_refused_and_nothing_written() {
    // R-3.1.71: one line; the completion is not written either (R-3.1.41).
    let (mut s, _) = session(&[("Plan.md", QUESTION)]);
    let err = s
        .apply_ops(
            &[Op::Complete {
                task: at("Plan.md", 3),
                outcome: Some("a\nb".into()),
                option: None,
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "invalid");
    assert_eq!(text(&s, "Plan.md"), QUESTION);
    let q = s.get_task(&at("Plan.md", 3)).unwrap();
    assert_eq!(q.task.status, Open);
}

#[test]
fn r_3_10_2_answer_shapes_are_the_app_s() {
    // R-3.10.2: field names follow app/src/core/types.ts.
    let (mut s, _) = session(&[("Plan.md", QUESTION), ("Store notes.md", NOTES)]);
    complete_with(&mut s, 3, Some("Postgres, see [[Store notes]]"));
    let work = s.get_task(&at("Plan.md", 2)).unwrap();
    assert_eq!(json_fields(&work), app_type_fields("TaskDetail"));
    assert_eq!(json_fields(&work.task), app_type_fields("TaskRow"));
    assert_eq!(json_fields(&work.answers[0]), app_type_fields("Answer"));
    assert_eq!(
        json_fields(&work.answers[0].notes[0]),
        app_type_fields("AnswerNote")
    );
}

#[test]
fn r_3_10_31_answers_follow_the_written_order_and_skip_a_missing_blocker() {
    // R-3.10.31: one Answer for each `@blocked-by` that resolves, in written order; one that
    // names no task gives none. The second blocker lives in another note, so the index's
    // path order would put it first.
    let (s, _) = session(&[
        (
            "B.md",
            "# B\n- [ ] Work @blocked-by(t-bbb2) @blocked-by(t-gone) @blocked-by(t-bbb1)\n- [ ] First @id(t-bbb1)\n",
        ),
        ("A.md", "# A\n- [ ] Second @id(t-bbb2)\n"),
    ]);
    let work = s.get_task(&at("B.md", 2)).unwrap();
    let ids: Vec<&str> = work.answers.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["t-bbb2", "t-bbb1"]);
}

#[test]
fn r_3_1_71_completing_below_a_table_or_quote_keeps_the_outcome_out_of_it() {
    // R-3.1.71 (decision 2026-12-21-the-owner-answers-the-21-open-review-questions, Q14): right
    // under a table row or a quote of the description the Outcome would be another row or a
    // lazy quote line; a blank line goes before it, the task is done and one undo takes both
    // back.
    for (block, line) in [
        ("  | a | b |\n  | - | - |\n  | 1 | 2 |\n", 7),
        ("  > context\n", 5),
    ] {
        let note = format!("# Plan\n- [ ] Which store? @id(t-ask1)\n{block}  - [ ] Postgres\n");
        let (mut s, _) = session(&[("Plan.md", &note)]);
        let done = complete_with(&mut s, 2, Some("Postgres"));
        let after = text(&s, "Plan.md");
        assert_eq!(after.lines().nth(line - 2), Some(""), "{after}");
        assert_eq!(
            after.lines().nth(line - 1),
            Some("  Outcome: Postgres"),
            "{after}"
        );
        let q = s.get_task(&at("Plan.md", 2)).unwrap();
        assert_eq!(q.task.status, Done);
        assert_eq!(q.outcome.as_deref(), Some("Postgres"));
        s.undo(done.change.as_ref().unwrap().as_str(), &APP)
            .unwrap();
        assert_eq!(text(&s, "Plan.md"), note);
    }
}

#[test]
fn r_3_1_71_a_line_outside_the_item_below_does_not_stop_the_completion() {
    // R-3.1.71 (decision 2026-12-21-the-owner-answers-the-21-open-review-questions, Q16): a
    // non-blank line outside the item right below the description (after a table, a rule or a
    // closing fence) gets a blank line after the Outcome, so the Outcome is written and the task
    // is done; before the answer the whole completion was refused as `invalid`.
    for (body, written) in [
        (
            "  | a |\n  | - |\nParagraph\n",
            "  | a |\n  | - |\n\n  Outcome: F\n\nParagraph\n",
        ),
        ("  ---\nParagraph\n", "  ---\n  Outcome: F\n\nParagraph\n"),
        (
            "  ```\n  code\n  ```\nParagraph\n",
            "  ```\n  code\n  ```\n  Outcome: F\n\nParagraph\n",
        ),
    ] {
        let note = format!("# Plan\n- [ ] Q @id(t-ask1)\n{body}");
        let (mut s, _) = session(&[("Plan.md", &note)]);
        let done = complete_with(&mut s, 2, Some("F"));
        let after = text(&s, "Plan.md");
        assert!(after.starts_with("# Plan\n- [x] Q @done("), "{after}");
        assert!(after.ends_with(written), "{after}");
        let q = s.get_task(&at("Plan.md", 2)).unwrap();
        assert_eq!(q.task.status, Done);
        assert_eq!(q.outcome.as_deref(), Some("F"));
        s.undo(done.change.as_ref().unwrap().as_str(), &APP)
            .unwrap();
        assert_eq!(text(&s, "Plan.md"), note);
    }
}
