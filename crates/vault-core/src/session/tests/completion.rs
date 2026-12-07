// SPDX-License-Identifier: AGPL-3.0-or-later
//! An agent completes only a task it has claimed (R-3.3.79;
//! docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md): "We should
//! require claim for agents" (owner 2026-12-07). People are never restricted.

use super::claims::{addr, task};
use super::*;
use crate::ops::{ClaimRefusal, Claimant, Hold};
use crate::project::ProjectStatus;
use crate::session::{ApiError, ClaimResult, Refusal};
use crate::vault::ClaimMode;

const INBOX: &str = "# Inbox\n- [ ] Write docs @assign(agent:claude) @id(t-docs)\n- [ ] Fix bug @assign(agent:claude) @assign(agent:codex) @id(t-bugs)\n";

fn agent(name: &str, instance: &str) -> Claimant {
    Claimant {
        by: Some(format!("agent:{name}")),
        instance: Some(instance.to_owned()),
        mode: Some(ClaimMode::Assigned),
    }
}

fn as_agent(name: &str) -> Actor {
    Actor::Agent(name.into())
}

fn claim(s: &mut Session, id: &str, name: &str, instance: &str) {
    let at = task(s, id);
    let r = s
        .claim(&at, &agent(name, instance), false, &as_agent(name))
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
}

fn complete(s: &mut Session, id: &str, actor: &Actor) -> Result<ApplyResult, ApiError> {
    let op = Op::Complete {
        task: addr(s, id),
        outcome: None,
        option: None,
    };
    s.apply_ops(&[op], actor)
}

/// The claim refusal an error carries.
fn refusal(e: &ApiError) -> ClaimRefusal {
    assert_eq!(e.code, "conflict", "{e:?}");
    match &e.refusal {
        Some(Refusal::ClaimRefused { reason }) => (**reason).clone(),
        other => panic!("{other:?}"),
    }
}

fn inbox(s: &Session) -> String {
    s.read_note(&vp("Inbox.md")).unwrap().text
}

#[test]
fn r_3_3_79_an_agent_s_completion_of_an_unclaimed_task_is_refused() {
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    let before = inbox(&s);
    let e = complete(&mut s, "t-docs", &as_agent("claude")).unwrap_err();
    assert_eq!(refusal(&e), ClaimRefusal::NotClaimed { hold: None });
    assert!(e.message.contains("nobody has claimed the task"), "{e:?}");
    assert_eq!(inbox(&s), before, "nothing written");
}

#[test]
fn r_3_3_79_a_task_another_agent_holds_is_refused_naming_the_holder() {
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    claim(&mut s, "t-bugs", "codex", "c1");
    let before = inbox(&s);
    let e = complete(&mut s, "t-bugs", &as_agent("claude")).unwrap_err();
    let ClaimRefusal::NotClaimed {
        hold:
            Some(Hold {
                by,
                instance,
                since,
                ..
            }),
    } = refusal(&e)
    else {
        panic!("{e:?}");
    };
    assert_eq!(by, ["agent:codex"]);
    assert_eq!(instance.as_deref(), Some("c1"));
    assert!(since.is_some());
    assert_eq!(inbox(&s), before, "nothing written");
}

#[test]
fn r_3_3_79_a_claim_by_another_instance_of_the_agent_counts() {
    // Any instance of the same agent (assumed 2026-12-07, not confirmed).
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    claim(&mut s, "t-docs", "claude", "one");
    complete(&mut s, "t-docs", &as_agent("claude")).unwrap();
    assert!(inbox(&s).contains("- [x] Write docs"), "{}", inbox(&s));
    // Completion ends the claim: nobody holds a done task.
    let at = task(&s, "t-docs");
    assert_eq!(s.hold(&at.path, at.index), None);
}

#[test]
fn r_3_3_79_people_are_never_restricted() {
    // The app's person, the CLI without `--as`, and a person's handle.
    for actor in [Actor::App, Actor::Cli] {
        let (mut s, _) = session(&[("Inbox.md", INBOX)]);
        complete(&mut s, "t-docs", &actor).unwrap();
        // Held by an agent: a person completes it all the same.
        claim(&mut s, "t-bugs", "codex", "c1");
        complete(&mut s, "t-bugs", &actor).unwrap();
        assert!(!inbox(&s).contains("- [ ] "), "{}", inbox(&s));
    }
}

