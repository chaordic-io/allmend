// SPDX-License-Identifier: AGPL-3.0-or-later
//! An agent completes only a task it holds, once it is ready (R-3.3.79;
//! docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md).

use jiff::tz::TimeZone;
use proptest::prelude::*;

use super::*;
use crate::format::ParsedNote;
use crate::ops::{ClaimRefusal, Hold};
use crate::paths::VaultPath;

fn inbox() -> VaultPath {
    VaultPath::new("Inbox.md").unwrap()
}

fn note(text: &str) -> ParsedNote {
    ParsedNote::parse(inbox(), text.to_owned())
}

fn at(index: usize) -> TaskRef {
    TaskRef {
        path: inbox(),
        index,
    }
}

/// Claude's gate at 2026-12-07T12:00Z in UTC, the default statuses, with `standing` claims.
fn gate(standing: &[(&str, StandingClaim)]) -> AgentCompletion {
    AgentCompletion {
        agent: "agent:claude".into(),
        clock: ReadyClock {
            zone: TimeZone::UTC,
            zone_name: "UTC".into(),
            now: "2026-12-07T12:00:00Z".parse().unwrap(),
        },
        claim_status: Some("In progress".into()),
        statuses: vec!["In progress".into(), "Blocked".into(), "Waiting".into()],
        standing: standing
            .iter()
            .map(|(id, c)| (TaskId::parse(id).unwrap(), c.clone()))
            .collect(),
    }
}

fn claim_by(by: &str, instance: &str) -> StandingClaim {
    StandingClaim {
        by: Some(by.into()),
        instance: Some(instance.into()),
        at: "2026-12-07T10:00:00Z".parse().unwrap(),
        assigned: true,
    }
}

fn check(g: &AgentCompletion, text: &str) -> Result<(), OpError> {
    let n = note(text);
    let set = NoteSet::from_refs([&n], inbox());
    g.check(&set, &at(0))
}

#[test]
fn r_3_3_79_an_unclaimed_task_is_refused_naming_nobody() {
    // "We should require claim for agents" (owner 2026-12-07).
    let r = check(
        &gate(&[]),
        "- [ ] Write docs @assign(agent:claude) @id(t-docs)\n",
    );
    assert!(matches!(r, Err(OpError::NotClaimed(None))), "{r:?}");
}

#[test]
fn r_3_3_79_a_task_another_agent_holds_is_refused_naming_it() {
    // R-3.3.79: the refusal says who holds it, as a claim's `held` does.
    let g = gate(&[("t-docs", claim_by("agent:codex", "c1"))]);
    let r = check(
        &g,
        "- [ ] Write docs @status(In progress) @assign(agent:codex) @id(t-docs)\n",
    );
    let Err(OpError::NotClaimed(Some(hold))) = r else {
        panic!("{r:?}");
    };
    assert_eq!(hold.by, vec!["agent:codex".to_owned()]);
    assert_eq!(hold.instance.as_deref(), Some("c1"));
    assert!(hold.since.is_some());
}

