// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Agents page's data (R-3.3.88, R-3.10.33): who the agents are, from config, assignees,
//! history and presence; what each holds, waits on a person for, holds stale and is given; its
//! identity in `config.toml`, edited in place; and the Changes feed filtered by one agent.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use super::claims::task;
use super::*;
use crate::history::{ChangeFilter, ChangeOp};
use crate::ops::Claimant;
use crate::vault::presence;
use crate::vault::{AgentChange, AgentColor, ClaimMode, KeyChange, NativeFs};

const INBOX_PATH: &str = "Inbox.md";

/// Claude holds one task and waits on a decision for another; bot is given one task and holds a
/// task whose claim goes stale; a third task waits on a blocker assigned to bot (no decision).
const TASKS: &str = "# Inbox\n\
- [ ] Draft the plan @assign(agent:claude) @id(t-plan)\n\
- [ ] Publish the page @assign(agent:claude) @blocked-by(t-pick) @id(t-page)\n\
- [ ] Pick a hosting provider @id(t-pick)\n\
- [ ] Tidy the docs @assign(agent:bot) @id(t-tidy)\n\
- [ ] Old chore @assign(agent:bot) @id(t-old1)\n\
- [ ] Waits on bot @assign(agent:claude) @blocked-by(t-tidy) @id(t-wbot)\n\
- [x] Done one @assign(agent:claude) @done(2026-11-20) @id(t-done)\n\
- [ ] Sam's own @assign(sam) @id(t-sams)\n";

fn claim_as(s: &mut Session, id: &str, name: &str) {
    let at = task(s, id);
    let who = Claimant {
        by: Some(format!("agent:{name}")),
        instance: Some("one".into()),
        mode: Some(ClaimMode::Assigned),
    };
    let result = s
        .claim(&at, &who, false, &Actor::Agent(name.into()))
        .unwrap();
    assert!(
        matches!(result, crate::session::ClaimResult::Claimed { .. }),
        "{result:?}"
    );
}

fn titles(rows: &[TaskRow]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

fn agent<'a>(list: &'a [AgentSummary], name: &str) -> &'a AgentSummary {
    list.iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("no {name} in {list:?}"))
}

/// A session over `fs` holding `text` in [`INBOX_PATH`], its clock at [`NOW`].
fn clocked_on<F: Fs + 'static>(fs: Arc<F>, text: &str) -> (Session, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(NOW));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let mut s = Session::init("v1", fs, VaultConfig::new("Personal", "UTC"), &APP, env)
        .unwrap()
        .with_now(now());
    let expected = s.read_note(&vp(INBOX_PATH)).ok().map(|d| d.hash);
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp(INBOX_PATH),
            expected,
            text: text.into(),
        }],
        &APP,
    )
    .unwrap();
    (s, clock)
}

/// A session over `fs` with [`TASKS`], claude holding `t-plan` and bot holding `t-old1` two
/// hours and more ago (stale) and `t-tidy` not at all.
fn fixture_on<F: Fs + 'static>(fs: Arc<F>) -> (Session, Arc<ManualClock>) {
    let (mut s, clock) = clocked_on(fs, TASKS);
    claim_as(&mut s, "t-old1", "bot");
    clock.advance(jiff::SignedDuration::from_mins(150));
    claim_as(&mut s, "t-plan", "claude");
    (s, clock)
}

#[test]
fn r_3_10_33_each_agent_lists_working_waiting_stale_and_assigned() {
    // R-3.3.88, R-3.10.33
    let (s, _) = fixture_on(Arc::new(MemoryFs::new()));
    let list = s.list_agents().unwrap();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    // Both changed the vault (their claims); the one that changed it last comes first.
    assert_eq!(names, ["claude", "bot"]);
    let claude = agent(&list, "claude");
    assert_eq!(titles(&claude.working), ["Draft the plan"]);
    assert_eq!(claude.stale, []);
    // Waiting on you: the decision assigned to nobody, with the task waiting on it; a blocker
    // given to an agent is no decision, so that task is just assigned.
    assert_eq!(claude.waiting.len(), 1);
    assert_eq!(claude.waiting[0].decision.title, "Pick a hosting provider");
    assert_eq!(titles(&claude.waiting[0].waiting), ["Publish the page"]);
    assert_eq!(titles(&claude.assigned), ["Waits on bot"]);
    assert_eq!(
        claude.counts,
        AgentCounts {
            working: 1,
            stale: 0,
            waiting: 1,
            assigned: 1
        }
    );
    assert!(claude.last_change.is_some());
    assert_eq!(claude.presence, None);
    assert_eq!(claude.claim, ClaimMode::Assigned);
    assert_eq!(claude.color, AgentColor::generated("claude"));
    assert!(!claude.color_set && !claude.configured);
    assert_eq!(claude.label, None);
    let bot = agent(&list, "bot");
    assert_eq!(titles(&bot.stale), ["Old chore"]);
    assert!(bot.stale[0].hold.as_ref().unwrap().stale);
    assert_eq!(bot.working, []);
    assert_eq!(titles(&bot.assigned), ["Tidy the docs"]);
    assert_eq!(bot.waiting, []);
    // Done tasks and people are no part of it.
    assert!(!list.iter().any(|a| a.name == "sam"));
}