#[test]
fn r_3_3_79_next_then_claim_then_done_passes() {
    // `next --claim` then `done`: the loop an agent runs.
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    let me = agent("claude", "i1");
    let at = s.next_task("agent:claude", &me).unwrap();
    let r = s.claim(&at, &me, false, &as_agent("claude")).unwrap();
    let ClaimResult::Claimed { id, .. } = r else {
        panic!("{r:?}");
    };
    complete(&mut s, id.as_str(), &as_agent("claude")).unwrap();
    assert!(inbox(&s).contains("- [x] Write docs"), "{}", inbox(&s));
}

#[test]
fn r_3_3_79_a_done_task_takes_an_outcome_without_a_claim() {
    // R-3.3.80: completing a done task again only writes its Outcome; nobody holds it.
    let (mut s, _) = session(&[(
        "Inbox.md",
        "# Inbox\n- [x] Ask Sam @done(2026-11-20) @id(t-asks)\n",
    )]);
    let op = Op::Complete {
        task: addr(&s, "t-asks"),
        outcome: Some("Friday".into()),
        option: None,
    };
    s.apply_ops(&[op], &as_agent("claude")).unwrap();
    assert!(inbox(&s).contains("Outcome: Friday"), "{}", inbox(&s));
}

#[test]
fn r_3_3_79_a_parent_s_claim_does_not_cover_its_subtasks() {
    // Each subtask is claimed itself (assumed 2026-12-07, not confirmed).
    let text = "# Inbox\n- [ ] Launch @assign(agent:claude) @id(t-lnch)\n  - [ ] Copy @assign(agent:claude) @id(t-copy)\n";
    let (mut s, _) = session(&[("Inbox.md", text)]);
    claim(&mut s, "t-lnch", "claude", "i1");
    let e = complete(&mut s, "t-copy", &as_agent("claude")).unwrap_err();
    assert_eq!(refusal(&e), ClaimRefusal::NotClaimed { hold: None });
    // "Complete all subtasks" as the agent: refused, nothing written.
    let before = inbox(&s);
    let op = Op::CompleteSubtasks {
        task: addr(&s, "t-lnch"),
    };
    let e = s
        .apply_ops(std::slice::from_ref(&op), &as_agent("claude"))
        .unwrap_err();
    assert_eq!(refusal(&e), ClaimRefusal::NotClaimed { hold: None });
    assert_eq!(inbox(&s), before);
    // Claimed, it passes.
    claim(&mut s, "t-copy", "claude", "i1");
    let op = Op::CompleteSubtasks {
        task: addr(&s, "t-lnch"),
    };
    s.apply_ops(&[op], &as_agent("claude")).unwrap();
    assert!(inbox(&s).contains("- [x] Copy"), "{}", inbox(&s));
}

#[test]
fn r_3_3_79_a_subtask_another_agent_claimed_refuses_the_parent_s_completion() {
    // R-3.3.79 step 4 (review question vault-core-format#1, recommended answer, assumed
    // 2026-12-07, not confirmed): completing the parent would close the subtask (R-3.2.41) and
    // end codex's claim, so claude's completion is refused naming codex and nothing is written.
    // Without statuses the claim lives in history alone, so the session must load the
    // subtask's standing claim (`statuses = []` assumed 2026-11-29, not confirmed).
    let text = "# Inbox\n- [ ] Launch @assign(agent:claude) @id(t-lnch)\n  - [ ] Copy @assign(agent:codex) @id(t-copy)\n";
    for statuses in [None, Some(Vec::new())] {
        let mut config = VaultConfig::new("Personal", "UTC");
        config.statuses = statuses.clone();
        let (mut s, _) =
            session_configured(Arc::new(MemoryFs::new()), config, &[("Inbox.md", text)]);
        claim(&mut s, "t-copy", "codex", "c1");
        claim(&mut s, "t-lnch", "claude", "i1");
        let before = inbox(&s);
        let e = complete(&mut s, "t-lnch", &as_agent("claude")).unwrap_err();
        let ClaimRefusal::NotClaimed { hold: Some(hold) } = refusal(&e) else {
            panic!("{statuses:?}: {e:?}");
        };
        assert_eq!(hold.by, ["agent:codex"], "{statuses:?}");
        assert_eq!(hold.instance.as_deref(), Some("c1"), "{statuses:?}");
        assert_eq!(inbox(&s), before, "{statuses:?}: nothing written");
    }
}

