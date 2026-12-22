// SPDX-License-Identifier: AGPL-3.0-or-later
//! Blockers (docs/proposals/agent-collaboration.md step 2): `@blocked-by` (R-3.1.70), blocked
//! worked out from the index and never written (R-3.2.34), and the ops and shapes of R-3.10.29.

use std::fmt::Write as _;

use super::*;
use crate::model::TaskStatus::{Cancelled, Done, Open};
use crate::session::Refusal;

const TASKS: &str = "# Inbox\n- [ ] Ship release @status(Blocked) @id(t-ship)\n- [ ] Review copy\n- [ ] Book venue @id(t-venu)\n";

fn query(s: &Session, text: &str) -> Vec<TaskRow> {
    s.query_tasks(&TaskQuery::Query {
        limit: None,
        text: text.into(),
    })
    .unwrap()
    .tasks
    .unwrap()
}

fn titles(rows: &[TaskRow]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

#[test]
fn r_3_10_29_add_blocker_gives_the_blocker_an_id_and_writes_only_two_lines() {
    // R-3.10.29, R-3.1.42: "Review copy" has no `@id`, so it gets one on its own line; the
    // task's line gets `@blocked-by` at its canonical place (after `@status`, before `@id`).
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let r = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("Inbox.md", 2),
                blocker: at("Inbox.md", 3),
            }],
            &APP,
        )
        .unwrap();
    let after = text(&s, "Inbox.md");
    let lines: Vec<&str> = after.lines().collect();
    let review_id = lines[2]
        .strip_prefix("- [ ] Review copy @id(")
        .and_then(|l| l.strip_suffix(')'))
        .unwrap();
    assert_eq!(
        lines[1],
        format!("- [ ] Ship release @status(Blocked) @blocked-by({review_id}) @id(t-ship)")
    );
    assert_eq!(lines[0], "# Inbox");
    assert_eq!(lines[3], "- [ ] Book venue @id(t-venu)");
    // Blocked, by its own state; the status stays as written (R-3.2.34).
    let ship = s.get_task(&at("Inbox.md", 2)).unwrap();
    assert!(ship.task.blocked);
    assert_eq!(ship.task.status_name.as_deref(), Some("Blocked"));
    assert_eq!(ship.task.blocked_by.len(), 1);
    assert_eq!(ship.task.blocked_by[0].id, review_id);
    let review = ship.task.blocked_by[0].task.as_ref().unwrap();
    assert_eq!((review.line, review.title.as_str()), (3, "Review copy"));
    assert_eq!(review.status, Open);
    // The blocker lists what it blocks.
    let blocks = s.get_task(&at("Inbox.md", 3)).unwrap().blocks;
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].title, "Ship release");
    // Adding it again writes nothing; one undo takes the change back.
    let again = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("Inbox.md", 2),
                blocker: at("Inbox.md", 3),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(again.files, []);
    assert_eq!(text(&s, "Inbox.md"), after);
    for c in r.changes.iter().rev() {
        s.undo(c.as_str(), &APP).unwrap();
    }
    assert_eq!(text(&s, "Inbox.md"), TASKS);
}