#[test]
fn r_3_10_33_a_decision_assigned_to_a_person_counts_and_one_to_an_agent_does_not() {
    // R-3.6.71: a blocker assigned to a person waits on a person; two tasks waiting on one
    // decision count it once.
    let (s, _) = session(&[(
        INBOX_PATH,
        "# Inbox\n- [ ] A @assign(agent:claude) @blocked-by(t-dec1)\n- [ ] B @assign(agent:claude) @blocked-by(t-dec1) @blocked-by(t-dec2)\n- [ ] Decide @assign(sam) @id(t-dec1)\n- [ ] Robot @assign(sam) @assign(agent:bot) @id(t-dec2)\n- [x] Closed @done(2026-11-20) @id(t-dec3)\n- [ ] C @assign(agent:claude) @blocked-by(t-dec3) @blocked-by(t-none)\n",
    )]);
    let list = s.list_agents().unwrap();
    let claude = agent(&list, "claude");
    assert_eq!(claude.counts.waiting, 1);
    assert_eq!(claude.waiting[0].decision.title, "Decide");
    assert_eq!(titles(&claude.waiting[0].waiting), ["A", "B"]);
    // C's blockers are closed or missing: it is just assigned.
    assert_eq!(titles(&claude.assigned), ["C"]);
    // bot is known by its assignment only.
    let bot = agent(&list, "bot");
    assert_eq!(titles(&bot.assigned), ["Robot"]);
    assert_eq!(bot.last_change, None);
}

#[test]
fn r_3_3_88_agents_are_known_from_config_and_presence_too() {
    // R-3.3.88: an agent with only a `[agents.<name>]` table, or only presence on this device,
    // is listed; one with presence comes before one without activity.
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::new(dir.path()));
    let (mut s, _) = session_on(fs.clone(), &[(INBOX_PATH, "# Inbox\n")]);
    s.set_agent(
        "helper",
        &AgentChange {
            label: KeyChange::Set("Helper".into()),
            color: KeyChange::Set(AgentColor::Violet),
            claim: Some(ClaimMode::Unassigned),
        },
        &APP,
    )
    .unwrap();
    presence::record(
        fs.as_ref(),
        &presence::Presence {
            name: "watcher".into(),
            last_seen: NOW,
            client: Some("claude-code".into()),
            read_only: true,
            instance: None,
            mount: Some(presence::Mount::Fuse),
        },
    )
    .unwrap();
    let list = s.list_agents().unwrap();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["watcher", "helper"]);
    let helper = agent(&list, "helper");
    assert_eq!(helper.label.as_deref(), Some("Helper"));
    assert_eq!(helper.color, AgentColor::Violet);
    assert!(helper.color_set && helper.configured);
    assert_eq!(helper.claim, ClaimMode::Unassigned);
    let watcher = agent(&list, "watcher");
    let p = watcher.presence.as_ref().unwrap();
    assert_eq!(p.last_seen, NOW.to_string());
    assert_eq!(p.client.as_deref(), Some("claude-code"));
    assert!(p.read_only);
    // R-3.3.83: how it reached the folder, for the card's note.
    assert_eq!(p.mount.as_deref(), Some("fuse"));
}

