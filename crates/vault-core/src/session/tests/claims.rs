// SPDX-License-Identifier: AGPL-3.0-or-later
//! Claims (docs/proposals/agent-collaboration.md step 3; docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md):
//! the conditional claim, its modes and instances, release, stale and next (R-3.3.79,
//! R-3.10.30), races between threads on one folder, and the invariants as properties.

use proptest::prelude::*;

use super::*;
use crate::history::{ChangeFilter, ClaimAction};
use crate::ops::{ClaimRefusal, Claimant, TaskRef};
use crate::session::{ClaimResult, Refusal, ReleaseResult, SessionError};
use crate::vault::ClaimMode;

const TASKS: &str = "# Inbox\n- [ ] Write docs @id(t-docs)\n- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n- [ ] Plan party @assign(sam) @id(t-prty)\n- [ ] Ship it @done(2026-11-20) @id(t-ship)\n";

fn agent(name: &str, instance: &str, mode: ClaimMode) -> Claimant {
    Claimant {
        by: Some(format!("agent:{name}")),
        instance: Some(instance.to_owned()),
        mode: Some(mode),
    }
}

fn person(handle: Option<&str>) -> Claimant {
    Claimant {
        by: handle.map(str::to_owned),
        instance: None,
        mode: None,
    }
}

fn claude() -> Actor {
    Actor::Agent("claude".into())
}

pub(super) fn task(s: &Session, id: &str) -> TaskRef {
    let id = crate::ids::TaskId::parse(id).unwrap();
    let t = s.index().task_by_id(&id).unwrap();
    TaskRef {
        path: t.note_path().clone(),
        index: t.position(),
    }
}

fn line(s: &Session, n: usize) -> String {
    s.read_note(&vp("Inbox.md"))
        .unwrap()
        .text
        .lines()
        .nth(n)
        .unwrap()
        .to_owned()
}

fn claim(s: &mut Session, id: &str, who: &Claimant, force: bool) -> ClaimResult {
    let at = task(s, id);
    let actor = if who.is_agent() {
        Actor::Agent(who.by.as_deref().unwrap()["agent:".len()..].to_owned())
    } else {
        Actor::Cli
    };
    s.claim(&at, who, force, &actor).unwrap()
}

fn release(s: &mut Session, id: &str, who: &Claimant) -> ReleaseResult {
    let at = task(s, id);
    let actor = if who.is_agent() { claude() } else { Actor::Cli };
    s.release(&at, who, &actor).unwrap()
}

/// A session over a new in-memory vault with `config` and `env`, holding [`TASKS`].
fn session_with(config: VaultConfig, env: VaultEnv) -> Session {
    session_holding(config, env, TASKS).0
}

/// A session over a new in-memory vault with `config` and `env`, its inbox `inbox`.
fn session_holding(config: VaultConfig, env: VaultEnv, inbox: &str) -> (Session, Arc<MemoryFs>) {
    let fs = Arc::new(MemoryFs::new());
    let mut s = Session::init("v1", fs.clone(), config, &APP, env)
        .unwrap()
        .with_now(now());
    write_inbox(&mut s, inbox, &APP);
    (s, fs)
}

/// The inbox written whole as `actor` (another device, an editor).
fn write_inbox(s: &mut Session, text: &str, actor: &Actor) {
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("Inbox.md"),
            expected: s.read_note(&vp("Inbox.md")).ok().map(|d| d.hash),
            text: text.into(),
        }],
        actor,
    )
    .unwrap();
}

/// A vault with `statuses = []`.
fn without_statuses() -> VaultConfig {
    let mut config = VaultConfig::new("Personal", "UTC");
    config.statuses = Some(Vec::new());
    config
}

fn rows(s: &Session, text: &str) -> Vec<TaskRow> {
    s.query_tasks(&TaskQuery::Query {
        limit: None,
        text: text.into(),
    })
    .unwrap()
    .tasks
    .unwrap()
}

fn held(r: &ClaimResult) -> &crate::ops::Hold {
    match r {
        ClaimResult::Refused(ClaimRefusal::Held { hold }) => hold,
        other => panic!("not refused as held: {other:?}"),
    }
}

#[test]
fn r_3_3_79_a_claim_sets_the_claim_status_and_assigns_in_one_line() {
    // R-3.3.79, R-3.10.30: the `unassigned` mode takes a task nobody has, sets the vault's first
    // status and adds the agent; only that line changes; history's record carries the note.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let before = s.read_note(&vp("Inbox.md")).unwrap().text;
    let r = claim(
        &mut s,
        "t-docs",
        &agent("claude", "i1", ClaimMode::Unassigned),
        false,
    );
    let ClaimResult::Claimed { id, change } = r else {
        panic!("{r:?}")
    };
    assert_eq!(id.as_str(), "t-docs");
    assert_eq!(
        line(&s, 1),
        "- [ ] Write docs @status(In progress) @assign(agent:claude) @id(t-docs)"
    );
    let after = s.read_note(&vp("Inbox.md")).unwrap().text;
    let changed: Vec<_> = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1, "{after}");
    let note = change.claim.as_ref().unwrap();
    assert_eq!(note.action, ClaimAction::Claim);
    assert_eq!(note.by.as_deref(), Some("agent:claude"));
    assert_eq!(note.instance.as_deref(), Some("i1"));
    assert!(note.assigned);
    assert_eq!(change.actor, claude());
    // The row says who holds it, since when, and that it is fresh.
    let hold = s.hold(&vp("Inbox.md"), 0).unwrap();
    assert_eq!(hold.by, vec!["agent:claude".to_owned()]);
    assert_eq!(hold.instance.as_deref(), Some("i1"));
    assert_eq!(hold.since, Some(change.time));
    assert!(!hold.stale);
}

#[test]
fn r_3_3_79_the_assigned_mode_takes_only_tasks_assigned_to_the_agent() {
    // R-3.3.79: `assigned` (the default) refuses a task nobody assigned to it, even with
    // `force` (force never widens the mode), and takes one assigned to it, adding nobody.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let me = agent("claude", "i1", ClaimMode::Assigned);
    for force in [false, true] {
        assert_eq!(
            claim(&mut s, "t-docs", &me, force),
            ClaimResult::Refused(ClaimRefusal::NotAssigned)
        );
    }
    assert!(matches!(
        claim(&mut s, "t-bugs", &me, false),
        ClaimResult::Claimed { .. }
    ));
    assert_eq!(
        line(&s, 2),
        "- [ ] Fix bug @status(In progress) @assign(agent:claude) @id(t-bugs)"
    );
    // `unassigned` never takes someone else's task.
    let wide = agent("claude", "i2", ClaimMode::Unassigned);
    assert_eq!(
        claim(&mut s, "t-prty", &wide, false),
        ClaimResult::Refused(ClaimRefusal::AssignedToOthers {
            assignees: vec!["sam".into()]
        })
    );
}

