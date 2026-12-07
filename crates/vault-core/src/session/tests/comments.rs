// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task comments through the session (R-3.1.89, R-3.10.51): `add_comment`, `edit_comment` and
//! `delete_comment` as ops, attributed to the caller, and `TaskDetail.comments`.

use super::*;

const TASKS: &str = "# Plan\n\n- [ ] Draft the venue shortlist @assign(agent:claude) @id(t-venu)\n  Find three venues.\n  - [ ] Check catering\n- [ ] Book it @id(t-book)\n";

fn add(task: TaskAddress, text: &str) -> Op {
    Op::AddComment {
        task,
        text: text.to_owned(),
    }
}

fn venue() -> TaskAddress {
    at("Plan.md", 3)
}

fn text(s: &Session) -> String {
    s.read_note(&vp("Plan.md")).unwrap().text
}

#[test]
fn r_3_10_51_a_comment_is_written_with_the_time_and_the_caller() {
    // R-3.1.89, R-3.10.51: the time now, local in the vault's zone, and the actor as written.
    let (mut s, _) = session(&[("Plan.md", TASKS), ("Venues.md", "# Venues\n")]);
    let agent = Actor::Agent("claude".into());
    let r = s
        .apply_ops(&[add(venue(), "5 venues found, see [[Venues]]")], &agent)
        .unwrap();
    assert!(r.change.is_some());
    s.apply_ops(&[add(venue(), "Go with Hall B\n\nIt is nearest.")], &APP)
        .unwrap();
    assert_eq!(
        text(&s),
        "# Plan\n\n- [ ] Draft the venue shortlist @assign(agent:claude) @id(t-venu)\n  Find three venues.\n  Comments:\n    - 2026-11-25 10:00 agent:claude: 5 venues found, see [[Venues]]\n    - 2026-11-25 10:00 app: Go with Hall B\n\n      It is nearest.\n  - [ ] Check catering\n- [ ] Book it @id(t-book)\n"
    );
    let detail = s.get_task(&venue()).unwrap();
    let shown: Vec<_> = detail
        .comments
        .iter()
        .map(|c| {
            (
                c.at.as_deref(),
                c.author.as_deref(),
                c.text.as_str(),
                c.line,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                Some("2026-11-25 10:00"),
                Some("agent:claude"),
                "5 venues found, see [[Venues]]",
                6
            ),
            (
                Some("2026-11-25 10:00"),
                Some("app"),
                "Go with Hall B\n\nIt is nearest.",
                7
            ),
        ]
    );
    // Every write has its actor (R-3.3.9).
    let actors: Vec<String> = detail
        .history
        .iter()
        .take(2)
        .map(|c| c.actor.to_string())
        .collect();
    assert_eq!(actors, ["app", "agent:claude"]);
    // The comment's link is the task's: the note it names has the task's line as a backlink
    // (R-3.2.23).
    let back = s.backlinks_to(&crate::index::BacklinkTarget::Note(vp("Venues.md")));
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].line, 6);
}

#[test]
fn r_3_10_51_the_time_is_local_in_the_vault_s_zone() {
    // R-3.1.89: the vault's zone, not the viewer's: 10:00 UTC is 11:00 in Zurich.
    let fs = Arc::new(MemoryFs::new());
    let (mut s, _) = session_configured(
        fs,
        VaultConfig::new("Personal", "Europe/Zurich"),
        &[("Plan.md", TASKS)],
    );
    let s = {
        s = s.with_now(now_in("UTC"));
        s.apply_ops(&[add(venue(), "x")], &APP).unwrap();
        s
    };
    assert_eq!(
        s.get_task(&venue()).unwrap().comments[0].at.as_deref(),
        Some("2026-11-25 11:00")
    );
}

#[test]
fn r_3_10_51_only_the_author_edits_or_deletes_and_only_while_unchanged() {
    // R-3.1.89 (§Q3 (a)): your own comments, conditional on the text you read.
    let (mut s, _) = session(&[("Plan.md", TASKS)]);
    let agent = Actor::Agent("claude".into());
    s.apply_ops(&[add(venue(), "mine")], &agent).unwrap();
    s.apply_ops(&[add(venue(), "the app's")], &APP).unwrap();
    let edit = |index: usize, text: &str, expected: Option<&str>| Op::EditComment {
        task: venue(),
        index,
        text: text.to_owned(),
        expected: expected.map(str::to_owned),
    };
    let delete = |index: usize, expected: Option<&str>| Op::DeleteComment {
        task: venue(),
        index,
        expected: expected.map(str::to_owned),
    };
    // Someone else's: `invalid`, with the refusal the app words; nothing written.
    let before = text(&s);
    let e = s
        .apply_ops(&[edit(0, "taken over", None)], &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(
        e.refusal,
        Some(crate::session::Refusal::NotOwnComment {
            index: 0,
            author: Some("agent:claude".into())
        })
    );
    let e = s.apply_ops(&[delete(1, None)], &agent).unwrap_err();
    assert_eq!(e.code, "invalid");
    // Changed since it was read: `conflict`.
    let e = s
        .apply_ops(&[edit(0, "x", Some("what I read"))], &agent)
        .unwrap_err();
    assert_eq!(e.code, "conflict");
    // No such comment: `notFound`.
    let e = s.apply_ops(&[delete(5, None)], &APP).unwrap_err();
    assert_eq!(e.code, "notFound");
    assert_eq!(text(&s), before);
    // Your own: edited, then deleted.
    s.apply_ops(&[edit(0, "mine, edited", Some("mine"))], &agent)
        .unwrap();
    s.apply_ops(&[delete(1, Some("the app's"))], &APP).unwrap();
    let detail = s.get_task(&venue()).unwrap();
    let texts: Vec<&str> = detail.comments.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["mine, edited"]);
    // The last one takes the list with it.
    s.apply_ops(&[delete(0, None)], &agent).unwrap();
    assert_eq!(text(&s), TASKS);
}

#[test]
fn r_3_10_51_a_blank_or_markdown_comment_is_invalid() {
    let (mut s, _) = session(&[("Plan.md", TASKS)]);
    for bad in ["  ", "x\n- [ ] a task"] {
        let e = s.apply_ops(&[add(venue(), bad)], &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{bad:?}");
    }
    assert_eq!(text(&s), TASKS);
}

#[test]
fn r_3_10_51_the_ops_round_trip_as_json() {
    // The app's `applyOps` sends them as JSON (R-3.10.4).
    let op: Op = serde_json::from_str(
        r#"{"kind":"edit_comment","task":{"vault":"v1","path":"Plan.md","line":3,"id":null},"index":1,"text":"x","expected":"y"}"#,
    )
    .unwrap();
    assert_eq!(
        op,
        Op::EditComment {
            task: venue(),
            index: 1,
            text: "x".into(),
            expected: Some("y".into())
        }
    );
    let op: Op = serde_json::from_str(
        r#"{"kind":"delete_comment","task":{"vault":"v1","path":"Plan.md","line":3,"id":null},"index":0}"#,
    )
    .unwrap();
    assert!(matches!(op, Op::DeleteComment { expected: None, .. }));
    let op: Op = serde_json::from_str(
        r#"{"kind":"add_comment","task":{"vault":"v1","path":"Plan.md","line":3,"id":null},"text":"hi"}"#,
    )
    .unwrap();
    assert_eq!(op, add(venue(), "hi"));
}