#[test]
fn r_3_3_88_set_agent_writes_config_in_place_as_the_actor_and_takes_effect() {
    // R-3.3.88: a minimal edit of `config.toml`, a change by the caller in history, and the
    // session's claim mode follows at once.
    let (mut s, fs) = session(&[(INBOX_PATH, "# Inbox\n- [ ] Free task @id(t-free)\n")]);
    let path = vp(crate::vault::CONFIG_PATH);
    let before = String::from_utf8(fs.read(&path).unwrap().unwrap()).unwrap();
    s.set_agent(
        "claude",
        &AgentChange {
            claim: Some(ClaimMode::Unassigned),
            ..AgentChange::default()
        },
        &APP,
    )
    .unwrap();
    let after = String::from_utf8(fs.read(&path).unwrap().unwrap()).unwrap();
    assert_eq!(
        after,
        format!("{before}\n[agents.claude]\nclaim = \"unassigned\"\n")
    );
    assert_eq!(s.config().claim_mode("claude"), ClaimMode::Unassigned);
    let records = s
        .vault()
        .history()
        .list(&ChangeFilter {
            path: Some(path.clone()),
            ..ChangeFilter::default()
        })
        .unwrap();
    let last = records.last().unwrap();
    assert_eq!((last.actor.clone(), last.op), (APP, ChangeOp::Modify));
    // In the new mode claude may take an unassigned task.
    let at = task(&s, "t-free");
    let who = Claimant {
        by: Some("agent:claude".into()),
        instance: Some("one".into()),
        mode: Some(s.config().claim_mode("claude")),
    };
    let r = s
        .claim(&at, &who, false, &Actor::Agent("claude".into()))
        .unwrap();
    assert!(
        matches!(r, crate::session::ClaimResult::Claimed { .. }),
        "{r:?}"
    );
    // The same change again writes nothing.
    let n = s.vault().history().records().unwrap().len();
    s.set_agent(
        "claude",
        &AgentChange {
            claim: Some(ClaimMode::Unassigned),
            ..AgentChange::default()
        },
        &APP,
    )
    .unwrap();
    assert_eq!(s.vault().history().records().unwrap().len(), n);
    // Refusals: a bad name, a bad label; nothing written.
    let e = s
        .set_agent("two words", &AgentChange::default(), &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    let e = s
        .set_agent(
            "claude",
            &AgentChange {
                label: KeyChange::Set(String::new()),
                ..AgentChange::default()
            },
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(s.vault().history().records().unwrap().len(), n);
}

#[test]
fn r_3_3_88_a_refresh_takes_in_config_changed_by_another_program() {
    // R-3.3.88: a long-running session (`allmend mcp`) sees a claim mode set in the app.
    let (mut s, fs) = session(&[(INBOX_PATH, "# Inbox\n")]);
    let path = vp(crate::vault::CONFIG_PATH);
    let text = String::from_utf8(fs.read(&path).unwrap().unwrap()).unwrap();
    fs.write_atomic(
        &path,
        format!("{text}\n[agents.claude]\nclaim = \"unassigned\"\nlabel = \"Claude\"\n").as_bytes(),
    )
    .unwrap();
    assert_eq!(s.config().claim_mode("claude"), ClaimMode::Assigned);
    s.refresh().unwrap();
    assert_eq!(s.config().claim_mode("claude"), ClaimMode::Unassigned);
    assert_eq!(s.config().agent_label("claude"), Some("Claude"));
    // A file made invalid keeps the settings read last.
    fs.write_atomic(&path, b"week_start = \"someday\"\n")
        .unwrap();
    s.refresh().unwrap();
    assert_eq!(s.config().claim_mode("claude"), ClaimMode::Unassigned);
}

#[test]
fn r_3_3_88_a_refresh_takes_in_new_statuses_and_a_new_name_in_the_index_too() {
    // R-3.3.88: the session takes in every key of a changed `config.toml`, so the index's
    // status spelling and group order and its `vault:` term agree with the vault's info.
    let (mut s, fs) = session(&[(
        INBOX_PATH,
        "# Inbox\n- [ ] Plain\n- [ ] Started @status(in progress)\n- [ ] Looked at @status(review)\n",
    )]);
    let query = |s: &Session, text: &str| {
        s.query_tasks(&TaskQuery::Query {
            limit: None,
            text: text.into(),
        })
        .unwrap()
    };
    fs.write_atomic(
        &vp(crate::vault::CONFIG_PATH),
        b"name = \"Work\"\ntimezone = \"UTC\"\nstatuses = [\"Review\", \"In progress\"]\n",
    )
    .unwrap();
    s.refresh().unwrap();
    let info = s.summary();
    assert_eq!(info.name, "Work");
    assert_eq!(info.statuses, ["Review", "In progress"]);
    let grouped = query(&s, "is:open\ngroup: status");
    assert_eq!(grouped.statuses, info.statuses);
    let rows: Vec<(&str, Option<&str>)> = grouped
        .tasks
        .as_ref()
        .unwrap()
        .iter()
        .map(|t| (t.title.as_str(), t.status_name.as_deref()))
        .collect();
    // Plain open first, then the statuses in the new order, each spelt as the new config
    // spells it (before the refresh, `review` was unknown: last and as written).
    assert_eq!(
        rows,
        [
            ("Plain", None),
            ("Looked at", Some("Review")),
            ("Started", Some("In progress"))
        ]
    );
    assert_eq!(query(&s, "vault:work").tasks.unwrap().len(), 3);
    assert_eq!(query(&s, "vault:personal").tasks.unwrap().len(), 0);
}

#[test]
fn r_3_10_33_the_agent_prefix_counts_in_any_letter_case() {
    // R-3.10.33: `hold.by` and assignees name the agent with the prefix in any letter case.
    let (s, _) = session(&[(
        INBOX_PATH,
        "# Inbox\n- [ ] Held @status(In progress) @assign(AGENT:claude)\n- [ ] Given @assign(Agent:claude)\n",
    )]);
    let list = s.list_agents().unwrap();
    let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["claude"]);
    let claude = agent(&list, "claude");
    assert_eq!(titles(&claude.working), ["Held"]);
    assert_eq!(titles(&claude.assigned), ["Given"]);
}

#[test]
fn r_3_10_33_set_agent_is_a_conflict_while_another_program_keeps_writing_the_file() {
    // R-3.10.33: `conflict` when another program kept changing `config.toml`; nothing of the
    // edit is written.
    let (mut s, fs) = session_on(Arc::new(crate::vault::TestFs::default()), &[]);
    let path = vp(crate::vault::CONFIG_PATH);
    *fs.churn.lock().unwrap() = Some(path.clone());
    let e = s
        .set_agent(
            "claude",
            &AgentChange {
                label: KeyChange::Set("Claude".into()),
                ..AgentChange::default()
            },
            &APP,
        )
        .unwrap_err();
    *fs.churn.lock().unwrap() = None;
    assert_eq!(e.code, "conflict");
    let text = String::from_utf8(fs.inner.read(&path).unwrap().unwrap()).unwrap();
    assert!(!text.contains("[agents.claude]"), "{text}");
    assert_eq!(s.config().agent_label("claude"), None);
}

#[test]
fn r_3_10_33_waiting_decisions_and_their_tasks_are_listed_up_to_the_limit() {
    // R-3.10.33: at most 50 decisions, each with at most 50 waiting tasks; the count says how
    // many decisions there are.
    let limit = crate::session::AGENT_SECTION_LIMIT;
    let mut text = String::from("# Inbox\n- [ ] Big decision @id(t-big0)\n");
    for i in 0..=limit {
        let _ = writeln!(
            text,
            "- [ ] Wait {i} @assign(agent:claude) @blocked-by(t-big0)"
        );
        let _ = writeln!(text, "- [ ] Decide {i} @id(t-d{i:03})");
        let _ = writeln!(
            text,
            "- [ ] Blocked {i} @assign(agent:bot) @blocked-by(t-d{i:03})"
        );
    }
    let (s, _) = session(&[(INBOX_PATH, &text)]);
    let list = s.list_agents().unwrap();
    let claude = agent(&list, "claude");
    assert_eq!(claude.counts.waiting, 1);
    assert_eq!(claude.waiting[0].decision.title, "Big decision");
    assert_eq!(claude.waiting[0].waiting.len(), limit);
    assert_eq!(claude.waiting[0].waiting[0].title, "Wait 0");
    let bot = agent(&list, "bot");
    assert_eq!(bot.counts.waiting, limit + 1);
    assert_eq!(bot.waiting.len(), limit);
    assert!(bot.waiting.iter().all(|d| d.waiting.len() == 1));
}

/// The agents' names on the page, each folded as claims fold it.
fn folded_names(list: &[AgentSummary]) -> BTreeSet<String> {
    list.iter()
        .map(|a| crate::model::fold::fold(&a.name))
        .collect()
}

#[test]
fn r_3_10_33_names_that_differ_only_in_case_are_one_agent() {
    // R-3.3.88, R-3.10.33, review question vault-core-session#2 (assumed 2026-11-30, not
    // confirmed): `@assign(agent:Claude)` lets `agent:claude` claim the task (claims fold
    // case), and the page shows one card holding the task once, not one card per spelling.
    let (mut s, _) = session(&[(
        INBOX_PATH,
        "# Inbox\n\
- [ ] Given in capitals @assign(agent:Claude) @id(t-cap1)\n\
- [ ] Shouted @assign(agent:CLAUDE) @id(t-cap2)\n",
    )]);
    claim_as(&mut s, "t-cap1", "claude");
    let list = s.list_agents().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    // History spells it `claude` (its claim); the tasks' spellings come after history.
    let claude = &list[0];
    assert_eq!(claude.name, "claude");
    assert_eq!(titles(&claude.working), ["Given in capitals"]);
    assert_eq!(titles(&claude.assigned), ["Shouted"]);
    assert_eq!(claude.counts.working + claude.counts.assigned, 2);
    assert!(claude.last_change.is_some());
}

#[test]
fn r_3_10_33_config_spelling_names_the_agent_and_gives_its_settings() {
    // R-3.3.88, R-3.10.33, review question vault-core-session#2 (assumed 2026-11-30, not
    // confirmed): config.toml's spelling wins over history's and the tasks'; its label,
    // colour and claim mode are the card's, and the claim mode applies to `agent:claude`.
    let (mut s, _) = session(&[(
        INBOX_PATH,
        "# Inbox\n- [ ] Plan @assign(agent:claude) @id(t-plan)\n- [ ] Free @id(t-free)\n",
    )]);
    s.set_agent(
        "Claude",
        &AgentChange {
            label: KeyChange::Set("Helper".into()),
            color: KeyChange::Set(AgentColor::Teal),
            claim: Some(ClaimMode::Unassigned),
        },
        &APP,
    )
    .unwrap();
    claim_as(&mut s, "t-plan", "claude");
    let list = s.list_agents().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    let a = &list[0];
    assert_eq!(a.name, "Claude");
    assert_eq!(a.label.as_deref(), Some("Helper"));
    assert_eq!(a.color, AgentColor::Teal);
    assert!(a.color_set && a.configured);
    assert_eq!(a.claim, ClaimMode::Unassigned);
    assert_eq!(titles(&a.working), ["Plan"]);
    // The lookups by another spelling find the same table.
    let config = s.config();
    assert_eq!(config.claim_mode("claude"), ClaimMode::Unassigned);
    assert_eq!(config.agent_label("CLAUDE"), Some("Helper"));
    assert_eq!(config.agent_key("claude"), "Claude");
    assert_eq!(config.agent_key("bot"), "bot");
    // So `agent:claude` claims a task nobody is assigned to, as `unassigned` allows.
    let who = s.claimant(&Actor::Agent("claude".into()), None, Some("one"));
    assert_eq!(who.mode, Some(ClaimMode::Unassigned));
}

fn seen(fs: &NativeFs, name: &str, last_seen: Timestamp) {
    presence::record(
        fs,
        &presence::Presence {
            name: name.into(),
            last_seen,
            client: None,
            read_only: false,
            instance: None,
            mount: None,
        },
    )
    .unwrap();
}

#[test]
fn r_3_10_33_the_newest_presence_of_a_name_in_any_case_is_the_cards() {
    // R-3.3.88, R-3.10.33, review question vault-core-session#2 (assumed 2026-11-30, not
    // confirmed): presence files for `claude` and `Claude` are one agent, seen when the newer
    // was, and spelled as it is.
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::new(dir.path()));
    let (s, _) = session_on(fs.clone(), &[(INBOX_PATH, "# Inbox\n")]);
    let older = NOW - jiff::SignedDuration::from_hours(1);
    seen(&fs, "claude", older);
    seen(&fs, "Claude", NOW);
    let list = s.list_agents().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].name, "Claude");
    let at = list[0].presence.as_ref().unwrap();
    assert_eq!(at.last_seen, NOW.to_string());
    // The other way round, the newer is still the one kept.
    seen(&fs, "claude", NOW + jiff::SignedDuration::from_hours(1));
    let list = s.list_agents().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].name, "claude");
    assert_eq!(
        list[0].presence.as_ref().unwrap().last_seen,
        (NOW + jiff::SignedDuration::from_hours(1)).to_string()
    );
}