#[test]
fn r_3_3_79_the_same_instance_again_is_a_no_op_another_is_refused_with_the_holder() {
    // R-3.3.79: the decision's instances: a re-claim by the holder writes nothing; another
    // instance of the same agent, or another agent, is told who holds it and since when.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let one = agent("claude", "one", ClaimMode::Assigned);
    let ClaimResult::Claimed { change, .. } = claim(&mut s, "t-bugs", &one, false) else {
        panic!()
    };
    let records = s.changes(&ChangeFilter::default()).unwrap().len();
    assert!(matches!(
        claim(&mut s, "t-bugs", &one, false),
        ClaimResult::Already { .. }
    ));
    assert_eq!(s.changes(&ChangeFilter::default()).unwrap().len(), records);
    let two = agent("claude", "two", ClaimMode::Assigned);
    let r = claim(&mut s, "t-bugs", &two, false);
    let hold = held(&r);
    assert_eq!(hold.by, vec!["agent:claude".to_owned()]);
    assert_eq!(hold.instance.as_deref(), Some("one"));
    assert_eq!(hold.since, Some(change.time));
    // A person is refused too: "Take this" uses the same conditional claim.
    assert_eq!(
        held(&claim(&mut s, "t-bugs", &person(Some("sam")), true)),
        hold
    );
    // The refusal reads with who and when, for the CLI and MCP.
    let text = ClaimRefusal::Held { hold: hold.clone() }.to_string();
    assert!(
        text.contains("agent:claude (instance one) since 2026-"),
        "{text}"
    );
}

#[test]
fn r_3_3_79_closed_blocked_and_other_status_tasks_need_force() {
    // R-3.3.79 (assumed 2026-11-29, not confirmed): done, cancelled and blocked tasks, and any
    // with another status (a hand-set "Blocked", "Waiting"), are refused unless the claim says
    // `force`; with it a closed task is reopened.
    let notes = "# Inbox\n- [ ] Wait @status(Waiting) @id(t-wait)\n- [-] Dropped @cancelled(2026-11-20) @id(t-drop)\n- [ ] Blocked one @blocked-by(t-open) @id(t-blkd)\n- [ ] Open blocker @id(t-open)\n- [x] Done one @done(2026-11-20) @id(t-done)\n";
    let (mut s, _) = session(&[("Inbox.md", notes)]);
    let me = person(None);
    let cases = [
        (
            "t-wait",
            ClaimRefusal::HasStatus {
                status: "Waiting".into(),
            },
        ),
        ("t-drop", ClaimRefusal::Cancelled),
        ("t-blkd", ClaimRefusal::Blocked),
        ("t-done", ClaimRefusal::Done),
    ];
    for (id, refusal) in cases.clone() {
        assert_eq!(
            claim(&mut s, id, &me, false),
            ClaimResult::Refused(refusal),
            "{id}"
        );
    }
    for (id, _) in cases {
        assert!(
            matches!(claim(&mut s, id, &me, true), ClaimResult::Claimed { .. }),
            "{id}"
        );
    }
    assert_eq!(
        line(&s, 5),
        "- [ ] Done one @status(In progress) @id(t-done)"
    );
}

#[test]
fn r_3_3_79_release_frees_the_task_and_takes_off_only_what_the_claim_added() {
    // R-3.3.79: a release removes the claim status, and the assignee only when the claim added
    // it; the released task can be claimed again, by another instance too.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let one = agent("claude", "one", ClaimMode::Unassigned);
    claim(&mut s, "t-docs", &one, false);
    claim(&mut s, "t-bugs", &one, false);
    let ReleaseResult::Released { held_by, change } = release(&mut s, "t-docs", &one) else {
        panic!()
    };
    assert_eq!(held_by, vec!["agent:claude".to_owned()]);
    assert_eq!(change.claim.as_ref().unwrap().action, ClaimAction::Release);
    assert_eq!(line(&s, 1), "- [ ] Write docs @id(t-docs)");
    assert!(matches!(
        release(&mut s, "t-bugs", &one),
        ReleaseResult::Released { .. }
    ));
    assert_eq!(
        line(&s, 2),
        "- [ ] Fix bug @assign(agent:claude) @id(t-bugs)"
    );
    assert_eq!(release(&mut s, "t-bugs", &one), ReleaseResult::NotHeld);
    let two = agent("claude", "two", ClaimMode::Assigned);
    assert!(matches!(
        claim(&mut s, "t-bugs", &two, false),
        ClaimResult::Claimed { .. }
    ));
}

#[test]
fn r_3_3_79_an_agent_releases_only_its_own_claim_a_person_any() {
    // R-3.3.79: another instance's release is refused with the holder; a person's ("Release
    // claim" in the app, `allmend release`) frees it.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let one = agent("claude", "one", ClaimMode::Assigned);
    claim(&mut s, "t-bugs", &one, false);
    let two = agent("claude", "two", ClaimMode::Assigned);
    let ReleaseResult::Refused(ClaimRefusal::Held { hold }) = release(&mut s, "t-bugs", &two)
    else {
        panic!()
    };
    assert_eq!(hold.instance.as_deref(), Some("one"));
    assert!(matches!(
        release(&mut s, "t-bugs", &person(None)),
        ReleaseResult::Released { .. }
    ));
    assert!(matches!(
        claim(&mut s, "t-bugs", &two, false),
        ClaimResult::Claimed { .. }
    ));
}

#[test]
fn r_3_3_79_a_claim_set_by_hand_is_held_by_its_assignees() {
    // R-3.3.79: In progress with no claim in history is held by its assignees; no instance can
    // tell it is its own, so an agent is refused, and the person it names has it already.
    let notes = "# Inbox\n- [ ] By hand @status(In progress) @assign(sam) @id(t-hand)\n";
    let (mut s, _) = session(&[("Inbox.md", notes)]);
    let r = claim(
        &mut s,
        "t-hand",
        &agent("claude", "i", ClaimMode::Unassigned),
        false,
    );
    assert_eq!(held(&r).by, vec!["sam".to_owned()]);
    assert_eq!(held(&r).since, None);
    assert!(matches!(
        claim(&mut s, "t-hand", &person(Some("sam")), false),
        ClaimResult::Already { .. }
    ));
}

#[test]
fn r_3_3_79_a_person_s_edit_ends_a_standing_claim() {
    // R-3.3.79: history's claim stands only while the task stays as the claim left it; a
    // person who set it to no status (last write wins) and back leaves no instance holding it.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let one = agent("claude", "one", ClaimMode::Assigned);
    claim(&mut s, "t-bugs", &one, false);
    for status in [None, Some("In progress".to_owned())] {
        s.apply_ops(
            &[Op::SetStatus {
                task: at("Inbox.md", 3),
                status,
            }],
            &APP,
        )
        .unwrap();
    }
    let r = claim(&mut s, "t-bugs", &one, false);
    assert_eq!(held(&r).instance, None, "{r:?}");
}

#[test]
fn r_3_3_79_without_statuses_a_claim_only_assigns_and_history_holds_it() {
    // R-3.3.79 (assumed 2026-11-29, not confirmed): with `statuses = []` a claim adds the
    // assignee; "held" is history's standing claim while the claimant stays assigned.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.statuses = Some(Vec::new());
    let mut s = session_with(config, env());
    let one = agent("claude", "one", ClaimMode::Assigned);
    let ClaimResult::Claimed { change, .. } = claim(&mut s, "t-bugs", &one, false) else {
        panic!()
    };
    // The line already had everything: the record carries the note alone.
    assert_eq!(change.before, change.after);
    assert_eq!(
        line(&s, 2),
        "- [ ] Fix bug @assign(agent:claude) @id(t-bugs)"
    );
    let two = agent("claude", "two", ClaimMode::Assigned);
    assert_eq!(
        held(&claim(&mut s, "t-bugs", &two, false))
            .instance
            .as_deref(),
        Some("one")
    );
    let wide = agent("claude", "w", ClaimMode::Unassigned);
    assert!(matches!(
        claim(&mut s, "t-docs", &wide, false),
        ClaimResult::Claimed { .. }
    ));
    assert_eq!(
        line(&s, 1),
        "- [ ] Write docs @assign(agent:claude) @id(t-docs)"
    );
    assert!(matches!(
        release(&mut s, "t-docs", &wide),
        ReleaseResult::Released { .. }
    ));
    assert_eq!(line(&s, 1), "- [ ] Write docs @id(t-docs)");
    assert!(s.hold(&vp("Inbox.md"), 0).is_none());
}

