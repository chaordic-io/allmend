// SPDX-License-Identifier: AGPL-3.0-or-later
//! A task closes with its tree (R-3.2.41): the status choice by tree (R-3.10.18), rows' status
//! and completion (R-3.10.28), and ticking and reopening a parent writing only its own line.

use super::*;
use crate::model::TaskStatus::{Done, Open};
use crate::query::Assignee;

// Every task has an `@id`, so completing one writes no new id and reopening it gives back the
// line as it was.
const NOTE: &str = "# Inbox\n- [ ] Plan launch @assign(sam) @id(t-p1an)\n  - [x] Book venue @done(2026-11-20)\n  - [ ] Write copy\n    - [ ] Draft\n  - [ ] Send invites\n- [ ] Tidy up\n";

fn inbox(s: &Session, choice: StatusChoice) -> Vec<TaskRow> {
    s.query_tasks_with(
        &TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        },
        Some(choice),
    )
    .unwrap()
    .tasks
    .unwrap()
}

fn names(rows: &[TaskRow]) -> Vec<(&str, crate::model::TaskStatus)> {
    rows.iter().map(|r| (r.title.as_str(), r.status)).collect()
}

fn tick(s: &mut Session, line: u32) {
    s.apply_ops(
        &[Op::Complete {
            task: at("Inbox.md", line),
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
}

fn reopen(s: &mut Session, line: u32) {
    s.apply_ops(
        &[Op::Reopen {
            task: at("Inbox.md", line),
        }],
        &APP,
    )
    .unwrap();
}

#[test]
fn r_3_2_41_to_do_shows_a_ticked_subtask_under_its_open_parent() {
    // R-3.2.41, R-3.6.45: ticking a subtask keeps it in To do, ticked, under its open parent;
    // Done leaves it out, since its tree is not done.
    let (mut s, _) = session(&[("Inbox.md", NOTE)]);
    assert_eq!(
        names(&inbox(&s, StatusChoice::Open)),
        [
            ("Plan launch", Open),
            ("Book venue", Done),
            ("Write copy", Open),
            ("Draft", Open),
            ("Send invites", Open),
            ("Tidy up", Open)
        ]
    );
    tick(&mut s, 6);
    let todo = inbox(&s, StatusChoice::Open);
    assert_eq!(todo[4].title, "Send invites");
    assert_eq!(todo[4].status, Done);
    assert_eq!(todo.len(), 6);
    assert_eq!(names(&inbox(&s, StatusChoice::Done)), [] as [(&str, _); 0]);
    // As written (no choice), a list is what its query matches: the open tasks only.
    let plain = s
        .query_tasks(&TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        })
        .unwrap();
    assert_eq!(
        titles(&plain),
        ["Plan launch", "Write copy", "Draft", "Tidy up"]
    );
}

#[test]
fn r_3_2_41_ticking_a_parent_takes_its_subtree_out_of_to_do_and_reopening_brings_it_back() {
    // R-3.2.41, R-3.6.67: a ticked parent takes its subtasks with it (none is lifted to the
    // top); Done shows the tree whole, its open rows with their own checkbox and the parent's
    // completion; reopening brings the list back exactly, and the file byte for byte.
    let (mut s, _) = session(&[("Inbox.md", NOTE)]);
    let before = inbox(&s, StatusChoice::Open);
    tick(&mut s, 2);
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert_eq!(
        text.lines().skip(2).collect::<Vec<_>>(),
        NOTE.lines().skip(2).collect::<Vec<_>>(),
        "only the parent's line changes"
    );
    assert_eq!(names(&inbox(&s, StatusChoice::Open)), [("Tidy up", Open)]);
    let done = inbox(&s, StatusChoice::Done);
    assert_eq!(
        names(&done),
        [
            ("Plan launch", Done),
            ("Write copy", Open),
            ("Draft", Open),
            ("Send invites", Open),
            ("Book venue", Done)
        ]
    );
    // The open rows carry the parent's completion, so a list grouped by completion day keeps
    // them with it (R-3.10.28); the parent still counts 1 of 3.
    assert_eq!(done[1].done, done[0].done);
    assert_eq!(done[1].done_time, done[0].done_time);
    assert_eq!(done[1].status_name, None);
    assert_eq!(
        done[0].progress,
        Some(crate::index::Progress { done: 1, total: 3 })
    );
    reopen(&mut s, 2);
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, NOTE);
    assert_eq!(inbox(&s, StatusChoice::Open), before);
}

#[test]
fn r_3_2_41_a_ticked_mid_level_task_takes_its_own_subtasks_with_it() {
    // R-3.2.41: ticking a subtask with subtasks of its own keeps it in To do under its open
    // parent, its own subtasks closed with it and shown under it there, since the whole tree of
    // an open top-level task stays in To do; Done leaves them out (R-3.2.41, assumed 2026-12-01,
    // not confirmed; 'Draft' used to land in Done on its own).
    let (mut s, _) = session(&[("Inbox.md", NOTE)]);
    tick(&mut s, 4);
    let todo = inbox(&s, StatusChoice::Open);
    assert_eq!(
        names(&todo),
        [
            ("Plan launch", Open),
            ("Book venue", Done),
            ("Write copy", Done),
            ("Draft", Open),
            ("Send invites", Open),
            ("Tidy up", Open)
        ]
    );
    // 'Draft' shows closed: its row carries the completion of 'Write copy', which closes it.
    assert_eq!(todo[3].done, todo[2].done);
    assert!(todo[3].done.is_some());
    assert_eq!(names(&inbox(&s, StatusChoice::Done)), [] as [(&str, _); 0]);
    // All lists every task, each once.
    assert_eq!(inbox(&s, StatusChoice::All).len(), 6);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 32, ..proptest::prelude::ProptestConfig::default() })]

    /// R-3.2.41: closing any task, then reopening it, leaves the note byte for byte as it was
    /// and To do exactly as it was; while it is closed, every task under it in To do counts as
    /// closed with it, and none is there when it is a top-level task (the whole tree of an open
    /// top-level task stays in To do: assumed 2026-12-01, not confirmed).
    #[test]
    fn r_3_2_41_closing_then_reopening_a_task_restores_the_list_and_the_file(
        tasks in proptest::collection::vec((0usize..4, 0u8..3), 2..12),
        pick in 0usize..12,
    ) {
        let text = crate::index::tree::nested_note(&tasks, true);
        let (mut s, _) = session(&[("Inbox.md", &text)]);
        // An open task to close: its line is its position plus 2.
        let open: Vec<usize> = tasks.iter().enumerate().filter(|(_, (_, m))| *m == 0).map(|(i, _)| i).collect();
        proptest::prop_assume!(!open.is_empty());
        let i = open[pick % open.len()];
        let line = u32::try_from(i).unwrap() + 2;
        let before = inbox(&s, StatusChoice::Open);
        tick(&mut s, line);
        let todo = inbox(&s, StatusChoice::Open);
        let under: Vec<&TaskRow> = todo.iter().filter(|r| r.line > line && {
            // Rows of the closed task's subtree: deeper lines right after it.
            let own = text.lines().nth(usize::try_from(line).unwrap() - 1).unwrap();
            let indent = own.len() - own.trim_start().len();
            text.lines().skip(usize::try_from(line).unwrap()).take(usize::try_from(r.line - line).unwrap())
                .all(|l| l.len() - l.trim_start().len() > indent)
        }).collect();
        // A top-level task: its line is not indented.
        let top = text.lines().nth(usize::try_from(line).unwrap() - 1).unwrap().starts_with('-');
        proptest::prop_assert!(!top || under.is_empty(), "{:?}", under.iter().map(|r| &r.title).collect::<Vec<_>>());
        proptest::prop_assert!(under.iter().all(|r| r.done.is_some() || r.cancelled.is_some()));
        reopen(&mut s, line);
        proptest::prop_assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, text);
        proptest::prop_assert_eq!(inbox(&s, StatusChoice::Open), before);
    }
}