#[test]
fn r_3_3_79_any_instance_of_the_agent_counts() {
    // The holder is the agent, whichever instance claimed it (assumed 2026-12-07, not
    // confirmed); its letter case aside.
    let g = gate(&[("t-docs", claim_by("Agent:Claude", "other-instance"))]);
    let r = check(
        &g,
        "- [ ] Write docs @status(In progress) @assign(Agent:Claude) @id(t-docs)\n",
    );
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn r_3_3_79_a_hold_set_by_hand_counts_for_its_assignees() {
    // R-3.3.79: without a claim in history the holder is the task's assignees.
    let held = "- [ ] Write docs @status(In progress) @assign(agent:claude) @id(t-docs)\n";
    assert!(check(&gate(&[]), held).is_ok());
    // Assigned, but without the claim status: nobody holds it.
    let r = check(&gate(&[]), "- [ ] Write docs @assign(agent:claude)\n");
    assert!(matches!(r, Err(OpError::NotClaimed(None))), "{r:?}");
}

#[test]
fn r_3_3_79_a_claim_that_no_longer_stands_holds_nothing() {
    // History's claim by claude, but a person reassigned the task to sam since.
    let g = gate(&[("t-docs", claim_by("agent:claude", "i1"))]);
    let r = check(
        &g,
        "- [ ] Write docs @status(In progress) @assign(sam) @id(t-docs)\n",
    );
    let Err(OpError::NotClaimed(Some(hold))) = r else {
        panic!("{r:?}");
    };
    assert_eq!(hold.by, vec!["sam".to_owned()]);
}

#[test]
fn r_3_3_79_without_statuses_only_the_standing_claim_holds() {
    // A vault with `statuses = []` has no claim status: the hold is the standing claim that
    // still stands (R-3.3.79), so the agent must still be assigned.
    let no_statuses = |standing: &[(&str, StandingClaim)]| AgentCompletion {
        claim_status: None,
        statuses: vec![],
        ..gate(standing)
    };
    let g = no_statuses(&[("t-docs", claim_by("agent:claude", "i1"))]);
    let assigned = "- [ ] Write docs @assign(agent:claude) @id(t-docs)\n";
    assert!(check(&g, assigned).is_ok());
    // Released: the agent was unassigned since, so the claim no longer stands.
    let r = check(&g, "- [ ] Write docs @id(t-docs)\n");
    assert!(matches!(r, Err(OpError::NotClaimed(_))), "{r:?}");
    // Assigned, but no standing claim: nobody holds it.
    let r = check(&no_statuses(&[]), assigned);
    assert!(matches!(r, Err(OpError::NotClaimed(None))), "{r:?}");
}

#[test]
fn r_3_3_79_closed_tasks_pass_and_not_ready_comes_first() {
    // The order (decision 2026-12-07): a done or cancelled task passes (completing a done one
    // again only writes its Outcome, R-3.3.80); then not ready; then not claimed.
    let g = gate(&[]);
    assert!(check(&g, "- [x] Done @done(2026-12-01)\n").is_ok());
    assert!(check(&g, "- [-] Dropped @cancelled(2026-12-01)\n").is_ok());
    let r = check(&g, "- [ ] Later @due(2027-01-01)\n");
    assert!(
        matches!(&r, Err(OpError::NotReady(n)) if n.local == "2027-01-01"),
        "{r:?}"
    );
    assert!(matches!(
        g.check(&NoteSet::from_refs([&note("- [ ] A\n")], inbox()), &at(9)),
        Err(OpError::NoSuchTask { .. })
    ));
}

#[test]
fn r_3_3_79_every_open_subtask_must_be_held_itself() {
    // A parent's claim does not cover its subtasks (assumed 2026-12-07, not confirmed).
    let g = gate(&[("t-prnt", claim_by("agent:claude", "i1"))]);
    let text = "- [ ] Parent @status(In progress) @assign(agent:claude) @id(t-prnt)\n  - [x] Done one\n  - [ ] Mine @status(In progress) @assign(agent:claude)\n    - [ ] Nobody's\n- [ ] After\n";
    let n = note(text);
    let set = NoteSet::from_refs([&n], inbox());
    assert!(g.check(&set, &at(0)).is_ok());
    let r = g.check_subtasks(&set, &at(0));
    assert!(matches!(r, Err(OpError::NotClaimed(None))), "{r:?}");
    // Held by hand, every open subtask passes; the task after the subtree is not looked at.
    let text =
        "- [ ] Parent\n  - [ ] Mine @status(In progress) @assign(agent:claude)\n- [ ] After\n";
    let n = note(text);
    let set = NoteSet::from_refs([&n], inbox());
    assert!(g.check_subtasks(&set, &at(0)).is_ok());
}

#[test]
fn r_3_3_79_completing_a_parent_never_ends_another_s_claim_on_a_subtask() {
    // Review question vault-core-format#1 (recommended answer, assumed 2026-12-07, not
    // confirmed): completing a parent closes its open subtasks (R-3.2.41), so one held by
    // another agent refuses the completion, naming that holder; subtasks nobody holds, or the
    // agent holds, close with it.
    let g = gate(&[
        ("t-lnch", claim_by("agent:claude", "i1")),
        ("t-copy", claim_by("agent:codex", "c1")),
    ]);
    let parent = "- [ ] Launch @status(In progress) @assign(agent:claude) @id(t-lnch)\n";
    let theirs = "  - [ ] Copy @status(In progress) @assign(agent:codex) @id(t-copy)\n";
    let r = check(&g, &format!("{parent}    - [ ] Nobody's\n{theirs}"));
    let Err(OpError::NotClaimed(Some(hold))) = r else {
        panic!("{r:?}");
    };
    assert_eq!(hold.by, vec!["agent:codex".to_owned()]);
    // Deeper too: a subtask of a subtask closes with the parent as well.
    let deep = format!("{parent}  - [ ] Section\n  {theirs}");
    assert!(matches!(
        check(&g, &deep),
        Err(OpError::NotClaimed(Some(_)))
    ));
    // Nobody's and its own subtasks close with it.
    let ok = format!(
        "{parent}  - [ ] Nobody's\n  - [ ] Mine @status(In progress) @assign(agent:claude)\n- [ ] After @status(In progress) @assign(agent:codex)\n"
    );
    assert!(check(&g, &ok).is_ok(), "{:?}", check(&g, &ok));
    // A subtask already done is held by nobody.
    let done = format!("{parent}  - [x] Copy @assign(agent:codex) @id(t-copy)\n");
    assert!(check(&g, &done).is_ok());
    // An open subtask under a done or cancelled one is closed with it already (R-3.2.41):
    // completing the parent ends no claim on it (review finding vault-core-format#1).
    for closed in ["[x]", "[-]"] {
        let under = format!("{parent}  - {closed} Section\n  {theirs}");
        assert!(check(&g, &under).is_ok(), "{:?}", check(&g, &under));
    }
    // Its open sibling under an open subtask still refuses.
    let mixed = format!("{parent}  - [x] Done\n  - [ ] Section\n  {theirs}");
    assert!(matches!(
        check(&g, &mixed),
        Err(OpError::NotClaimed(Some(_)))
    ));
}

#[test]
fn r_3_3_79_the_not_claimed_refusal_s_shape() {
    // R-3.3.79: MCP's `claim_refused` data and the app's refusal.
    let none = ClaimRefusal::NotClaimed { hold: None };
    let json = serde_json::to_value(&none).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "reason": "not_claimed", "hold": null })
    );
    assert_eq!(serde_json::from_value::<ClaimRefusal>(json).unwrap(), none);
    assert!(none.to_string().contains("nobody has claimed the task"));
    assert!(none.to_string().contains("only a task it has claimed"));
    let hold = Hold {
        by: vec!["agent:codex".into()],
        instance: Some("c1".into()),
        since: Some("2026-12-07T10:00:00Z".parse().unwrap()),
        stale: false,
    };
    let by_codex = ClaimRefusal::NotClaimed {
        hold: Some(hold.clone()),
    };
    assert_eq!(
        serde_json::to_value(&by_codex).unwrap(),
        serde_json::json!({
            "reason": "not_claimed",
            "hold": {
                "by": ["agent:codex"],
                "instance": "c1",
                "since": "2026-12-07T10:00:00Z",
                "stale": false,
            },
        })
    );
    // The op error reads as the refusal.
    assert_eq!(
        OpError::NotClaimed(Some(Box::new(hold))).to_string(),
        by_codex.to_string()
    );
    assert!(
        by_codex
            .to_string()
            .starts_with("the task is held by agent:codex (instance c1)"),
        "{by_codex}"
    );
}

proptest! {
    #[test]
    fn r_3_3_79_only_the_agent_s_own_hold_passes(
        holder in prop::sample::select(vec!["agent:claude", "AGENT:claude", "agent:codex", "sam"]),
        with_status in any::<bool>(),
        done in any::<bool>(),
    ) {
        // Invariant: an open, ready task passes exactly when it shows the claim status and the
        // agent (any letter case) is among its holders; a closed one always passes.
        let status = if with_status { " @status(In progress)" } else { "" };
        let box_ = if done { "x" } else { " " };
        let text = format!("- [{box_}] T{status} @assign({holder})\n");
        let r = check(&gate(&[]), &text);
        let mine = holder.eq_ignore_ascii_case("agent:claude");
        prop_assert_eq!(r.is_ok(), done || (with_status && mine));
    }
}
