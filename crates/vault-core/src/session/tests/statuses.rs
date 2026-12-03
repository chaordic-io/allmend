// SPDX-License-Identifier: AGPL-3.0-or-later
//! Statuses, named priorities and done or archived projects through the session (R-3.1.65 to
//! R-3.1.67, R-3.2.30, R-3.2.31, R-3.10.24;
//! docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md,
//! docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md).

use super::*;
use crate::ops::FieldChange;
use crate::project::ProjectStatus;

fn apply(s: &mut Session, ops: &[Op]) -> ApplyResult {
    s.apply_ops(ops, &APP).unwrap()
}

fn text(s: &Session, path: &str) -> String {
    s.read_note(&vp(path)).unwrap().text
}

fn query(s: &Session, text: &str) -> Vec<String> {
    s.query_tasks(&TaskQuery::Query {
        limit: None,
        text: text.into(),
    })
    .unwrap()
    .tasks
    .unwrap()
    .into_iter()
    .map(|t| t.title)
    .collect()
}

fn set_status(line: u32, status: Option<&str>) -> Op {
    Op::SetStatus {
        task: at("Inbox.md", line),
        status: status.map(str::to_owned),
    }
}

const INBOX: &str = "# Inbox\n- [ ] Draft @status(in progress)\n- [x] Sent @status(Blocked) @done(2026-11-20)\n- [ ] Odd @status(Someday)\n- [ ] Plain\n";

#[test]
fn r_3_10_24_rows_carry_the_status_as_the_config_spells_it() {
    // R-3.1.65, R-3.10.24: an open task's status as configured, else as written; none on a
    // closed task; the summary lists the vault's statuses.
    let (s, _) = session(&[("Inbox.md", INBOX)]);
    assert_eq!(s.summary().statuses, ["In progress", "Blocked", "Waiting"]);
    let rows = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: "is:open or is:done".into(),
        })
        .unwrap()
        .tasks
        .unwrap();
    let shown: Vec<(&str, Option<&str>)> = rows
        .iter()
        .map(|r| (r.title.as_str(), r.status_name.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Draft", Some("In progress")),
            ("Sent", None),
            ("Odd", Some("Someday")),
            ("Plain", None),
        ]
    );
    assert_eq!(query(&s, "status:\"In Progress\""), ["Draft"]);
    assert_eq!(query(&s, "status:none"), ["Plain"]);
    assert_eq!(query(&s, "status:none is:done"), ["Sent"]);
}

#[test]
fn r_3_2_25_group_status_orders_to_do_statuses_others_done_cancelled() {
    // R-3.2.25: no status, the vault's statuses in config order, names it does not define, done,
    // cancelled.
    let (s, _) = session(&[(
        "Inbox.md",
        "- [-] Dropped @cancelled(2026-11-20)\n- [ ] W @status(Waiting)\n- [x] Shipped @done(2026-11-20)\n- [ ] Z @status(zebra)\n- [ ] T\n- [ ] B @status(Blocked)\n- [ ] A @status(aardvark)\n- [ ] P @status(In progress)\n",
    )]);
    let r = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: "is:open or is:done or is:cancelled\ngroup: status".into(),
        })
        .unwrap();
    let titles: Vec<&str> = r
        .tasks
        .as_ref()
        .unwrap()
        .iter()
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(titles, ["T", "P", "B", "W", "A", "Z", "Shipped", "Dropped"]);
    // The list carries the vault's statuses, so a merge orders the groups as it does.
    assert_eq!(r.statuses, ["In progress", "Blocked", "Waiting"]);
    let ungrouped = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: "is:open".into(),
        })
        .unwrap();
    assert_eq!(ungrouped.statuses, Vec::<String>::new());
    assert!(
        r.tasks
            .unwrap()
            .iter()
            .all(|t| t.group == Some(crate::query::Group::Status))
    );
}