#[test]
fn r_3_3_79_an_agent_completing_a_project_s_open_tasks_holds_each_or_writes_nothing() {
    let index = "---\ntype: project\nkey: trip\n---\n# Trip\n- [ ] Book flights @assign(agent:claude) @id(t-flts)\n- [ ] Book hotel @assign(agent:claude) @id(t-htel)\n";
    let (mut s, _) = session(&[("Trip/index.md", index)]);
    claim(&mut s, "t-flts", "claude", "i1");
    let read = |s: &Session| s.read_note(&vp("Trip/index.md")).unwrap().text;
    let before = read(&s);
    let op = Op::SetProjectStatus {
        folder: "Trip".into(),
        status: ProjectStatus::Done,
        complete_open: true,
    };
    let e = s
        .apply_ops(std::slice::from_ref(&op), &as_agent("claude"))
        .unwrap_err();
    assert_eq!(refusal(&e), ClaimRefusal::NotClaimed { hold: None });
    assert_eq!(
        read(&s),
        before,
        "nothing written, the claimed one included"
    );
    claim(&mut s, "t-htel", "claude", "i1");
    s.apply_ops(&[op], &as_agent("claude")).unwrap();
    let after = read(&s);
    assert!(
        after.contains("status: done") && !after.contains("- [ ] "),
        "{after}"
    );
}

#[test]
fn r_3_3_79_an_agent_s_completion_of_a_claimed_task_that_is_not_ready_is_refused() {
    // The decision's order: not ready before not claimed; a forced claim does not make the
    // task ready, so `done` is still refused and nothing is written.
    let text = "# Inbox\n- [ ] Later @start(2099-01-01) @assign(agent:claude) @id(t-late)\n";
    let (mut s, _) = session(&[("Inbox.md", text)]);
    let at = task(&s, "t-late");
    let r = s
        .claim(&at, &agent("claude", "i1"), true, &as_agent("claude"))
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
    let before = inbox(&s);
    let e = complete(&mut s, "t-late", &as_agent("claude")).unwrap_err();
    assert!(
        matches!(refusal(&e), ClaimRefusal::NotReady(n) if n.local == "2099-01-01"),
        "{e:?}"
    );
    assert_eq!(inbox(&s), before, "nothing written");
}

#[test]
fn r_3_3_79_an_agent_claims_a_decision_before_deciding_it() {
    // The claim is checked with or without an option (decision 2026-12-07), so a decision is
    // claimed before it is decided.
    let text = "# Inbox\n- [ ] Which venue? @assign(agent:claude) @id(t-venu)\n  - [ ] Hall\n  - [ ] Garden\n";
    let (mut s, _) = session(&[("Inbox.md", text)]);
    let decide = |s: &mut Session| {
        let op = Op::Complete {
            task: addr(s, "t-venu"),
            outcome: None,
            option: Some("1".into()),
        };
        s.apply_ops(&[op], &as_agent("claude"))
    };
    let before = inbox(&s);
    let e = decide(&mut s).unwrap_err();
    assert_eq!(refusal(&e), ClaimRefusal::NotClaimed { hold: None });
    assert_eq!(inbox(&s), before, "nothing written");
    claim(&mut s, "t-venu", "claude", "i1");
    decide(&mut s).unwrap();
    let after = inbox(&s);
    assert!(after.contains("- [x] Which venue?"), "{after}");
    assert!(after.contains("  - [x] Hall"), "{after}");
}
