// SPDX-License-Identifier: AGPL-3.0-or-later
//! People and agents in task lists (docs/proposals/agent-collaboration.md step 1): the task
//! tree on each row (R-3.2.32), the "Assigned to" choice (R-3.10.28), assignees as identities
//! (R-3.2.33) and "Complete all subtasks" (R-3.10.28).

use super::*;
use crate::model::TaskStatus::{Done, Open};
use crate::query::Assignee;

const NOTE: &str = "# Inbox\n- [ ] Plan launch @assign(sam)\n  - [x] Book venue @done(2026-11-20)\n  - [ ] Write copy @assign(agent:claude)\n  - [ ] Send invites\n- [ ] Tidy up\n";

fn rows(s: &Session, text: &str, assign: Option<&Assignee>) -> Vec<TaskRow> {
    s.query_tasks_for(
        &TaskQuery::Query {
            limit: None,
            text: text.into(),
        },
        None,
        assign,
    )
    .unwrap()
    .tasks
    .unwrap()
}

fn titles(rows: &[TaskRow]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn r_3_10_28_rows_carry_parent_depth_and_progress() {
    // R-3.2.32, R-3.10.28: a list's rows name their parent, depth and progress.
    let (s, _) = session(&[("Inbox.md", NOTE)]);
    let all = rows(&s, "", None);
    assert_eq!(
        titles(&all),
        ["Plan launch", "Write copy", "Send invites", "Tidy up"]
    );
    assert_eq!(
        all[0].progress,
        Some(crate::index::Progress { done: 1, total: 3 })
    );
    assert_eq!(all[0].depth, 0);
    assert_eq!(all[0].parent, None);
    let copy = &all[1];
    assert_eq!(copy.depth, 1);
    assert_eq!(
        copy.parent.as_ref().map(|p| (p.line, p.title.as_str())),
        Some((2, "Plan launch"))
    );
    assert_eq!(copy.progress, None);
    assert_eq!(all[3].parent, None);
}

#[test]
fn r_3_10_28_the_assigned_to_choice_narrows_any_list() {
    // R-3.10.28: the choice is an `assign:` term ANDed with the list's own filter, on built-in
    // lists, projects and queries alike, beside the status choice.
    let (s, _) = session(&[("Inbox.md", NOTE)]);
    let claude = Assignee::Handle("agent:claude".into());
    assert_eq!(titles(&rows(&s, "", Some(&claude))), ["Write copy"]);
    assert_eq!(
        titles(&rows(&s, "", Some(&Assignee::Handle("SAM".into())))),
        ["Plan launch"]
    );
    assert_eq!(
        titles(&rows(&s, "", Some(&Assignee::None))),
        ["Send invites", "Tidy up"]
    );
    // An OR filter stays whole: (a or b) and the assignee.
    assert_eq!(
        titles(&rows(&s, "copy or tidy", Some(&Assignee::None))),
        ["Tidy up"]
    );
    // No handle on this device: `me` matches nobody (R-3.2.13).
    assert_eq!(titles(&rows(&s, "", Some(&Assignee::Me))), [] as [&str; 0]);
    let inbox = s
        .query_tasks_for(
            &TaskQuery::Builtin {
                view: BuiltinView::Inbox,
            },
            Some(StatusChoice::All),
            Some(&claude),
        )
        .unwrap();
    assert_eq!(titles(&inbox.tasks.unwrap()), ["Write copy"]);
    // The assignee list the choice offers: everyone assigned in the vault, once each, sorted.
    assert_eq!(s.list_assignees(), ["agent:claude", "sam"]);
}

#[test]
fn r_3_10_28_the_assigned_to_choice_changes_neither_defaults_nor_status_fixed() {
    // R-3.10.28: the choice changes neither `status_fixed` nor `defaults`; R-3.6.68: a task
    // added while the list is narrowed to an assignee is not assigned to them.
    let (s, _) = session(&[("Inbox.md", NOTE)]);
    let sam = Assignee::Handle("sam".into());
    for text in ["project:X", "is:done", "#home", "#home due:today"] {
        let list = TaskQuery::Query {
            limit: None,
            text: text.into(),
        };
        let plain = s.query_tasks_for(&list, None, None).unwrap();
        for who in [&sam, &Assignee::None, &Assignee::Me] {
            let narrowed = s.query_tasks_for(&list, None, Some(who)).unwrap();
            assert_eq!(narrowed.defaults, plain.defaults, "{text}");
            assert_eq!(narrowed.status_fixed, plain.status_fixed, "{text}");
        }
    }
    let done = s
        .query_tasks_for(
            &TaskQuery::Query {
                limit: None,
                text: "is:done".into(),
            },
            None,
            Some(&sam),
        )
        .unwrap();
    assert!(done.status_fixed);
    let tagged = s
        .query_tasks_for(
            &TaskQuery::Query {
                limit: None,
                text: "#home".into(),
            },
            None,
            Some(&sam),
        )
        .unwrap();
    assert_eq!(
        tagged.defaults,
        Some(TaskDefaults {
            tag: Some("home".into()),
            ..TaskDefaults::default()
        })
    );
}

#[test]
fn r_3_10_28_complete_subtasks_is_one_undoable_change() {
    // R-3.10.28: every open subtask completed, the parent left open, one change; one undo
    // restores the note.
    let (mut s, _) = session(&[("Inbox.md", NOTE)]);
    let result = s
        .apply_ops(
            &[Op::CompleteSubtasks {
                task: at("Inbox.md", 2),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(result.changes.len(), 1);
    let all = rows(&s, "is:open or is:done", None);
    let state: Vec<(&str, crate::model::TaskStatus)> =
        all.iter().map(|r| (r.title.as_str(), r.status)).collect();
    assert_eq!(
        state,
        [
            ("Plan launch", Open),
            ("Book venue", Done),
            ("Write copy", Done),
            ("Send invites", Done),
            ("Tidy up", Open)
        ]
    );
    assert_eq!(
        all[0].progress,
        Some(crate::index::Progress { done: 3, total: 3 })
    );
    s.undo(result.changes[0].as_str(), &APP).unwrap();
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, NOTE);
}

#[test]
fn r_3_10_28_completing_a_parent_leaves_its_subtasks_as_they_are() {
    // R-3.6.67: ticking the parent changes only its own line.
    let (mut s, _) = session(&[("Inbox.md", NOTE)]);
    s.apply_ops(
        &[Op::Complete {
            task: at("Inbox.md", 2),
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert!(
        text.contains("  - [ ] Write copy @assign(agent:claude)\n  - [ ] Send invites\n"),
        "{text}"
    );
    assert!(
        text.starts_with("# Inbox\n- [x] Plan launch @assign(sam) @done("),
        "{text}"
    );
}

#[test]
fn r_3_10_2_rows_and_the_assigned_to_choice_have_the_app_s_shape() {
    // R-3.10.2: a row's fields, its parent's and progress's, are types.ts's; the choice is
    // `"me"`, `"none"` or `{ "handle": … }` (types.ts `AssignChoice`).
    let (s, _) = session(&[("Inbox.md", NOTE)]);
    let all = rows(&s, "", None);
    assert_eq!(json_fields(&all[1]), app_type_fields("TaskRow"));
    assert_eq!(
        json_fields(all[1].parent.as_ref().unwrap()),
        app_type_fields("RelatedTask")
    );
    assert_eq!(
        json_fields(&all[0].progress.unwrap()),
        app_type_fields("Progress")
    );
    assert_eq!(
        serde_json::to_value(Assignee::Me).unwrap(),
        serde_json::json!("me")
    );
    assert_eq!(
        serde_json::to_value(Assignee::None).unwrap(),
        serde_json::json!("none")
    );
    assert_eq!(
        serde_json::to_value(Assignee::Handle("agent:claude".into())).unwrap(),
        serde_json::json!({ "handle": "agent:claude" })
    );
}