#[test]
fn r_3_1_66_the_status_op_checks_the_name_and_reopens() {
    // R-3.1.66: a status the vault defines, written as it spells it; none removes it; either
    // reopens a closed task; another name is `invalid` and nothing is written.
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    apply(&mut s, &[set_status(5, Some("waiting"))]);
    assert!(text(&s, "Inbox.md").contains("\n- [ ] Plain @status(Waiting) @id("));
    apply(&mut s, &[set_status(3, Some("In progress"))]);
    assert!(text(&s, "Inbox.md").contains("\n- [ ] Sent @status(In progress) @id("));
    apply(&mut s, &[set_status(2, None)]);
    assert!(text(&s, "Inbox.md").contains("\n- [ ] Draft @id("));
    let before = text(&s, "Inbox.md");
    let err = s
        .apply_ops(&[set_status(4, Some("Someday"))], &APP)
        .unwrap_err();
    assert_eq!((err.code, err.field), ("invalid", Some("status")));
    assert_eq!(text(&s, "Inbox.md"), before);
    // Completing clears it (R-3.1.46).
    apply(
        &mut s,
        &[Op::Complete {
            task: at("Inbox.md", 5),
            outcome: None,
            option: None,
        }],
    );
    let after = text(&s, "Inbox.md");
    let plain = after.lines().find(|l| l.contains("Plain")).unwrap();
    assert!(
        plain.starts_with("- [x] Plain @done(") && !plain.contains("@status"),
        "{plain}"
    );
}

#[test]
fn r_3_1_66_field_changes_check_priorities_and_statuses() {
    // R-3.1.18, R-3.1.66: `update_task`'s `p` is a level, its `status` one of the vault's.
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    let update = |key: &str, value: &str| Op::UpdateTask {
        task: at("Inbox.md", 5),
        changes: vec![FieldChange::Set {
            key: key.into(),
            value: Some(value.into()),
        }],
    };
    for (key, value) in [("p", "1"), ("p", "High"), ("status", "Someday")] {
        let err = s.apply_ops(&[update(key, value)], &APP).unwrap_err();
        assert_eq!(err.code, "invalid", "{key}={value}");
    }
    apply(&mut s, &[update("p", "low"), update("status", "BLOCKED")]);
    assert!(
        text(&s, "Inbox.md").contains("\n- [ ] Plain @status(Blocked) @p(low) @id("),
        "{}",
        text(&s, "Inbox.md")
    );
}

const TRIP: &str = "---\ntype: project\nkey: trip\n---\n# Plan a trip\n- [ ] Book flights @due(2026-11-25)\n- [ ] Pack @every(day) @due(2026-11-25)\n- [x] Pick dates @done(2026-11-01)\n";
const SUB: &str =
    "---\ntype: project\nkey: hotel\n---\n# Hotel\n- [ ] Book hotel @due(2026-11-25)\n";
const HOME: &str = "---\ntype: project\nkey: home\n---\n# Home\n- [ ] Fix tap @due(2026-11-25) @project(trip)\n- [ ] Water plants @due(2026-11-25)\n";

fn trip() -> Session {
    session(&[
        ("Trip/index.md", TRIP),
        ("Trip/Hotel/index.md", SUB),
        ("Home/index.md", HOME),
    ])
    .0
}

fn statuses(s: &Session) -> Vec<(String, ProjectStatus, usize)> {
    s.list_projects()
        .into_iter()
        .map(|p| (p.key, p.status, p.open_tasks))
        .collect()
}

fn archive(folder: &str, complete_open: bool) -> Op {
    Op::SetProjectStatus {
        folder: folder.into(),
        status: ProjectStatus::Archived,
        complete_open,
    }
}

#[test]
fn r_3_2_31_a_closed_project_s_open_tasks_leave_the_lists_unless_named() {
    // R-3.2.31, R-3.10.24: archiving writes `status:`; the project is listed as archived and
    // its sub-project with its own status (R-3.1.67: a project's status is its own `status:`),
    // each with its count; their open tasks leave Today and views (a task
    // whose `@project` names it too), and come back in a query naming either.
    let mut s = trip();
    let today = TaskQuery::Builtin {
        view: BuiltinView::Today,
    };
    let titles = |s: &Session, q: &TaskQuery| -> Vec<String> {
        s.query_tasks(q)
            .unwrap()
            .tasks
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect()
    };
    assert_eq!(titles(&s, &today).len(), 5);
    let r = apply(&mut s, &[archive("Trip", false)]);
    assert_eq!(r.changes.len(), 1);
    assert!(
        text(&s, "Trip/index.md")
            .starts_with("---\ntype: project\nkey: trip\nstatus: archived\n---\n")
    );
    assert_eq!(
        statuses(&s),
        [
            ("home".to_owned(), ProjectStatus::Active, 1),
            ("trip".to_owned(), ProjectStatus::Archived, 4),
            ("hotel".to_owned(), ProjectStatus::Active, 1),
        ]
    );
    assert_eq!(titles(&s, &today), ["Water plants"]);
    assert_eq!(query(&s, "due:today"), ["Water plants"]);
    let mut named = query(&s, "project:trip");
    named.sort();
    assert_eq!(named, ["Book flights", "Book hotel", "Fix tap", "Pack"]);
    assert_eq!(query(&s, "project:Hotel"), ["Book hotel"]);
    assert_eq!(
        titles(&s, &TaskQuery::Project { key: "trip".into() }).len(),
        4
    );
    // Done tasks stay (R-3.2.31).
    assert_eq!(query(&s, "is:done"), ["Pick dates"]);
    // Undone, everything is back.
    s.undo(&r.changes[0].to_string(), &APP).unwrap();
    assert_eq!(titles(&s, &today).len(), 5);
}