#[test]
fn r_3_10_33_presence_spells_the_agent_before_its_tasks_do() {
    // R-3.10.33, review question vault-core-session#2: with no config and no history of its
    // own, presence's spelling names the agent, ahead of the tasks'.
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::new(dir.path()));
    let (s, _) = session_on(
        fs.clone(),
        &[(
            INBOX_PATH,
            "# Inbox\n- [ ] Sweep @assign(agent:bot) @id(t-sweep)\n",
        )],
    );
    seen(&fs, "Bot", NOW);
    let list = s.list_agents().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].name, "Bot");
    assert!(!list[0].configured);
    assert_eq!(list[0].last_change, None);
    assert_eq!(titles(&list[0].assigned), ["Sweep"]);
}

#[test]
fn r_3_10_33_the_newest_change_spells_the_agent_and_gives_its_last_change() {
    // R-3.10.33, review question vault-core-session#2: changes by `agent:claude` and later by
    // `agent:CLAUDE` are one agent, spelled as the newer change is, last changed then.
    let (mut s, clock) = clocked_on(
        Arc::new(MemoryFs::new()),
        "# Inbox\n- [ ] One @assign(agent:claude) @id(t-firs)\n- [ ] Two @assign(agent:claude) @id(t-secn)\n",
    );
    claim_as(&mut s, "t-firs", "claude");
    clock.advance(jiff::SignedDuration::from_mins(30));
    claim_as(&mut s, "t-secn", "CLAUDE");
    let list = s.list_agents().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].name, "CLAUDE");
    let t2 = NOW + jiff::SignedDuration::from_mins(30);
    assert_eq!(
        list[0].last_change.as_deref(),
        Some(t2.to_string().as_str())
    );
    assert_eq!(titles(&list[0].working), ["One", "Two"]);
}