#[test]
fn r_3_3_79_claim_status_names_the_status_a_claim_sets() {
    // R-3.3.79 (assumed 2026-11-29, not confirmed): `claim_status` overrides the first status.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.statuses = Some(vec!["Next".into(), "Doing".into()]);
    config.claim_status = Some("doing".into());
    let mut s = session_with(config, env());
    claim(&mut s, "t-docs", &person(None), false);
    assert_eq!(line(&s, 1), "- [ ] Write docs @status(Doing) @id(t-docs)");
}

#[test]
fn r_3_3_79_a_claim_unchanged_for_two_hours_is_stale_until_the_task_changes() {
    // R-3.3.79: stale is worked out from history's last change of the task, never written.
    let clock = Arc::new(ManualClock::new(NOW));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let mut s = session_with(VaultConfig::new("Personal", "UTC"), env);
    claim(
        &mut s,
        "t-bugs",
        &agent("claude", "one", ClaimMode::Assigned),
        false,
    );
    clock.advance(jiff::SignedDuration::from_mins(119));
    assert!(!s.hold(&vp("Inbox.md"), 1).unwrap().stale);
    // Another task of the same note changing does not count.
    s.apply_ops(
        &[Op::SetTitle {
            task: at("Inbox.md", 2),
            title: "Write the docs".into(),
        }],
        &APP,
    )
    .unwrap();
    clock.advance(jiff::SignedDuration::from_mins(2));
    let row = &rows(&s, "status:\"In progress\"")[0];
    assert!(row.hold.as_ref().unwrap().stale, "{row:?}");
    s.apply_ops(
        &[Op::SetTitle {
            task: at("Inbox.md", 3),
            title: "Fix the bug".into(),
        }],
        &APP,
    )
    .unwrap();
    assert!(!s.hold(&vp("Inbox.md"), 1).unwrap().stale);
}

#[test]
fn r_3_3_79_next_is_the_first_claimable_task_in_today_s_order() {
    // R-3.3.79: `next` takes Today's order (`sort: p, due`), skipping held, blocked, closed
    // and other-status tasks; the mode decides whose. The due dates are on or before today
    // (2026-11-25): an agent is offered only a ready task (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md; they were in the days
    // after today before that rule).
    let notes = "# Inbox\n- [ ] Low @p(low) @assign(agent:claude) @id(t-low1)\n- [ ] High held @p(high) @status(In progress) @assign(agent:claude) @id(t-hgh1)\n- [ ] High free @p(high) @due(2026-11-24) @assign(agent:claude) @id(t-hgh2)\n- [ ] High sooner @p(high) @due(2026-11-20) @blocked-by(t-low1) @assign(agent:claude) @id(t-hgh3)\n- [ ] Nobody's @p(high) @due(2026-11-19) @id(t-none)\n";
    let (mut s, _) = session(&[("Inbox.md", notes)]);
    let id_of = |s: &Session, r: Option<TaskRef>| {
        r.and_then(|r| s.note(&r.path).unwrap().tasks[r.index].id())
            .map(|id| id.to_string())
    };
    let narrow = agent("claude", "i", ClaimMode::Assigned);
    let wide = agent("claude", "i", ClaimMode::Unassigned);
    assert_eq!(
        id_of(&s, s.next_task("agent:claude", &narrow)).as_deref(),
        Some("t-hgh2")
    );
    assert_eq!(
        id_of(&s, s.next_task("agent:claude", &wide)).as_deref(),
        Some("t-none")
    );
    claim(&mut s, "t-hgh2", &narrow, false);
    assert_eq!(
        id_of(&s, s.next_task("agent:claude", &narrow)).as_deref(),
        Some("t-low1")
    );
    assert_eq!(id_of(&s, s.next_task("sam", &person(Some("sam")))), None);
}