#[test]
fn r_3_1_67_a_sub_project_of_a_closed_project_lists_its_own_status() {
    // R-3.1.67, R-3.10.24: `ProjectSummary.status` is the project's own `status:`, so a
    // sub-project inside an archived project is listed as paused (or active), not archived; the
    // app works out that it is closed (R-3.6.60), and its own status stays settable.
    let paused = SUB.replace("key: hotel\n", "key: hotel\nstatus: paused\n");
    let (mut s, _) = session(&[
        ("Trip/index.md", TRIP),
        ("Trip/Hotel/index.md", paused.as_str()),
        ("Home/index.md", HOME),
    ]);
    apply(&mut s, &[archive("Trip", false)]);
    assert_eq!(
        statuses(&s),
        [
            ("home".to_owned(), ProjectStatus::Active, 1),
            ("trip".to_owned(), ProjectStatus::Archived, 4),
            ("hotel".to_owned(), ProjectStatus::Paused, 1),
        ]
    );
    // Its tasks still leave the lists with the outer project (R-3.2.31).
    assert_eq!(query(&s, ""), ["Water plants"]);
}

#[test]
fn r_3_1_67_complete_open_completes_every_open_task_first() {
    // R-3.1.67: "Complete them": every open task of the project's list, sub-projects and
    // `@project` tasks included, each its own change, then the status; a recurring task's next
    // instance stays open, out of the lists with the project.
    let mut s = trip();
    let r = apply(
        &mut s,
        &[Op::SetProjectStatus {
            folder: "Trip".into(),
            status: ProjectStatus::Done,
            complete_open: true,
        }],
    );
    assert_eq!(r.changes.len(), 5);
    let trip = text(&s, "Trip/index.md");
    assert!(trip.contains("status: done\n"), "{trip}");
    assert!(
        trip.contains("- [x] Book flights @due(2026-11-25) @done("),
        "{trip}"
    );
    assert!(
        trip.contains("- [ ] Pack @due(2026-11-26) @every(day) @prev("),
        "{trip}"
    );
    assert!(text(&s, "Trip/Hotel/index.md").contains("- [x] Book hotel"));
    assert!(text(&s, "Home/index.md").contains("- [x] Fix tap"));
    assert!(text(&s, "Home/index.md").contains("- [ ] Water plants"));
    assert_eq!(query(&s, "project:trip"), ["Pack"]);
    assert_eq!(query(&s, ""), ["Water plants"]);
    // The same status again writes nothing; a plain folder is refused.
    let again = apply(
        &mut s,
        &[Op::SetProjectStatus {
            folder: "Trip".into(),
            status: ProjectStatus::Done,
            complete_open: false,
        }],
    );
    assert_eq!(again.changes, []);
    let err = s.apply_ops(&[archive("Nowhere", false)], &APP).unwrap_err();
    assert_eq!(err.code, "invalid");
}

#[test]
fn r_3_3_58_find_project_by_key_folder_title_or_name() {
    // R-3.3.58 (`allmend project status`): by key, by folder path, else by name.
    let s = trip();
    for name in ["trip", "Trip", "/Trip/", "TRIP", "Trip/Hotel", "hotel"] {
        assert!(s.find_project(name).is_some(), "{name}");
    }
    assert_eq!(s.find_project("Trip/Hotel").unwrap().key, "hotel");
    assert!(s.find_project("nope").is_none());
}