#[test]
fn r_3_3_10_changes_by_an_agent_include_every_spelling_of_its_name() {
    // R-3.3.10, R-3.3.88, review question vault-core-session#2 (assumed 2026-11-30, not
    // confirmed): `Session::changes` (MCP `recent_changes`) folds an agent's name as the feed
    // does. Regression: `agent:Claude` found none of `agent:claude`'s changes.
    let (s, _) = fixture_on(Arc::new(MemoryFs::new()));
    let by = |actor: Actor| {
        s.changes(&ChangeFilter {
            actor: Some(actor),
            ..ChangeFilter::default()
        })
        .unwrap()
    };
    let exact = by(Actor::Agent("claude".into()));
    assert_ne!(exact, []);
    assert_eq!(by(Actor::Agent("Claude".into())), exact);
    assert_eq!(by(Actor::User("claude".into())), []);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]
    #[test]
    fn r_3_10_33_the_agents_do_not_change_with_the_case_of_their_names(
        given in proptest::collection::vec((0usize..3, proptest::prelude::any::<u8>()), 1..8),
    ) {
        // Review question vault-core-session#2: spelling each task's agent in another case
        // keeps the same agents, each with the same tasks.
        const NAMES: [&str; 3] = ["claude", "bot", "codex"];
        let spell = |name: &str, mask: u8| -> String {
            name.chars()
                .enumerate()
                .map(|(i, c)| if mask >> (i % 8) & 1 == 1 { c.to_ascii_uppercase() } else { c })
                .collect()
        };
        let text = |cased: bool| {
            let mut text = String::from("# Inbox\n");
            for (i, (n, mask)) in given.iter().enumerate() {
                let name = if cased { spell(NAMES[*n], *mask) } else { NAMES[*n].to_owned() };
                let _ = writeln!(text, "- [ ] Task {i} @assign(agent:{name})");
            }
            text
        };
        let cards = |text: &str| {
            let (s, _) = session(&[(INBOX_PATH, text)]);
            let list = s.list_agents().unwrap();
            let by: Vec<(String, Vec<String>)> = list
                .iter()
                .map(|a| (
                    crate::model::fold::fold(&a.name),
                    a.assigned.iter().map(|r| r.title.clone()).collect(),
                ))
                .collect();
            (folded_names(&list), by)
        };
        let (plain_names, mut plain) = cards(&text(false));
        let (cased_names, mut cased) = cards(&text(true));
        plain.sort();
        cased.sort();
        proptest::prop_assert_eq!(plain_names, cased_names);
        proptest::prop_assert_eq!(plain, cased);
    }
}