fn todo_for(s: &Session, list: &TaskQuery, assign: Option<&Assignee>) -> Vec<TaskRow> {
    s.query_tasks_for(list, Some(StatusChoice::Open), assign)
        .unwrap()
        .tasks
        .unwrap()
}

fn query(text: &str, limit: Option<usize>) -> TaskQuery {
    TaskQuery::Query {
        text: text.into(),
        limit,
    }
}

#[test]
fn r_3_2_41_to_do_shows_a_ticked_subtask_only_where_the_rest_of_the_list_matches_it() {
    // R-3.2.41, R-3.10.18, R-3.10.28: the ticked subtasks To do adds keep the list's other
    // terms and its "Assigned to" choice; only those the rest of the query matches show.
    let note = "# Inbox\n- [ ] Plan launch @assign(ana) #launch @due(2026-11-25)\n  - [x] Book venue @assign(ana) #launch @done(2026-11-20)\n  - [x] Order banners @assign(sam) #launch @done(2026-11-21)\n  - [x] Pick snacks @assign(ana) @done(2026-11-22)\n";
    let (s, _) = session(&[("Inbox.md", note)]);
    let inbox = TaskQuery::Builtin {
        view: BuiltinView::Inbox,
    };
    let ana = Assignee::Handle("ana".into());
    assert_eq!(
        names(&todo_for(&s, &inbox, Some(&ana))),
        [
            ("Plan launch #launch", Open),
            ("Book venue #launch", Done),
            ("Pick snacks", Done)
        ]
    );
    let tagged = todo_for(&s, &query("#launch", None), None);
    assert_eq!(
        names(&tagged),
        [
            ("Plan launch #launch", Open),
            ("Book venue #launch", Done),
            ("Order banners #launch", Done)
        ]
    );
    // Both at once: the tag and the assignee.
    assert_eq!(
        names(&todo_for(&s, &query("#launch", None), Some(&ana))),
        [("Plan launch #launch", Open), ("Book venue #launch", Done)]
    );
}

