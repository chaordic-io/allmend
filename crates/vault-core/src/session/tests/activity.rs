// SPDX-License-Identifier: AGPL-3.0-or-later
//! The activity of each change in the Changes feed (R-3.3.95, R-3.10.35): the events, the
//! blocker's title and whether it asks a person, as the vault is now.

// Writes `text` over `path` as `actor`.
use super::write_text_as as write_as;
use super::*;
use crate::history::EventKind;

fn newest(s: &Session) -> ChangeEntry {
    s.history(&HistoryFilter::default())
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

const PLAN: &str = "# Plan\n\n- [ ] Book the venue @assign(agent:claude) @id(t-book)\n";
const DECISIONS: &str = "# Decisions\n\n- [ ] Which venue? @id(t-pick)\n- [ ] Ask the bot @assign(agent:bot) @id(t-bot1)\n";

#[test]
fn r_3_10_35_each_change_carries_its_task_events() {
    let (mut s, _) = session(&[("Plan.md", PLAN), ("Decisions.md", DECISIONS)]);
    let claude = Actor::Agent("claude".into());
    write_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [x] Book the venue @assign(agent:claude) @id(t-book)\n",
        &claude,
    );
    let e = newest(&s);
    assert_eq!(e.actor, claude);
    assert_eq!(e.events.len(), 1);
    let done = &e.events[0];
    assert_eq!(done.kind, EventKind::Completed);
    assert_eq!(done.task.as_deref(), Some("t-book"));
    assert_eq!(done.title, "Book the venue");
    assert!(!done.asks);
    // The note's first write is listed with a created event per task.
    let all = s.history(&HistoryFilter::default()).unwrap();
    let first = all
        .iter()
        .find(|c| c.paths == [vp("Plan.md")] && c.op == crate::history::ChangeOp::Create)
        .unwrap();
    assert_eq!(
        first.events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [EventKind::Created, EventKind::Assigned]
    );
    assert_eq!(first.events[1].value.as_deref(), Some("agent:claude"));
    // `unassigned` carries the handle taken off.
    write_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [x] Book the venue @id(t-book)\n",
        &APP,
    );
    let off = newest(&s);
    assert_eq!(off.events.len(), 1);
    assert_eq!(off.events[0].kind, EventKind::Unassigned);
    assert_eq!(off.events[0].value.as_deref(), Some("agent:claude"));
}

#[test]
fn r_3_10_35_a_blocker_on_a_persons_decision_asks_and_is_named_now() {
    let (mut s, _) = session(&[("Plan.md", PLAN), ("Decisions.md", DECISIONS)]);
    let claude = Actor::Agent("claude".into());
    write_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [ ] Book the venue @assign(agent:claude) @blocked-by(t-pick) @blocked-by(t-bot1) @blocked-by(t-none) @id(t-book)\n",
        &claude,
    );
    let e = newest(&s);
    let blockers: Vec<(Option<&str>, Option<&str>, bool)> = e
        .events
        .iter()
        .filter(|e| e.kind == EventKind::BlockerAdded)
        .map(|e| (e.blocker.as_deref(), e.blocker_title.as_deref(), e.asks))
        .collect();
    assert_eq!(
        blockers,
        [
            // Open and assigned to nobody: a person is to answer it.
            (Some("t-pick"), Some("Which venue?"), true),
            // Assigned to an agent: no question for a person.
            (Some("t-bot1"), Some("Ask the bot"), false),
            // No task has the id: named by its id only.
            (Some("t-none"), None, false),
        ]
    );
    // Once the decision is answered it no longer asks, as "Waiting on you" reads it.
    write_as(
        &mut s,
        "Decisions.md",
        "# Decisions\n\n- [x] Which venue? @id(t-pick)\n  Outcome: the barn\n- [ ] Ask the bot @assign(agent:bot) @id(t-bot1)\n",
        &APP,
    );
    let again = s
        .history(&HistoryFilter {
            actor: Some(claude),
            ..HistoryFilter::default()
        })
        .unwrap();
    assert!(again[0].events.iter().all(|e| !e.asks));
    // The answer is listed as completed with its outcome.
    assert_eq!(
        newest(&s).events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [EventKind::Completed, EventKind::Outcome]
    );
}

#[test]
fn r_3_10_35_taking_a_blocker_off_a_persons_decision_names_it_but_does_not_ask() {
    let (mut s, _) = session(&[("Plan.md", PLAN), ("Decisions.md", DECISIONS)]);
    let claude = Actor::Agent("claude".into());
    let blocked =
        "# Plan\n\n- [ ] Book the venue @assign(agent:claude) @blocked-by(t-pick) @id(t-book)\n";
    write_as(&mut s, "Plan.md", blocked, &claude);
    // t-pick is still open and assigned to nobody.
    write_as(&mut s, "Plan.md", PLAN, &claude);
    let e = newest(&s);
    assert_eq!(e.events.len(), 1);
    let off = &e.events[0];
    assert_eq!(off.kind, EventKind::BlockerRemoved);
    assert_eq!(off.blocker.as_deref(), Some("t-pick"));
    assert_eq!(off.blocker_title.as_deref(), Some("Which venue?"));
    assert!(!off.asks);
}

#[test]
fn r_3_10_35_the_shape_the_app_reads() {
    let (mut s, _) = session(&[("Plan.md", PLAN)]);
    write_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [ ] Book the venue @assign(agent:claude) @id(t-book) @due(2026-12-04)\n",
        &APP,
    );
    let json = serde_json::to_value(newest(&s)).unwrap();
    assert_eq!(
        json["events"],
        serde_json::json!([{
            "kind": "due",
            "task": "t-book",
            "title": "Book the venue",
            "value": "2026-12-04",
            "blocker": null,
            "blocker_title": null,
            "asks": false,
            "context": []
        }])
    );
}

/// The strings of `export type name = | "a" | "b";` in app/src/core/types.ts, sorted.
fn app_string_union(name: &str) -> Vec<String> {
    let mut kinds: Vec<String> = app_type_body(name)
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    kinds.sort();
    kinds
}

#[test]
fn r_3_10_35_event_kinds_are_the_app_s() {
    // Every `history::EventKind` as it crosses to the app is in types.ts's `EventKind`, and no
    // more. The match makes a new variant fail to compile until it is listed here.
    let all = [
        EventKind::Created,
        EventKind::Removed,
        EventKind::Completed,
        EventKind::Reopened,
        EventKind::Cancelled,
        EventKind::Status,
        EventKind::Assigned,
        EventKind::Unassigned,
        EventKind::BlockerAdded,
        EventKind::BlockerRemoved,
        EventKind::Due,
        EventKind::Outcome,
        EventKind::Context,
        EventKind::Edited,
        EventKind::Claimed,
        EventKind::Released,
    ];
    for k in all {
        match k {
            EventKind::Created
            | EventKind::Removed
            | EventKind::Completed
            | EventKind::Reopened
            | EventKind::Cancelled
            | EventKind::Status
            | EventKind::Assigned
            | EventKind::Unassigned
            | EventKind::BlockerAdded
            | EventKind::BlockerRemoved
            | EventKind::Due
            | EventKind::Outcome
            | EventKind::Context
            | EventKind::Edited
            | EventKind::Claimed
            | EventKind::Released => {}
        }
    }
    let mut kinds: Vec<String> = all
        .iter()
        .map(|k| {
            serde_json::to_value(k)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    kinds.sort();
    kinds.dedup();
    assert_eq!(kinds.len(), all.len());
    assert_eq!(kinds, app_string_union("EventKind"));
}