#[test]
fn r_3_10_7_the_feed_filters_by_one_actor() {
    // R-3.10.7, R-3.10.33: `actor` keeps only that actor's changes, exactly.
    let (s, _) = fixture_on(Arc::new(MemoryFs::new()));
    let by = |actor: Option<Actor>, kind: Option<&str>| -> Vec<Actor> {
        s.history(&HistoryFilter {
            actor,
            actor_kind: kind.map(str::to_owned),
            ..HistoryFilter::default()
        })
        .unwrap()
        .into_iter()
        .map(|e| e.actor)
        .collect()
    };
    let claude = by(Some(Actor::Agent("claude".into())), None);
    assert_eq!(claude, [Actor::Agent("claude".into())]);
    assert_eq!(by(Some(Actor::Agent("bot".into())), None).len(), 1);
    // An agent's name folds case as claims fold it (review question vault-core-session#2,
    // assumed 2026-11-30, not confirmed; this test pinned `agent:Claude` matching nothing).
    assert_eq!(
        by(Some(Actor::Agent("Claude".into())), None),
        [Actor::Agent("claude".into())]
    );
    assert_eq!(by(Some(Actor::User("claude".into())), None), []);
    // With a kind, both apply.
    assert_eq!(by(Some(Actor::Agent("claude".into())), Some("people")), []);
    assert_eq!(by(None, Some("agents")).len(), 2);
}