#[test]
fn r_3_2_34_completing_the_blocker_unblocks_without_a_write() {
    // R-3.2.34: blocked follows the blocker's checkbox; the blocked task's line never changes.
    let note = "- [ ] A @blocked-by(t-bbbb) @blocked-by(t-cccc)\n- [ ] B @id(t-bbbb)\n- [ ] C @id(t-cccc)\n";
    let (mut s, _) = session(&[("a.md", note)]);
    assert_eq!(titles(&query(&s, "is:blocked")), ["A"]);
    assert_eq!(titles(&query(&s, "-is:blocked")), ["B", "C"]);
    s.apply_ops(
        &[Op::Complete {
            task: at("a.md", 2),
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
    // C is still open: still blocked.
    assert_eq!(titles(&query(&s, "is:blocked")), ["A"]);
    // A cancelled blocker is closed too (R-3.1.70, assumed).
    s.apply_ops(
        &[Op::Cancel {
            task: at("a.md", 3),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(titles(&query(&s, "is:blocked")), [""; 0]);
    let a = s.get_task(&at("a.md", 1)).unwrap().task;
    assert!(!a.blocked);
    let states: Vec<_> = a
        .blocked_by
        .iter()
        .map(|b| b.task.as_ref().map(|t| t.status))
        .collect();
    assert_eq!(states, [Some(Done), Some(Cancelled)]);
    assert!(
        text(&s, "a.md").starts_with("- [ ] A @blocked-by(t-bbbb) @blocked-by(t-cccc)\n"),
        "{}",
        text(&s, "a.md")
    );
    // Reopening blocks again.
    s.apply_ops(
        &[Op::Reopen {
            task: at("a.md", 2),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(titles(&query(&s, "is:blocked")), ["A"]);
}

#[test]
fn r_3_1_70_missing_blockers_and_cycles() {
    // R-3.1.70: a missing blocker blocks nothing and shows as missing; a cycle blocks both and
    // nothing loops; a closed task is never blocked.
    let note = "- [ ] A @blocked-by(t-gone) @blocked-by(nope)\n- [ ] B @blocked-by(t-cccc) @id(t-bbbb)\n- [ ] C @blocked-by(t-bbbb) @id(t-cccc)\n- [x] D @blocked-by(t-cccc)\n- [ ] E @blocked-by(t-eeee) @id(t-eeee)\n";
    let (s, _) = session(&[("a.md", note)]);
    assert_eq!(titles(&query(&s, "is:blocked")), ["B", "C", "E"]);
    let a = s.get_task(&at("a.md", 1)).unwrap().task;
    assert!(!a.blocked);
    assert_eq!(
        a.blocked_by
            .iter()
            .map(|b| (b.id.as_str(), b.task.is_none()))
            .collect::<Vec<_>>(),
        [("t-gone", true), ("nope", true)]
    );
    assert!(!s.get_task(&at("a.md", 4)).unwrap().task.blocked);
    let c = s.get_task(&at("a.md", 3)).unwrap();
    assert_eq!(
        c.blocks
            .iter()
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>(),
        ["B", "D"]
    );
}

#[test]
fn r_3_10_29_remove_blocker_and_refusals() {
    // R-3.10.29: removing one blocker leaves the others; one not there writes nothing; a task
    // can't block itself, and a blocker with an invalid `@id` is refused.
    let note = "- [ ] A @blocked-by(t-bbbb) @blocked-by(t-gone) @id(t-aaaa)\n- [ ] B @id(t-bbbb)\n- [ ] C @id(BAD)\n";
    let (mut s, _) = session(&[("a.md", note)]);
    s.apply_ops(
        &[Op::RemoveBlocker {
            task: at("a.md", 1),
            id: "t-gone".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(
        text(&s, "a.md").lines().next(),
        Some("- [ ] A @blocked-by(t-bbbb) @id(t-aaaa)")
    );
    let nothing = s
        .apply_ops(
            &[Op::RemoveBlocker {
                task: at("a.md", 1),
                id: "t-zzzz".into(),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(nothing.files, []);
    let own = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("a.md", 1),
                blocker: at("a.md", 1),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(own.code, "invalid");
    let bad = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("a.md", 1),
                blocker: at("a.md", 3),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(bad.code, "invalid");
    assert!(text(&s, "a.md").contains("- [ ] C @id(BAD)\n"));
}

#[test]
fn r_3_10_29_a_blocker_in_another_note() {
    // R-3.10.29: a blocker in another note gets its id there, one change per note.
    let (mut s, _) = session(&[
        ("a.md", "- [ ] A\n"),
        ("b.md", "# B\n- [ ] Decide on venue\n"),
    ]);
    let r = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("a.md", 1),
                blocker: at("b.md", 2),
            }],
            &APP,
        )
        .unwrap();
    let paths: Vec<&str> = r.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["a.md", "b.md"]);
    let a = s.get_task(&at("a.md", 1)).unwrap().task;
    assert!(a.blocked);
    assert_eq!(a.blocked_by[0].task.as_ref().unwrap().path.as_str(), "b.md");
    assert!(a.id.is_some());
}

#[test]
fn r_3_10_2_blocker_shapes_are_the_app_s() {
    // R-3.10.2, R-3.10.29: `Blocker` and `LinkedTask` are types.ts's, and so is `TaskDetail`.
    let note = "- [ ] A @blocked-by(t-bbbb)\n- [ ] B @id(t-bbbb)\n";
    let (s, _) = session(&[("a.md", note)]);
    let detail = s.get_task(&at("a.md", 2)).unwrap();
    assert_eq!(json_fields(&detail), app_type_fields("TaskDetail"));
    assert_eq!(
        json_fields(&detail.blocks[0]),
        app_type_fields("LinkedTask")
    );
    let a = s.get_task(&at("a.md", 1)).unwrap().task;
    assert_eq!(json_fields(&a.blocked_by[0]), app_type_fields("Blocker"));
}

#[test]
fn r_3_1_70_a_blocker_in_another_vault_is_never_found() {
    // R-3.1.70: ids are per vault, so a blocker addressed in another vault is not found and
    // nothing is written.
    let (mut s, fs) = session(&[("a.md", "- [ ] A\n- [ ] B @id(t-bbbb)\n")]);
    let elsewhere = TaskAddress {
        vault: "other".into(),
        ..at("a.md", 2)
    };
    let err = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("a.md", 1),
                blocker: elsewhere,
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "notFound");
    assert_eq!(text(&s, "a.md"), "- [ ] A\n- [ ] B @id(t-bbbb)\n");
    assert_eq!(
        fs.read(&vp("a.md")).unwrap().unwrap(),
        b"- [ ] A\n- [ ] B @id(t-bbbb)\n"
    );
}

#[test]
fn r_3_6_69_the_blocker_search_asks_for_at_most_its_matches() {
    // R-3.6.69: the search asks the task query for a few matches; the core sends no more, the
    // first in the query's order, and the JSON leaves the limit out when there is none.
    let note = (1..=30).fold(String::new(), |mut note, i| {
        let _ = writeln!(note, "- [ ] Task {i}");
        note
    });
    let (s, _) = session(&[("a.md", note.as_str())]);
    let some = s
        .query_tasks(&TaskQuery::Query {
            text: "\"task\"".into(),
            limit: Some(3),
        })
        .unwrap()
        .tasks
        .unwrap();
    assert_eq!(titles(&some), ["Task 1", "Task 2", "Task 3"]);
    assert_eq!(query(&s, "\"task\"").len(), 30);
    let from_app: TaskQuery =
        serde_json::from_value(serde_json::json!({ "kind": "query", "text": "x", "limit": 2 }))
            .unwrap();
    assert_eq!(
        from_app,
        TaskQuery::Query {
            text: "x".into(),
            limit: Some(2)
        }
    );
    assert_eq!(
        serde_json::to_value(TaskQuery::Query {
            text: "x".into(),
            limit: None
        })
        .unwrap(),
        serde_json::json!({ "kind": "query", "text": "x" })
    );
}

/// Adds `blocker` as `task`'s blocker in `note` (a.md) and expects the duplicate-id refusal
/// naming `id`, with nothing written.
fn refused_as_duplicate(note: &str, task: u32, blocker: u32, id: &str) {
    let (mut s, fs) = session(&[("a.md", note)]);
    let err = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("a.md", task),
                blocker: at("a.md", blocker),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "invalid");
    assert_eq!(
        err.refusal,
        Some(Refusal::DuplicateBlockerId { id: id.into() })
    );
    assert!(
        err.message.contains(&format!("`{id}`")) && err.message.contains("allmend lint --fix"),
        "{}",
        err.message
    );
    assert_eq!(text(&s, "a.md"), note);
    assert_eq!(fs.read(&vp("a.md")).unwrap().unwrap(), note.as_bytes());
}

#[test]
fn r_3_10_29_a_blocker_whose_duplicate_id_is_the_task_s_own_is_refused() {
    // R-3.10.29, R-3.1.70 (review question vault-core-session#1, Q5; docs/decisions/2026-12-21-
    // the-owner-answers-the-21-open-review-questions.md): B carries A's id (a copied line), so `@blocked-by(t-dupe)` on A would resolve
    // to A itself, a self-block; refused, nothing written, every `@id` kept.
    let note = "- [ ] A @id(t-dupe)\n- [ ] B @id(t-dupe)\n";
    refused_as_duplicate(note, 1, 2, "t-dupe");
}

#[test]
fn r_3_10_29_a_blocker_whose_duplicate_id_names_a_third_task_is_refused() {
    // R-3.10.29, R-3.1.70: C, first in path order, has the id B also has, so the link would
    // show C; refused, nothing written.
    let note = "- [ ] C @id(t-dupe)\n- [ ] A\n- [ ] B @id(t-dupe)\n";
    refused_as_duplicate(note, 2, 3, "t-dupe");
}

#[test]
fn r_3_10_29_a_blocker_whose_duplicate_id_is_first_in_another_note_is_refused() {
    // R-3.10.29, R-3.1.70 (Q5): the duplicate that resolves comes first in path order in
    // another note (a.md before b.md), so the link would show that note's task; refused with
    // the id, nothing written in either note, every `@id` kept.
    let first = "- [ ] Elsewhere @id(t-dupe)\n";
    let note = "- [ ] A\n- [ ] B @id(t-dupe)\n";
    let (mut s, fs) = session(&[("a.md", first), ("b.md", note)]);
    let err = s
        .apply_ops(
            &[Op::AddBlocker {
                task: at("b.md", 1),
                blocker: at("b.md", 2),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "invalid");
    assert_eq!(
        err.refusal,
        Some(Refusal::DuplicateBlockerId {
            id: "t-dupe".into()
        })
    );
    assert_eq!(fs.read(&vp("a.md")).unwrap().unwrap(), first.as_bytes());
    assert_eq!(fs.read(&vp("b.md")).unwrap().unwrap(), note.as_bytes());
}

#[test]
fn r_3_10_29_a_blocker_that_has_a_duplicate_id_first_still_links() {
    // R-3.10.29: the blocker is the first with its id, so the id resolves to it: added.
    let note = "- [ ] B @id(t-dupe)\n- [ ] A\n- [ ] C @id(t-dupe)\n";
    let (mut s, _) = session(&[("a.md", note)]);
    s.apply_ops(
        &[Op::AddBlocker {
            task: at("a.md", 2),
            blocker: at("a.md", 1),
        }],
        &APP,
    )
    .unwrap();
    let a = s.get_task(&at("a.md", 2)).unwrap().task;
    assert_eq!(a.blocked_by[0].id, "t-dupe");
    assert_eq!(a.blocked_by[0].task.as_ref().unwrap().title, "B");
}

#[test]
fn r_3_10_29_a_blocker_with_a_unique_id_is_linked_by_it() {
    // R-3.10.29: an id no other task has is written as it is.
    let (mut s, _) = session(&[("a.md", "- [ ] A\n- [ ] B @id(t-bbbb)\n")]);
    s.apply_ops(
        &[Op::AddBlocker {
            task: at("a.md", 1),
            blocker: at("a.md", 2),
        }],
        &APP,
    )
    .unwrap();
    let after = text(&s, "a.md");
    assert!(
        after.starts_with("- [ ] A @blocked-by(t-bbbb) @id("),
        "{after}"
    );
    assert!(after.ends_with("\n- [ ] B @id(t-bbbb)\n"), "{after}");
}