#[test]
fn r_3_2_41_a_limit_never_leaves_a_ticked_subtask_without_its_parent() {
    // R-3.2.41: To do shows a ticked subtask only under its parent, so a limit that cuts the
    // parent cuts the subtask too; one that keeps the parent keeps it. The limit counts the rows
    // the query matches itself, so a cut subtask never takes an open task's place: limit 1 used
    // to give an empty list, which R-3.2.41 (a limit counts the rows the query matches; assumed
    // 2026-12-01, not confirmed) says is wrong.
    let note = "# Inbox\n- [ ] Plan launch @due(2026-11-25)\n  - [x] Book venue @due(2026-11-20) @done(2026-11-19)\n- [ ] Tidy up @due(2026-11-30)\n- [ ] Pack bags @due(2026-11-28)\n  - [x] Find passport @due(2026-12-01) @done(2026-11-19)\n";
    let (s, _) = session(&[("Inbox.md", note)]);
    let rows = |limit| todo_for(&s, &query("sort: due", Some(limit)), None);
    assert_eq!(
        names(&rows(1)),
        [("Book venue", Done), ("Plan launch", Open)]
    );
    // 'Find passport' sorts after 'Tidy up', but its parent is within the limit.
    assert_eq!(
        names(&rows(2)),
        [
            ("Book venue", Done),
            ("Plan launch", Open),
            ("Pack bags", Open),
            ("Find passport", Done)
        ]
    );
    assert_eq!(
        names(&rows(3)),
        [
            ("Book venue", Done),
            ("Plan launch", Open),
            ("Pack bags", Open),
            ("Tidy up", Open),
            ("Find passport", Done)
        ]
    );
}

#[test]
fn r_3_2_41_a_limit_keeps_a_ticked_subtask_s_own_subtasks_when_they_sort_first() {
    // R-3.2.41: a ticked subtask's own subtasks show under it in To do, so a limit that keeps
    // the open top-level task keeps all three, even when the list's sort puts the sub-subtask
    // before its ticked parent (the parent must be settled first).
    let note = "# Inbox\n- [ ] Plan launch @due(2026-11-25)\n  - [x] Write copy @due(2026-11-27) @done(2026-11-19)\n    - [ ] Draft @due(2026-11-21)\n- [ ] Tidy up @due(2026-11-30)\n";
    let (s, _) = session(&[("Inbox.md", note)]);
    let rows = |limit| todo_for(&s, &query("sort: due", Some(limit)), None);
    assert_eq!(
        names(&rows(1)),
        [("Draft", Open), ("Plan launch", Open), ("Write copy", Done)]
    );
    assert_eq!(
        names(&rows(2)),
        [
            ("Draft", Open),
            ("Plan launch", Open),
            ("Write copy", Done),
            ("Tidy up", Open)
        ]
    );
}

#[test]
fn r_3_2_41_a_link_chip_to_a_task_closed_with_its_tree() {
    // R-3.2.41, R-3.6.96: a chip for an open task under a done one has no in-between status and
    // is never blocked; its status is the line's own checkbox, as a hit and a row give it, so
    // the chip matches the row the task opens to (R-3.2.41: link chips give the own checkbox;
    // assumed 2026-12-01, not confirmed).
    let note = "# Inbox\n- [x] Plan launch @done(2026-11-24)\n  - [ ] Draft @status(In progress) @blocked-by(t-b10c) @id(t-dr4f)\n- [ ] Blocker @id(t-b10c)\n";
    let (s, _) = session(&[("Inbox.md", note)]);
    let states = s.link_states(
        &vp("Inbox.md"),
        &[LinkQuery {
            kind: crate::model::LinkKind::Task,
            syntax: crate::model::LinkSyntax::Wiki,
            target: "t-dr4f".into(),
            heading: None,
            from: None,
        }],
    );
    match &states[0] {
        LinkState::Task {
            title,
            status,
            status_name,
            blocked,
            ..
        } => {
            assert_eq!(title, "Draft");
            assert_eq!(*status, Open);
            assert_eq!(*status_name, None);
            assert!(!blocked);
        }
        other => panic!("not a task: {other:?}"),
    }
}