#[test]
fn r_3_10_33_the_agents_page_stays_within_its_budget_on_a_large_vault() {
    // docs/proposals/agents-in-the-app.md §3.5: the Agents page's data in under 100 ms (a
    // release build; debug builds get 20 times that) on R-3.2.28's 10,000 notes and 50,000
    // tasks, with 5,000 changes by one agent in history and its tasks spread through the vault.
    let slack: u32 = if cfg!(debug_assertions) { 20 } else { 1 };
    let fs = Arc::new(MemoryFs::new());
    for i in 0..10_000 {
        let mut text = format!(
            "# Note {i}\n\nSome text about topic{}.\n\n## Tasks\n",
            i % 100
        );
        for k in 0..5 {
            // Some of claude's tasks get an id, so the test can claim them.
            let id = if k == 0 && i % 50 == 0 {
                format!(" @id(t-c{i:04})")
            } else {
                String::new()
            };
            let who = match (i + k) % 50 {
                0 => " @assign(agent:claude)",
                1 => " @assign(agent:bot)",
                2 => " @assign(sam)",
                _ => "",
            };
            let blocker = if (i + k) % 97 == 0 {
                " @blocked-by(t-dcsn)"
            } else {
                ""
            };
            // Due on or before today (2026-11-25), so the agent's claims below may go ahead
            // (docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md; they were due in December before that rule).
            let _ = writeln!(
                text,
                "- [ ] Task {i}-{k}{who}{blocker}{id} @due(2026-11-{:02})",
                1 + (i + k) % 25
            );
        }
        fs.write_atomic(&vp(&format!("area{}/note{i}.md", i % 20)), text.as_bytes())
            .unwrap();
    }
    fs.write_atomic(
        &vp("Decisions.md"),
        b"# Decisions\n- [ ] Decide @id(t-dcsn)\n",
    )
    .unwrap();
    let mut s = open_with_log(
        fs,
        (0..5_000_u32).map(|i| {
            (
                NOW + jiff::SignedDuration::from_secs(i.into()),
                u64::from(i),
                Actor::Agent("claude".into()),
                format!("area{}/note{}.md", i % 20, i),
            )
        }),
    );
    // Claude holds some of its tasks through claims, so each hold's standing claim is read.
    let claimed = 40;
    // (From the second: the first is blocked, so it can't be claimed.)
    for i in 1..=claimed {
        claim_as(&mut s, &format!("t-c{:04}", i * 50), "claude");
    }
    // Warm: history read, as the page's first paint finds it after the app opened the vault.
    s.vault().history().refresh().unwrap();
    let start = Instant::now();
    let list = s.list_agents().unwrap();
    let took = start.elapsed();
    let claude = agent(&list, "claude");
    assert_eq!(
        claude.counts.assigned + claude.counts.waiting,
        claude.counts.assigned + 1
    );
    assert!(claude.counts.assigned > 900, "{:?}", claude.counts);
    assert_eq!(claude.assigned.len(), crate::session::AGENT_SECTION_LIMIT);
    assert_eq!(claude.counts.working, claimed);
    assert!(
        took < Duration::from_millis(100) * slack,
        "the Agents page's data took {took:?}"
    );
}