#[test]
fn r_3_10_30_take_this_and_release_claim_through_apply() {
    // R-3.10.30: the app's ops; a refusal is `conflict` with the refusal `claimRefused`, the
    // holder in it; a later write over someone's claim reports `held_before`.
    let (mut s, _) = session(&[("Inbox.md", TASKS)]);
    let r = s
        .apply_ops(
            &[Op::ClaimTask {
                task: at("Inbox.md", 2),
                force: false,
            }],
            &APP,
        )
        .unwrap();
    assert!(r.change.is_some());
    assert_eq!(
        r.task.as_ref().unwrap().id.as_ref().unwrap().as_str(),
        "t-docs"
    );
    assert_eq!(
        line(&s, 1),
        "- [ ] Write docs @status(In progress) @id(t-docs)"
    );
    let r = s
        .apply_ops(
            &[Op::ClaimTask {
                task: at("Inbox.md", 2),
                force: false,
            }],
            &APP,
        )
        .unwrap();
    assert!(r.change.is_none(), "taking it again writes nothing");
    claim(
        &mut s,
        "t-bugs",
        &agent("claude", "one", ClaimMode::Assigned),
        false,
    );
    let err = s
        .apply_ops(
            &[Op::ClaimTask {
                task: at("Inbox.md", 3),
                force: true,
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(err.code, "conflict");
    let Some(Refusal::ClaimRefused { reason }) = &err.refusal else {
        panic!("{err:?}")
    };
    assert!(matches!(**reason, ClaimRefusal::Held { .. }));
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(json["refusal"]["kind"], "claimRefused");
    assert_eq!(json["refusal"]["reason"], "held");
    assert_eq!(json["refusal"]["hold"]["by"][0], "agent:claude");
    assert_eq!(json["refusal"]["hold"]["instance"], "one");
    // A person's edit is last-write-wins, and says whose claim it went over.
    let r = s
        .apply_ops(
            &[Op::SetTitle {
                task: at("Inbox.md", 3),
                title: "Fix the bug".into(),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(r.held_before.unwrap().by, vec!["agent:claude".to_owned()]);
    let r = s
        .apply_ops(
            &[Op::ReleaseClaim {
                task: at("Inbox.md", 3),
            }],
            &APP,
        )
        .unwrap();
    assert!(r.change.is_some());
    assert_eq!(
        line(&s, 2),
        "- [ ] Fix the bug @assign(agent:claude) @id(t-bugs)"
    );
    let r = s
        .apply_ops(
            &[Op::SetTitle {
                task: at("Inbox.md", 3),
                title: "Fix it".into(),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(r.held_before, None);
    // The op kinds are the app's.
    let kinds = [
        serde_json::to_value(Op::ClaimTask {
            task: at("Inbox.md", 2),
            force: false,
        })
        .unwrap(),
        serde_json::to_value(Op::ReleaseClaim {
            task: at("Inbox.md", 2),
        })
        .unwrap(),
    ];
    for k in kinds {
        assert!(app_union_kinds("Op").contains(&k["kind"].as_str().unwrap().to_owned()));
    }
    assert_eq!(
        json_fields(&s.hold(&vp("Inbox.md"), 0).unwrap()),
        app_type_fields("Hold")
    );
}

#[test]
fn r_3_3_79_threads_on_one_folder_never_both_win() {
    // R-3.3.79, R-3.3.7: sessions in several threads, each its own vault over the same folder,
    // claim one task at once; exactly one wins, every other one is told who holds it. Repeated
    // with fresh folders, since a race shows only now and then.
    const THREADS: usize = 8;
    const ROUNDS: usize = 40;
    for round in 0..ROUNDS {
        let dir = tempfile::tempdir().unwrap();
        let fs: Arc<dyn Fs> = Arc::new(crate::vault::NativeFs::new(dir.path()));
        let mut first = Session::init(
            "v1",
            fs.clone(),
            VaultConfig::new("Personal", "UTC"),
            &APP,
            VaultEnv::system().unwrap(),
        )
        .unwrap();
        let expected = first.read_note(&vp("Inbox.md")).ok().map(|d| d.hash);
        first
            .apply_ops(
                &[Op::WriteNote {
                    vault: "v1".into(),
                    path: vp("Inbox.md"),
                    expected,
                    text: TASKS.into(),
                }],
                &APP,
            )
            .unwrap();
        let barrier = std::sync::Barrier::new(THREADS);
        let results: Vec<ClaimResult> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..THREADS)
                .map(|t| {
                    let fs = fs.clone();
                    let barrier = &barrier;
                    scope.spawn(move || {
                        let mut s = Session::open("v1", fs, VaultEnv::system().unwrap()).unwrap();
                        // Half are instances of one agent, half other agents.
                        let me = if t % 2 == 0 {
                            agent("claude", &format!("i{t}"), ClaimMode::Unassigned)
                        } else {
                            agent(&format!("bot{t}"), "x", ClaimMode::Unassigned)
                        };
                        let at = task(&s, "t-docs");
                        let actor = Actor::Agent(me.by.as_deref().unwrap()[6..].to_owned());
                        barrier.wait();
                        s.claim(&at, &me, false, &actor).unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let winners = results
            .iter()
            .filter(|r| matches!(r, ClaimResult::Claimed { .. }))
            .count();
        assert_eq!(winners, 1, "round {round}: {results:?}");
        for r in &results {
            match r {
                ClaimResult::Claimed { .. } => {}
                ClaimResult::Refused(ClaimRefusal::Held { hold }) => {
                    assert_eq!(hold.by.len(), 1, "{hold:?}");
                }
                // A loser that read the winner's line has someone else's task in its view.
                ClaimResult::Refused(ClaimRefusal::AssignedToOthers { assignees }) => {
                    assert_eq!(assignees.len(), 1, "{assignees:?}");
                }
                other => panic!("round {round}: {other:?}"),
            }
        }
        first.refresh().unwrap();
        let text = first.read_note(&vp("Inbox.md")).unwrap().text;
        let docs = text.lines().nth(1).unwrap();
        assert_eq!(docs.matches("@assign(").count(), 1, "{docs}");
    }
}

/// The claimants the property test picks from: two instances of an `assigned` agent, two of
/// an `unassigned` one, a person with a handle and the app's person without one.
fn claimants() -> Vec<Claimant> {
    vec![
        agent("claude", "a", ClaimMode::Assigned),
        agent("claude", "b", ClaimMode::Assigned),
        agent("bot", "a", ClaimMode::Unassigned),
        agent("bot", "b", ClaimMode::Unassigned),
        person(Some("sam")),
        person(None),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn r_3_3_79_claim_and_release_sequences_keep_the_invariants(
        steps in proptest::collection::vec((any::<bool>(), 0usize..6, 0usize..3), 1..24),
    ) {
        // R-3.3.79: whatever claims and releases come in, a task never has two holders, a
        // claim by someone else while it is held is refused with the holder, an `assigned`
        // agent never takes a task not assigned to it, and a released task is claimable.
        let notes = "# Inbox\n- [ ] A @id(t-aaaa)\n- [ ] B @assign(agent:claude) @id(t-bbbb)\n- [ ] C @assign(sam) @id(t-cccc)\n";
        let (mut s, _) = session(&[("Inbox.md", notes)]);
        let who = claimants();
        let ids = ["t-aaaa", "t-bbbb", "t-cccc"];
        // Per task: the claimant (index) that holds it through a claim, if any.
        let mut holder: [Option<usize>; 3] = [None; 3];
        for (is_claim, c, t) in steps {
            let id = ids[t];
            let before = s.note(&vp("Inbox.md")).unwrap().tasks[t].assignees().iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
            if is_claim {
                let r = claim(&mut s, id, &who[c], false);
                match (&r, holder[t]) {
                    (ClaimResult::Claimed { .. }, None) => {
                        if who[c].mode == Some(ClaimMode::Assigned) {
                            prop_assert!(before.iter().any(|a| Some(a.as_str()) == who[c].by.as_deref()));
                        }
                        holder[t] = Some(c);
                    }
                    (ClaimResult::Already { .. }, Some(h)) => prop_assert_eq!(h, c),
                    (ClaimResult::Refused(ClaimRefusal::Held { .. }), Some(h)) => prop_assert_ne!(h, c),
                    (ClaimResult::Refused(_), None) => {}
                    (other, h) => prop_assert!(false, "{other:?} with holder {h:?}"),
                }
            } else {
                let r = release(&mut s, id, &who[c]);
                match (&r, holder[t]) {
                    (ReleaseResult::Released { .. }, Some(h)) => {
                        prop_assert!(who[c].mode.is_none() || h == c);
                        holder[t] = None;
                    }
                    (ReleaseResult::NotHeld, None) => {}
                    (ReleaseResult::Refused(_), Some(h)) => prop_assert!(who[c].is_agent() && h != c),
                    (other, h) => prop_assert!(false, "{other:?} with holder {h:?}"),
                }
            }
            // The file agrees: held exactly when someone holds it through a claim.
            for (i, h) in holder.iter().enumerate() {
                prop_assert_eq!(s.hold(&vp("Inbox.md"), i).is_some(), h.is_some());
            }
        }
        // Released by a person, every task is claimable again by a person.
        for (t, id) in ids.iter().enumerate() {
            release(&mut s, id, &person(None));
            let r = claim(&mut s, id, &person(None), false);
            prop_assert!(matches!(r, ClaimResult::Claimed { .. }), "{} {:?}", t, r);
        }
    }
}

#[test]
fn r_3_10_30_held_before_finds_a_task_that_had_no_id() {
    // R-3.10.30, R-3.3.79: a hold set by hand on a task without an `@id` (another device wrote
    // it), then an app edit that gives the task its `@id`: `held_before` names the assignees.
    let (mut s, _) = session(&[("Inbox.md", "# Inbox\n- [ ] Fix bug\n")]);
    write_inbox(
        &mut s,
        "# Inbox\n- [ ] Fix bug @status(In progress) @assign(sam)\n",
        &Actor::Cli,
    );
    let r = set_inbox_title(&mut s, 2, "Fix the bug");
    assert!(r.task.as_ref().unwrap().id.is_some(), "{r:?}");
    assert_eq!(r.held_before.unwrap().by, vec!["sam".to_owned()]);
}

#[test]
fn r_3_10_30_held_before_without_statuses_is_the_standing_claim() {
    // R-3.10.30, R-3.3.79 (`statuses = []` assumed 2026-11-29, not confirmed): history's
    // standing claim holds the task, so a write over it says whose it was.
    let mut s = session_with(without_statuses(), env());
    claim(
        &mut s,
        "t-bugs",
        &agent("claude", "one", ClaimMode::Assigned),
        false,
    );
    let r = set_inbox_title(&mut s, 3, "Fix the bug");
    let held = r.held_before.unwrap();
    assert_eq!(held.by, vec!["agent:claude".to_owned()]);
    assert_eq!(held.instance.as_deref(), Some("one"));
    assert_eq!(
        set_inbox_title(&mut s, 2, "Write the docs").held_before,
        None
    );
}

#[test]
fn r_3_3_79_a_force_claim_without_statuses_reopens_a_closed_task() {
    // R-3.3.79 (`statuses = []` assumed 2026-11-29, not confirmed): `force` on a done or
    // cancelled task reopens it, as a claim with a status would, and the claim holds it.
    let notes = "# Inbox\n- [x] Ship it @done(2026-11-20) @id(t-ship)\n- [-] Drop it @cancelled(2026-11-21) @id(t-drop)\n";
    let (mut s, _) = session_holding(without_statuses(), env(), notes);
    let wide = agent("claude", "w", ClaimMode::Unassigned);
    for (id, n, text) in [
        (
            "t-ship",
            1,
            "- [ ] Ship it @assign(agent:claude) @id(t-ship)",
        ),
        (
            "t-drop",
            2,
            "- [ ] Drop it @assign(agent:claude) @id(t-drop)",
        ),
    ] {
        let r = claim(&mut s, id, &wide, true);
        assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
        assert_eq!(line(&s, n), text);
        let hold = s.hold(&vp("Inbox.md"), n - 1).unwrap();
        assert_eq!(hold.by, vec!["agent:claude".to_owned()]);
        assert_eq!(hold.instance.as_deref(), Some("w"));
    }
}

#[test]
fn r_3_3_79_a_compacted_log_is_read_again_for_claims() {
    // R-3.3.79, R-3.3.12: a compaction that rewrites the log in between two looks makes the
    // session read the claims from the start; the standing claim is still found.
    let clock = Arc::new(ManualClock::new(NOW));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let mut s = session_with(without_statuses(), env);
    for text in ["# Other\n", "# Other\none\n"] {
        s.apply_ops(
            &[Op::WriteNote {
                vault: "v1".into(),
                path: vp("Other.md"),
                expected: s.read_note(&vp("Other.md")).ok().map(|d| d.hash),
                text: text.into(),
            }],
            &APP,
        )
        .unwrap();
    }
    claim(
        &mut s,
        "t-bugs",
        &agent("claude", "one", ClaimMode::Assigned),
        false,
    );
    assert!(s.hold(&vp("Inbox.md"), 1).is_some());
    let seen = s.claimed.lock().unwrap().seen;
    clock.advance(jiff::SignedDuration::from_hours(31 * 24));
    let report = s
        .vault
        .history()
        .compact(s.vault.clock().now(), &crate::history::Retention::default())
        .unwrap();
    assert!(report.records_after < report.records_before, "{report:?}");
    let hold = s.hold(&vp("Inbox.md"), 1).unwrap();
    assert_eq!(hold.by, vec!["agent:claude".to_owned()]);
    assert_eq!(hold.instance.as_deref(), Some("one"));
    assert_eq!(s.claimed.lock().unwrap().seen, report.records_after);
    assert!(report.records_after < seen);
}

#[test]
fn r_3_3_79_a_hold_on_a_task_without_id_is_stale_by_its_note() {
    // R-3.3.79: a hand-set hold on a task without an `@id` has no history of its own; the
    // note's last change stands for the task's.
    let clock = Arc::new(ManualClock::new(NOW));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let notes = "# Inbox\n- [ ] By hand @status(In progress) @assign(sam)\n";
    let (mut s, _) = session_holding(VaultConfig::new("Personal", "UTC"), env, notes);
    assert!(!s.hold(&vp("Inbox.md"), 0).unwrap().stale);
    clock.advance(jiff::SignedDuration::from_mins(121));
    let hold = s.hold(&vp("Inbox.md"), 0).unwrap();
    assert!(hold.stale, "{hold:?}");
    assert_eq!(hold.by, vec!["sam".to_owned()]);
    write_inbox(&mut s, &format!("{notes}- [ ] Another\n"), &Actor::Cli);
    assert!(!s.hold(&vp("Inbox.md"), 0).unwrap().stale);
}

#[test]
fn r_3_3_79_a_claim_on_a_note_deleted_underneath_is_not_found() {
    // R-3.3.79: the note went away after the session read it; the claim says so.
    let (mut s, fs) = session(&[("Inbox.md", TASKS)]);
    let at = task(&s, "t-docs");
    fs.remove(&vp("Inbox.md")).unwrap();
    let err = s
        .claim(
            &at,
            &agent("claude", "i", ClaimMode::Unassigned),
            false,
            &claude(),
        )
        .unwrap_err();
    assert!(
        matches!(&err, SessionError::Op(crate::ops::OpError::NoSuchNote(p)) if p == &vp("Inbox.md")),
        "{err:?}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn r_3_3_79_a_standing_claim_read_on_is_the_one_read_afresh(
        no_statuses in any::<bool>(),
        steps in proptest::collection::vec(0usize..7, 1..12),
    ) {
        // R-3.3.79: the session reads history's records for a standing claim only once, going
        // on from where it left off; what it finds is what a new session reading every record
        // finds, after every claim, release, edit of the task and edit of another task.
        let config = if no_statuses { without_statuses() } else { VaultConfig::new("Personal", "UTC") };
        let (mut s, fs) = session_holding(config, env(), TASKS);
        let one = agent("claude", "one", ClaimMode::Assigned);
        let two = agent("claude", "two", ClaimMode::Assigned);
        let mut edits = 0;
        for step in steps {
            match step {
                0 => { claim(&mut s, "t-bugs", &one, false); }
                1 => { claim(&mut s, "t-bugs", &two, false); }
                2 => { release(&mut s, "t-bugs", &one); }
                3 => { edits += 1; set_inbox_title(&mut s, 2, &format!("Docs {edits}")); }
                4 => { set_inbox_title(&mut s, 3, "Fix the bug"); }
                5 => {
                    // A person takes the agent off the task (last write wins).
                    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
                    write_inbox(&mut s, &text.replace("@assign(agent:claude) @id(t-bugs)", "@id(t-bugs)"), &APP);
                }
                _ => {
                    // And puts it back by hand, which does not bring a claim back.
                    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
                    if !text.contains("@assign(agent:claude) @id(t-bugs)") {
                        write_inbox(&mut s, &text.replace("@id(t-bugs)", "@assign(agent:claude) @id(t-bugs)"), &APP);
                    }
                }
            }
            let fresh = Session::open("v1", fs.clone(), env()).unwrap();
            prop_assert_eq!(s.hold(&vp("Inbox.md"), 1), fresh.hold(&vp("Inbox.md"), 1));
        }
    }
}

/// The task `id`'s line wherever it is now.
fn line_of(s: &Session, id: &str) -> String {
    let at = task(s, id);
    s.read_note(&at.path)
        .unwrap()
        .text
        .lines()
        .nth(addr(s, id).line as usize - 1)
        .unwrap()
        .to_owned()
}

/// The task `id`'s address wherever it is now.
pub(super) fn addr(s: &Session, id: &str) -> TaskAddress {
    let at = task(s, id);
    TaskAddress {
        vault: "v1".into(),
        line: s.notes[&at.path].tasks[at.index].location.line,
        path: at.path,
        id: None,
    }
}

/// The ways a note is moved as a whole (R-3.3.79): a rename, and a move into a project folder.
fn moves_of_the_note() -> Vec<(Op, &'static str)> {
    vec![
        (
            Op::RenameNote {
                path: vp("Plan.md"),
                to: vp("Plans.md"),
            },
            "Plans.md",
        ),
        (
            Op::MoveNote {
                path: vp("Plan.md"),
                folder: "Garden".into(),
            },
            "Garden/Plan.md",
        ),
    ]
}

/// A session holding [`TASKS`] in `Plan.md` and a project `Garden`, under `config`.
fn plan_session(config: VaultConfig) -> Session {
    plan_session_with(config, env())
}

/// [`plan_session`] with `env` (a clock the test moves).
fn plan_session_with(config: VaultConfig, env: VaultEnv) -> Session {
    let fs = Arc::new(MemoryFs::new());
    let mut s = Session::init("v1", fs, config, &APP, env)
        .unwrap()
        .with_now(now());
    s.apply_ops(
        &[
            Op::WriteNote {
                vault: "v1".into(),
                path: vp("Plan.md"),
                expected: None,
                text: TASKS.into(),
            },
            Op::WriteNote {
                vault: "v1".into(),
                path: vp("Garden/beds.md"),
                expected: None,
                text: "# Beds\n".into(),
            },
            Op::MarkProject {
                folder: "Garden".into(),
            },
        ],
        &APP,
    )
    .unwrap();
    s
}

#[test]
fn r_3_3_79_a_claim_follows_its_note_across_a_rename_or_a_move() {
    // R-3.3.79 (owner 2026-12-21, Q8 of docs/proposals/review-answers-2026-12-21.md): a
    // rename or a move of the note as a whole keeps the claim standing under the new path: the
    // same instance claiming again is a no-op, another is refused with the holder and since,
    // and the release takes off the @assign the claim added.
    for (relocate, to) in moves_of_the_note() {
        let mut s = plan_session(VaultConfig::new("Personal", "UTC"));
        let one = agent("claude", "one", ClaimMode::Unassigned);
        let ClaimResult::Claimed { change, .. } = claim(&mut s, "t-docs", &one, false) else {
            panic!()
        };
        s.apply_ops(&[relocate], &APP).unwrap();
        assert_eq!(task(&s, "t-docs").path, vp(to));
        assert!(
            matches!(
                claim(&mut s, "t-docs", &one, false),
                ClaimResult::Already { .. }
            ),
            "{to}"
        );
        let two = agent("claude", "two", ClaimMode::Unassigned);
        let r = claim(&mut s, "t-docs", &two, false);
        assert_eq!(held(&r).instance.as_deref(), Some("one"), "{to}");
        assert_eq!(held(&r).since, Some(change.time));
        let at = task(&s, "t-docs");
        let hold = s.hold(&at.path, at.index).unwrap();
        assert_eq!(hold.instance.as_deref(), Some("one"));
        assert!(!hold.stale, "the claim is recent: {to}");
        assert!(matches!(
            release(&mut s, "t-docs", &one),
            ReleaseResult::Released { .. }
        ));
        assert_eq!(
            line_of(&s, "t-docs"),
            "- [ ] Write docs @id(t-docs)",
            "{to}"
        );
    }
}

#[test]
fn r_3_3_79_a_moved_note_keeps_the_claim_for_the_read_log_and_the_stale_clock() {
    // R-3.3.79, R-3.3.97 (review question Q8, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md):
    // the claim follows its note as a whole, so the instance still holds the task for the read
    // log under the new path, and the rename or move, which changes no task line, does not
    // restart the stale clock.
    for (relocate, to) in moves_of_the_note() {
        let clock = Arc::new(ManualClock::new(NOW));
        let env = VaultEnv {
            clock: clock.clone(),
            id_gen: Box::new(SeededIdGen::new(7)),
        };
        let mut s = plan_session_with(VaultConfig::new("Personal", "UTC"), env);
        let one = agent("claude", "one", ClaimMode::Unassigned);
        assert!(matches!(
            claim(&mut s, "t-docs", &one, false),
            ClaimResult::Claimed { .. }
        ));
        clock.advance(jiff::SignedDuration::from_mins(121));
        s.apply_ops(&[relocate], &APP).unwrap();
        assert_eq!(
            s.held_task("agent:claude", "one").map(|t| t.to_string()),
            Some("t-docs".to_owned()),
            "{to}"
        );
        let at = task(&s, "t-docs");
        assert_eq!(at.path, vp(to));
        let hold = s.hold(&at.path, at.index).expect(to);
        assert_eq!(hold.instance.as_deref(), Some("one"), "{to}");
        assert!(hold.stale, "the move changed no task line: {to}");
    }
}

/// A [`plan_session`] without statuses whose `t-bugs` instance `one` of `agent:claude` claimed
/// before the note was moved by `relocate`; and that claimant.
fn claimed_then_moved(relocate: Op) -> (Session, Claimant) {
    let mut s = plan_session(without_statuses());
    let one = agent("claude", "one", ClaimMode::Assigned);
    assert!(matches!(
        claim(&mut s, "t-bugs", &one, false),
        ClaimResult::Claimed { .. }
    ));
    s.apply_ops(&[relocate], &APP).unwrap();
    (s, one)
}

#[test]
fn r_3_3_79_without_statuses_a_claim_follows_its_note_too() {
    // R-3.3.79 (owner 2026-12-21, Q8): with `statuses = []` history alone holds
    // the claim, so a rename or move must not let another instance take the task.
    for (relocate, to) in moves_of_the_note() {
        let (mut s, one) = claimed_then_moved(relocate);
        let two = agent("claude", "two", ClaimMode::Assigned);
        let r = claim(&mut s, "t-bugs", &two, false);
        assert_eq!(held(&r).instance.as_deref(), Some("one"), "{to}");
        assert!(matches!(
            claim(&mut s, "t-bugs", &one, false),
            ClaimResult::Already { .. }
        ));
    }
}

#[test]
fn r_3_3_79_a_task_moved_to_another_note_ends_its_claim() {
    // R-3.3.79: a task moved out of its note leaves the claim behind; with statuses the moved
    // line is held by its assignees only (no instance), without statuses by nobody.
    let mut s = plan_session(VaultConfig::new("Personal", "UTC"));
    let one = agent("claude", "one", ClaimMode::Unassigned);
    claim(&mut s, "t-docs", &one, false);
    s.apply_ops(
        &[Op::Move {
            task: addr(&s, "t-docs"),
            before: None,
            note: vp("Garden/beds.md"),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(task(&s, "t-docs").path, vp("Garden/beds.md"));
    let r = claim(&mut s, "t-docs", &one, false);
    assert_eq!(held(&r).instance, None, "{r:?}");
    let mut s = plan_session(without_statuses());
    claim(&mut s, "t-bugs", &one, false);
    s.apply_ops(
        &[Op::Move {
            task: addr(&s, "t-bugs"),
            before: None,
            note: vp("Garden/beds.md"),
        }],
        &APP,
    )
    .unwrap();
    let at = task(&s, "t-bugs");
    assert!(s.hold(&at.path, at.index).is_none());
    let two = agent("claude", "two", ClaimMode::Assigned);
    assert!(matches!(
        claim(&mut s, "t-bugs", &two, false),
        ClaimResult::Claimed { .. }
    ));
}

#[test]
fn r_3_3_79_any_edit_of_the_task_ends_a_claim_without_a_claimant() {
    // R-3.3.79 (owner 2026-12-21, Q9 of docs/proposals/review-answers-2026-12-21.md): with
    // `statuses = []` a claim by a person without a handle writes nothing to the line, so any
    // change to the task's line or description afterwards ends it; a change to another task
    // does not.
    type Edit = Box<dyn Fn(&Session) -> Op>;
    let edits: Vec<(&str, Edit)> = vec![
        (
            "retitle",
            Box::new(|s| Op::SetTitle {
                task: addr(s, "t-docs"),
                title: "Write the docs".into(),
            }),
        ),
        (
            "assign",
            Box::new(|s| Op::UpdateTask {
                task: addr(s, "t-docs"),
                changes: vec![crate::ops::FieldChange::Add {
                    key: "assign".into(),
                    value: Some("sam".into()),
                }],
            }),
        ),
        // A date on or before today (2026-11-25), so the agent's claim after it may go ahead
        // (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md; it was 2026-12-03 before that rule).
        (
            "date",
            Box::new(|s| Op::SetDue {
                task: addr(s, "t-docs"),
                due: Some(jiff::civil::date(2026, 11, 24)),
            }),
        ),
    ];
    for (what, edit) in edits {
        let mut s = session_with(without_statuses(), env());
        assert!(matches!(
            claim(&mut s, "t-docs", &person(None), false),
            ClaimResult::Claimed { .. }
        ));
        let wide = agent("claude", "w", ClaimMode::Unassigned);
        assert_eq!(
            held(&claim(&mut s, "t-docs", &wide, false)).by,
            Vec::<String>::new()
        );
        // Another task's change leaves it standing.
        s.apply_ops(
            &[Op::SetTitle {
                task: addr(&s, "t-bugs"),
                title: "Fix the bug".into(),
            }],
            &APP,
        )
        .unwrap();
        assert!(s.hold(&vp("Inbox.md"), 0).is_some(), "{what}");
        let op = edit(&s);
        s.apply_ops(&[op], &APP).unwrap();
        assert!(s.hold(&vp("Inbox.md"), 0).is_none(), "{what}");
        let r = claim(&mut s, "t-docs", &wide, false);
        if what == "assign" {
            // Free now, but the agent's mode keeps it off a task assigned to sam.
            assert!(
                matches!(
                    r,
                    ClaimResult::Refused(ClaimRefusal::AssignedToOthers { .. })
                ),
                "{r:?}"
            );
        } else {
            assert!(matches!(r, ClaimResult::Claimed { .. }), "{what}: {r:?}");
        }
    }
}

#[test]
fn r_3_3_79_a_description_change_ends_a_claim_without_a_claimant() {
    // R-3.3.79 (review question Q9, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md):
    // with `statuses = []` a claim by a person without a handle writes nothing to the line, so a
    // change to the task's description ends it as a change to its line does; another task's
    // description leaves it standing.
    let mut s = session_with(without_statuses(), env());
    assert!(matches!(
        claim(&mut s, "t-docs", &person(None), false),
        ClaimResult::Claimed { .. }
    ));
    let other = TASKS.replace("@id(t-bugs)\n", "@id(t-bugs)\n  Look at the logs.\n");
    write_inbox(&mut s, &other, &APP);
    assert!(s.hold(&vp("Inbox.md"), 0).is_some());
    let own = other.replace("@id(t-docs)\n", "@id(t-docs)\n  Start with the outline.\n");
    write_inbox(&mut s, &own, &APP);
    assert!(s.hold(&vp("Inbox.md"), 0).is_none());
    // Free now: another claimant takes it.
    let wide = agent("claude", "w", ClaimMode::Unassigned);
    let r = claim(&mut s, "t-docs", &wide, false);
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
}

#[test]
fn r_3_3_79_with_a_claim_status_an_edit_leaves_a_claim_without_a_claimant_standing() {
    // R-3.3.79 (owner 2026-12-21, Q10 of docs/proposals/review-answers-2026-12-21.md): with
    // a claim status the line shows the claim, so a claim by a person without a handle stands
    // like any claim: setting a due date keeps it held, with its since, and an agent is told
    // so.
    let mut s = session_with(VaultConfig::new("Personal", "UTC"), env());
    let ClaimResult::Claimed { change, .. } = claim(&mut s, "t-docs", &person(None), false) else {
        panic!("not claimed");
    };
    s.apply_ops(
        &[Op::SetDue {
            task: addr(&s, "t-docs"),
            due: Some(jiff::civil::date(2026, 12, 3)),
        }],
        &APP,
    )
    .unwrap();
    let hold = s.hold(&vp("Inbox.md"), 0).expect("still held");
    assert_eq!(hold.since, Some(change.time));
    let wide = agent("claude", "w", ClaimMode::Unassigned);
    assert_eq!(
        held(&claim(&mut s, "t-docs", &wide, false)).since,
        Some(change.time)
    );
    // The same person claiming again has it already.
    assert!(matches!(
        claim(&mut s, "t-docs", &person(None), false),
        ClaimResult::Already { .. }
    ));
}

#[test]
fn r_3_3_79_an_editor_s_write_ends_a_claim_without_a_claimant() {
    // R-3.3.79 (owner 2026-12-21, Q9): a whole-note write by another program
    // that changes the task's line ends it as an op does.
    let mut s = session_with(without_statuses(), env());
    claim(&mut s, "t-docs", &person(None), false);
    write_inbox(
        &mut s,
        &TASKS.replace("Write docs", "Write the docs"),
        &Actor::Cli,
    );
    assert!(s.hold(&vp("Inbox.md"), 0).is_none());
}

#[test]
fn r_3_10_30_held_before_follows_the_note_across_a_rename_or_a_move() {
    // R-3.10.30, R-3.3.79 (`statuses = []` confirmed 2026-12-08, the note followed across
    // renames by the owner's answer to Q8, 2026-12-21): history's claim from before the note
    // was renamed or moved still holds the task, so an app edit after the move says whose it
    // was.
    for (relocate, to) in moves_of_the_note() {
        let (mut s, _) = claimed_then_moved(relocate);
        let r = s
            .apply_ops(
                &[Op::SetTitle {
                    task: addr(&s, "t-bugs"),
                    title: "Fix the bug".into(),
                }],
                &APP,
            )
            .unwrap();
        let held = r.held_before.expect(to);
        assert_eq!(held.by, vec!["agent:claude".to_owned()], "{to}");
        assert_eq!(held.instance.as_deref(), Some("one"), "{to}");
    }
}

#[test]
fn r_3_10_30_held_before_a_claim_without_a_claimant_ends_at_the_first_edit() {
    // R-3.10.30, R-3.3.79 (owner 2026-12-21, Q9): with `statuses = []` a claim by
    // a person without a handle holds the task until its line changes: the first edit goes
    // over it, the second over nobody's.
    let mut s = session_with(without_statuses(), env());
    assert!(matches!(
        claim(&mut s, "t-docs", &person(None), false),
        ClaimResult::Claimed { .. }
    ));
    let edit = |s: &mut Session, title: &str| {
        s.apply_ops(
            &[Op::SetTitle {
                task: addr(s, "t-docs"),
                title: title.into(),
            }],
            &APP,
        )
        .unwrap()
        .held_before
    };
    assert!(edit(&mut s, "Write the docs").is_some());
    assert_eq!(edit(&mut s, "Write all the docs"), None);
}

#[test]
fn r_3_10_30_held_before_a_claim_without_a_claimant_ends_at_an_edit_history_missed() {
    // R-3.10.30, R-3.3.79 (owner 2026-12-21, Q9): an edit of the task's line by
    // another program, written straight to the file, ends a claim without a claimant too.
    let (mut s, fs) = session_holding(without_statuses(), env(), TASKS);
    assert!(matches!(
        claim(&mut s, "t-docs", &person(None), false),
        ClaimResult::Claimed { .. }
    ));
    fs.write_atomic(
        &vp("Inbox.md"),
        TASKS.replace("Write docs", "Write the docs").as_bytes(),
    )
    .unwrap();
    let r = s
        .apply_ops(
            &[Op::SetTitle {
                task: addr(&s, "t-docs"),
                title: "Write all the docs".into(),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(r.held_before, None);
}

#[test]
fn r_3_4_30_a_claim_for_a_server_that_changes_nothing_is_refused_before_it_writes() {
    // R-3.4.30 (confirmed 2026-12-08; kept over Q11's known limit, assumed 2026-12-22): with
    // `statuses = []`, a claim by the agent already assigned, or by a person without a handle,
    // of a task with an `@id` changes nothing in the file: for a server it is refused as
    // `unconfirmable`, with no write and no claim note. A claim that changes the line (one that
    // assigns, or gives the task its `@id`), or any claim in a vault with statuses, goes ahead.
    // Without a server, the same claims go ahead as before.
    let inbox = "# Inbox\n- [ ] Write docs @id(t-docs)\n- [ ] Fix bug @assign(agent:claude) @id(t-bugs)\n- [ ] No id yet\n";
    let (mut s, _) = session_holding(without_statuses(), env(), inbox);
    let changes = |s: &Session| s.changes(&ChangeFilter::default()).unwrap().len();
    let before = changes(&s);
    let one = agent("claude", "one", ClaimMode::Unassigned);
    for (id, who) in [("t-bugs", &one), ("t-docs", &person(None))] {
        let at = task(&s, id);
        let actor = if who.is_agent() { claude() } else { Actor::Cli };
        let r = s.claim_for_server(&at, who, false, &actor).unwrap();
        assert_eq!(r, ClaimResult::Refused(ClaimRefusal::Unconfirmable), "{id}");
        assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, inbox, "{id}");
        assert_eq!(changes(&s), before, "{id}");
    }
    // The task without an `@id` gets one, so the file changes: claimed.
    let at = TaskRef {
        path: vp("Inbox.md"),
        index: 2,
    };
    let r = s
        .claim_for_server(&at, &person(None), false, &Actor::Cli)
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
    // Assigning changes the line: claimed.
    let r = s
        .claim_for_server(&task(&s, "t-docs"), &one, false, &claude())
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");

    // Without a server, the claim that changes nothing in the file still works.
    let (mut s, _) = session_holding(without_statuses(), env(), inbox);
    assert!(matches!(
        claim(&mut s, "t-bugs", &one, false),
        ClaimResult::Claimed { .. }
    ));
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, inbox);
    let at = task(&s, "t-bugs");
    assert!(s.hold(&at.path, at.index).is_some());

    // With statuses, the claim sets the claim status: claimed for a server too.
    let mut s = session_with(VaultConfig::new("Personal", "UTC"), env());
    let r = s
        .claim_for_server(&task(&s, "t-bugs"), &one, false, &claude())
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
}

#[test]
fn r_3_3_79_a_person_without_a_handle_holds_a_task_assigned_to_someone_else() {
    // R-3.3.79: the case the property test above once shrank to: the app's person, who has
    // no handle, claims a task assigned to `sam`, then `sam` claims it. The task has one
    // holder, so `sam` is refused with the holder, and the file still shows it held.
    let notes = "# Inbox\n- [ ] A @id(t-aaaa)\n- [ ] B @assign(agent:claude) @id(t-bbbb)\n- [ ] C @assign(sam) @id(t-cccc)\n";
    let (mut s, _) = session(&[("Inbox.md", notes)]);
    let first = claim(&mut s, "t-cccc", &person(None), false);
    assert!(matches!(first, ClaimResult::Claimed { .. }), "{first:?}");
    let second = claim(&mut s, "t-cccc", &person(Some("sam")), false);
    assert!(
        matches!(second, ClaimResult::Refused(ClaimRefusal::Held { .. })),
        "{second:?}"
    );
    assert!(s.hold(&vp("Inbox.md"), 2).is_some());
}

#[test]
fn r_3_4_30_a_claim_by_place_for_a_server_claims_nothing_once_its_line_holds_another_task() {
    // app-sync §3.6: a task without an `@id` is named by its place. Once the server's version
    // is pulled, that place may hold another task (another device added one above it): the
    // claim is then refused as a conflict and nothing is written, never made on that task.
    let inbox = "# Inbox\n- [ ] Book the venue\n- [ ] Send invites\n";
    let (mut s, _) = session(&[("Inbox.md", inbox)]);
    let op = Op::ClaimTask {
        task: at("Inbox.md", 2),
        force: false,
    };
    let place = s.claim_place(&op).unwrap();
    assert_eq!(place.as_deref(), Some("Book the venue"));
    // As a pull of another device's version.
    write_inbox(
        &mut s,
        "# Inbox\n- [ ] Sam's new task\n- [ ] Book the venue\n- [ ] Send invites\n",
        &Actor::Cli,
    );
    let before = s.read_note(&vp("Inbox.md")).unwrap().text;
    let err = s
        .decide_claim_for_server(&op, &APP, Some("bo"), place.as_deref())
        .unwrap_err();
    assert_eq!(err.code, "conflict");
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, before);
    // A place that still holds the task's line is claimed, for the member's handle.
    let op = Op::ClaimTask {
        task: at("Inbox.md", 3),
        force: false,
    };
    let place = s.claim_place(&op).unwrap();
    let (decided, change) = s
        .decide_claim_for_server(&op, &APP, Some("bo"), place.as_deref())
        .unwrap();
    let r = decided.unwrap();
    assert!(change.is_some());
    assert_eq!(r.change, change.map(|c| c.id));
    assert!(line(&s, 2).starts_with("- [ ] Book the venue @status(In progress) @assign(bo) @id("));
    // A task named by its `@id` has no place to check.
    let id = r.task.unwrap().id.unwrap();
    let release = Op::ReleaseClaim {
        task: TaskAddress {
            id: Some(id),
            ..at("Inbox.md", 3)
        },
    };
    assert_eq!(s.claim_place(&release).unwrap(), None);
    let (decided, _) = s
        .decide_claim_for_server(&release, &APP, Some("bo"), None)
        .unwrap();
    assert!(decided.unwrap().change.is_some());
    // Not a claim op.
    let other = Op::EnsureId {
        task: at("Inbox.md", 3),
    };
    assert_eq!(s.claim_place(&other).unwrap_err().code, "invalid");
    // Another device's claim of the task itself keeps its title: decided on, and refused
    // naming the holder.
    let op = Op::ClaimTask {
        task: at("Inbox.md", 2),
        force: false,
    };
    let place = s.claim_place(&op).unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text.replace(
        "- [ ] Sam's new task",
        "- [ ] Sam's new task @status(In progress) @assign(sam)",
    );
    write_inbox(&mut s, &text, &Actor::Cli);
    let (decided, change) = s
        .decide_claim_for_server(&op, &APP, Some("bo"), place.as_deref())
        .unwrap();
    assert!(change.is_none());
    let Err(ClaimRefusal::Held { hold }) = decided else {
        panic!("{decided:?}")
    };
    assert_eq!(hold.by, vec!["sam".to_owned()]);
}