/// The owner, 2026-12-09: the app lags with several large vaults open. After every change in a
/// vault the sidebar asks each open vault for its newest 500 changes (its count of unreviewed
/// changes, `history { limit: 500 }`) and for the Agents listing (its badge): what one vault of
/// 1,500 notes answers on a history of 50,000 changes (49,400 left in the log by earlier sessions,
/// then 600 written now by agents and a person, so the newest page has versions to read), on
/// disk. Each timed call follows one new change, as in the app. Measured and reported (`perf:`
/// lines); the budget is R-3.6.154's 100 ms for a page's data, checked on the warm runs.
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_6_154_history_page_and_agents_on_fifty_thousand_changes() {
    const NOTES: usize = 1_500;
    const OLD: u32 = 49_400;
    const NEW: usize = 600;
    let actors = [
        Actor::Agent("claude".into()),
        Actor::Agent("bot".into()),
        Actor::App,
        Actor::Agent("scout".into()),
        Actor::External,
    ];
    let note = |i: usize, ticked: usize| {
        let mut text = format!("# Note {i}\n\nSome text about topic{}.\n\n", i % 100);
        for k in 0..6 {
            let mark = if k < ticked % 7 { 'x' } else { ' ' };
            let who = match (i + k) % 9 {
                0 => " @assign(agent:claude)",
                1 => " @assign(agent:bot)",
                _ => "",
            };
            let _ = writeln!(
                text,
                "- [{mark}] Task {i}-{k}{who} @due(2026-11-{:02})",
                1 + (i + k) % 25
            );
        }
        text
    };
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(NativeFs::new(dir.path()));
    for i in 0..NOTES {
        fs.write_atomic(
            &vp(&format!("area{}/note{i}.md", i % 20)),
            note(i, 0).as_bytes(),
        )
        .unwrap();
    }
    let mut s = open_with_log(
        fs,
        (0..OLD).map(|i| {
            let n = i as usize;
            (
                NOW - jiff::SignedDuration::from_secs(i64::from(OLD - i)),
                u64::from(i),
                actors[n % actors.len()].clone(),
                format!("area{}/note{}.md", n % 20, n % NOTES),
            )
        }),
    );
    let path = |n: usize| format!("area{}/note{}.md", n % 20, n % NOTES);
    for n in 0..NEW {
        write_text_as(
            &mut s,
            &path(n),
            &note(n % NOTES, n / NOTES + 1 + n % 5),
            &actors[n % actors.len()],
        );
    }
    let page = HistoryFilter {
        since: None,
        actor_kind: None,
        actor: None,
        path: None,
        unreviewed: false,
        limit: Some(500),
    };
    // The app's first load of each, after the vault opened.
    assert_eq!(s.history(&page).unwrap().len(), 500);
    assert!(s.list_agents().unwrap().len() >= 3);
    // Each timed call after one more change by an agent, as the app's reload after a change.
    let mut changes = NEW;
    let mut change = |s: &mut Session| {
        changes += 1;
        write_text_as(
            s,
            &path(changes),
            &note(changes % NOTES, changes),
            &actors[0],
        );
    };
    // The best of 5 (each after its own change): interference only ever adds time.
    let mut timed = |s: &mut Session, what: &str, op: &dyn Fn(&Session) -> usize| {
        let mut best = Duration::MAX;
        let mut all = Vec::new();
        for _ in 0..5 {
            change(s);
            let start = Instant::now();
            assert!(op(s) > 0, "{what}");
            let took = start.elapsed();
            best = best.min(took);
            all.push(took.as_millis());
        }
        eprintln!("perf: {what}: best {best:?}, all {all:?} ms");
        best
    };
    let history = timed(&mut s, "history page of 500 after a change", &|s| {
        let entries = s.history(&page).unwrap();
        assert!(entries.iter().any(|e| !e.events.is_empty()));
        entries.len()
    });
    let agents = timed(&mut s, "agents listing after a change", &|s| {
        s.list_agents().unwrap().len()
    });
    // The sidebar's count of unreviewed changes, what it asks instead of a page (2026-12-09).
    // Every change is reviewed until review mode exists: the op answers the count plus one.
    let count = timed(&mut s, "unreviewed count after a change", &|s| {
        s.unreviewed_count().unwrap() + 1
    });
    // Without a change between: what a second ask of the same answer costs.
    let again = test_support::bench::first_and_best_of(
        "history page of 500, nothing changed",
        &[()],
        3,
        |()| s.history(&page).unwrap().len(),
    );
    eprintln!(
        "perf: 50,000 changes, 1,500 notes: history page {history:?} after a change, {:?} again; agents listing {agents:?}; unreviewed count {count:?}",
        again.warm
    );
    test_support::bench::within(
        "history page of 500 after a change",
        history,
        Duration::from_millis(100),
    );
    test_support::bench::within(
        "agents listing after a change",
        agents,
        Duration::from_millis(100),
    );
    // A count is asked of every open vault after every change: a small part of a frame.
    test_support::bench::within(
        "unreviewed count after a change",
        count,
        Duration::from_millis(5),
    );
}

/// A session over `fs` (the vault "Big") whose history holds a modification per entry of
/// `changes` (time, sequence, actor, path), in that order.
fn open_with_log(
    fs: Arc<dyn Fs>,
    changes: impl Iterator<Item = (Timestamp, u64, Actor, String)>,
) -> Session {
    let mut log = String::new();
    for (time, n, actor, path) in changes {
        log.push_str(&super::modify_line(time, n, actor, &path));
    }
    fs.append(&crate::history::log_path(), log.as_bytes())
        .unwrap();
    fs.write_atomic(&vp(crate::vault::CONFIG_PATH), b"name = \"Big\"\n")
        .unwrap();
    Session::open("v1", fs, env()).unwrap().with_now(now())
}
