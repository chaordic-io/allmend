// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent scorecards through the session (R-3.2.42 to R-3.2.45, R-3.10.48): an agent's claims,
//! completions and a person's undo, counted as `stats { kind: agents }` answers them.

use std::fmt::Write as _;

use super::write_text_as;
use super::*;
use crate::history::scorecard::RateShow;
use crate::ops::Claimant;
use crate::session::api::AgentScorecard;
use crate::vault::ClaimMode;

const DAY: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

fn claude() -> Actor {
    Actor::Agent("claude".into())
}

fn as_claude() -> Claimant {
    Claimant {
        by: Some("agent:claude".to_owned()),
        instance: Some("one".to_owned()),
        mode: Some(ClaimMode::Unassigned),
    }
}

fn agents(
    s: &Session,
    actor: Option<&str>,
    project: Option<&str>,
    tag: Option<&str>,
) -> (Vec<AgentScorecard>, Option<Vec<String>>) {
    let Stats::Agents {
        agents, same_work, ..
    } = s
        .stats(&StatsRequest {
            kind: StatsKind::Agents,
            days: Some(30),
            project: project.map(str::to_owned),
            actor: actor.map(str::to_owned),
            tag: tag.map(str::to_owned),
            same_work: None,
            by: None,
            model: None,
        })
        .unwrap()
    else {
        panic!("not agents")
    };
    (agents, same_work)
}

const PLAN: &str =
    "# Plan\n- [ ] One #web @id(t-one1)\n- [ ] Two #web @id(t-two2)\n- [ ] Three @id(t-thr3)\n";

fn claim(s: &mut Session, id: &str) {
    let at = super::claims::task(s, id);
    s.claim(&at, &as_claude(), false, &claude()).unwrap();
}

/// Claude claims all three tasks of `Plan.md` and finishes the first two, a minute apart.
fn worked() -> (Session, Arc<ManualClock>) {
    let (mut s, clock, _) = super::versions::clocked();
    write_text_as(&mut s, "Plan.md", PLAN, &APP);
    for id in ["t-one1", "t-two2", "t-thr3"] {
        claim(&mut s, id);
    }
    clock.advance(jiff::SignedDuration::from_mins(42));
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    let done = text
        .replace("- [ ] One", "- [x] One")
        .replace("- [ ] Two", "- [x] Two");
    write_text_as(&mut s, "Plan.md", &done, &claude());
    (s, clock)
}

#[test]
fn r_3_2_42_an_agents_claims_and_completions_are_its_track_record() {
    let (s, _) = worked();
    let (cards, same_work) = agents(&s, None, None, None);
    assert_eq!(same_work, None, "one agent: nothing to compare");
    assert_eq!(cards.len(), 1);
    let c = &cards[0];
    assert_eq!(c.agent, "agent:claude");
    assert_eq!(
        (
            c.work.taken,
            c.work.finished,
            c.work.still_open,
            c.work.handed_back
        ),
        (3, 2, 1, 0)
    );
    assert_eq!(c.finish_rate.hits, 2);
    assert_eq!(c.finish_rate.n, 2);
    assert_eq!(c.finish_rate.show, RateShow::Few);
    let spread = c.claim_to_done.unwrap();
    assert_eq!((spread.n, spread.median_minutes), (2, 42));
    assert!(c.changes >= 4);
    // Within 14 days the undo and reopen windows are open: pending, not counted.
    assert_eq!(c.reopened.n, 0);
    assert_eq!(c.reopened_pending, 2);
    assert_eq!(c.undone.n, 0);
    assert_eq!(c.undone_pending, c.changes);
    assert_eq!((c.undone_count, c.reopened_count), (0, 0));
}

#[test]
fn r_3_2_43_an_undo_by_a_person_counts_once_settled() {
    let (mut s, clock) = worked();
    let last = s
        .vault
        .history()
        .records()
        .unwrap()
        .into_iter()
        .rev()
        .find(|r| r.actor == claude())
        .unwrap();
    s.undo(last.id.as_str(), &APP).unwrap();
    // At once, the counts say what happened; the rates wait for the 14 days.
    let (cards, _) = agents(&s, Some("claude"), None, None);
    assert_eq!((cards[0].undone_count, cards[0].reopened_count), (1, 2));
    assert_eq!((cards[0].undone.hits, cards[0].reopened.n), (0, 0));
    clock.advance(DAY * 15);
    let (cards, _) = agents(&s, Some("claude"), None, None);
    let c = &cards[0];
    assert_eq!(c.undone.hits, 1);
    assert_eq!(c.undone.n, c.changes);
    assert_eq!(c.undone_pending, 0);
    // The undo reopened both tasks: each a reopen by someone else within 14 days.
    assert_eq!((c.reopened.hits, c.reopened.n), (2, 2));
    assert_eq!(
        (c.undone_count, c.reopened_count),
        (1, 2),
        "the counts never drop"
    );
    assert_eq!(c.work.finished, 2, "finished stays finished");
    // Regression (R-3.2.43, product owner 2026-12-02): the lines the undo changed back are the
    // undo, not rework as well.
    assert_eq!((c.reworked_count, c.reworked.hits), (0, 0));
}

/// `stats { kind: agents }` over 30 days, its rows `by`.
fn request_by(by: ScoreBy) -> StatsRequest {
    StatsRequest {
        kind: StatsKind::Agents,
        days: Some(30),
        project: None,
        actor: None,
        tag: None,
        same_work: None,
        by: Some(by),
        model: None,
    }
}

/// `stats { kind: agents }` over 30 days, its rows `by` and only `model`'s work.
fn agents_by(s: &Session, by: ScoreBy, model: Option<&str>) -> Vec<AgentScorecard> {
    let Stats::Agents { agents, .. } = s
        .stats(&StatsRequest {
            model: model.map(str::to_owned),
            ..request_by(by)
        })
        .unwrap()
    else {
        panic!("not agents")
    };
    agents
}

fn stated(model: &str) -> crate::history::AgentDetails {
    crate::history::AgentDetails {
        client: Some("claude-code".into()),
        client_version: Some(if model == "opus" { "2.0" } else { "2.1" }.into()),
        model: Some(model.into()),
    }
}

#[test]
fn r_3_2_47_rows_by_agent_by_model_and_by_client() {
    // R-3.2.47, R-3.10.49
    // Claude claims three tasks stating Opus, then finishes two stating Sonnet.
    let (mut s, clock, _) = super::versions::clocked();
    write_text_as(&mut s, "Plan.md", PLAN, &APP);
    s.vault().set_agent_details(Some(stated("opus")));
    for id in ["t-one1", "t-two2", "t-thr3"] {
        claim(&mut s, id);
    }
    clock.advance(jiff::SignedDuration::from_mins(42));
    s.vault().set_agent_details(Some(stated("sonnet")));
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    write_text_as(
        &mut s,
        "Plan.md",
        &text.replace("- [ ] One", "- [x] One"),
        &claude(),
    );
    // By agent (the default): one row, naming both models.
    let rows = agents_by(&s, ScoreBy::Agent, None);
    assert_eq!(rows.len(), 1);
    let c = &rows[0];
    assert_eq!((c.model.as_deref(), c.client.as_deref()), (None, None));
    assert_eq!(c.models, ["opus", "sonnet"]);
    assert!(!c.model_unstated);
    assert_eq!((c.work.taken, c.work.finished), (3, 1));
    // By model: the takings are Opus's, which claimed them; the finishing change is Sonnet's.
    let rows = agents_by(&s, ScoreBy::Model, None);
    let models: Vec<Option<&str>> = rows.iter().map(|c| c.model.as_deref()).collect();
    assert_eq!(models, [Some("opus"), Some("sonnet")]);
    assert!(
        rows.iter()
            .all(|c| c.agent == "agent:claude" && c.client.is_none())
    );
    assert_eq!((rows[0].work.taken, rows[0].work.finished), (3, 1));
    assert_eq!((rows[1].work.taken, rows[1].changes), (0, 1));
    assert_eq!(rows[0].changes, 3);
    assert_eq!(rows[1].models, ["sonnet"]);
    // By client: the client and its version too.
    let rows = agents_by(&s, ScoreBy::Client, None);
    let clients: Vec<(Option<&str>, Option<&str>)> = rows
        .iter()
        .map(|c| (c.client.as_deref(), c.client_version.as_deref()))
        .collect();
    assert_eq!(
        clients,
        [
            (Some("claude-code"), Some("2.0")),
            (Some("claude-code"), Some("2.1"))
        ]
    );
    // Only one model's work.
    let rows = agents_by(&s, ScoreBy::Agent, Some("sonnet"));
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].work.taken, rows[0].changes), (0, 1));
    assert_eq!(rows[0].models, ["sonnet"]);
    assert!(
        agents_by(&s, ScoreBy::Agent, Some("Sonnet")).is_empty(),
        "exactly as stated"
    );
    // A change without a stated model: "model not stated".
    s.vault().set_agent_details(None);
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    write_text_as(
        &mut s,
        "Plan.md",
        &text.replace("- [ ] Two", "- [x] Two"),
        &claude(),
    );
    let rows = agents_by(&s, ScoreBy::Model, None);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].model, None);
    assert!(rows[0].model_unstated && rows[0].models.is_empty());
    let rows = agents_by(&s, ScoreBy::Agent, None);
    assert!(rows[0].model_unstated);
    assert_eq!(rows[0].models, ["opus", "sonnet"]);
    // R-3.10.49: the row's shape as the app reads it, and `by` as the request writes it.
    let row = serde_json::to_value(&agents_by(&s, ScoreBy::Client, None)[1]).unwrap();
    assert_eq!(
        (
            &row["model"],
            &row["client"],
            &row["client_version"],
            &row["models"],
            &row["model_unstated"]
        ),
        (
            &serde_json::json!("opus"),
            &serde_json::json!("claude-code"),
            &serde_json::json!("2.0"),
            &serde_json::json!(["opus"]),
            &serde_json::json!(false)
        )
    );
    let asked: StatsRequest =
        serde_json::from_value(serde_json::json!({"kind": "agents", "by": "client", "model": "m"}))
            .unwrap();
    assert_eq!(
        (asked.by, asked.model.as_deref()),
        (Some(ScoreBy::Client), Some("m"))
    );
}

#[test]
fn r_3_2_42_project_and_tag_narrow_the_tasks_and_an_unknown_agent_is_empty() {
    let (s, _) = worked();
    let (cards, _) = agents(&s, None, None, Some("#web"));
    assert_eq!(cards[0].work.taken, 2);
    let (cards, _) = agents(&s, Some("agent:nobody"), None, None);
    assert!(
        cards.is_empty(),
        "an unknown agent has no card, and no error"
    );
    let err = s
        .stats(&StatsRequest {
            kind: StatsKind::Agents,
            days: None,
            project: Some("nope".into()),
            actor: None,
            tag: None,
            same_work: None,
            by: None,
            model: None,
        })
        .unwrap_err();
    assert_eq!(err.field, Some("project"));
}

#[test]
fn r_3_2_42_a_task_closed_with_its_parent_is_not_still_open() {
    // R-3.2.41: the index's rule decides; the subtask's own checkbox stays open.
    let (mut s, _, _) = super::versions::clocked();
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n- [ ] Parent @id(t-par1)\n  - [ ] Child @id(t-chi1)\n",
        &APP,
    );
    claim(&mut s, "t-chi1");
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    write_text_as(
        &mut s,
        "Plan.md",
        &text.replace("- [ ] Parent", "- [x] Parent"),
        &APP,
    );
    let (cards, _) = agents(&s, None, None, None);
    let w = cards[0].work;
    assert_eq!((w.taken, w.closed_with_parent, w.still_open), (1, 1, 0));
}

/// A plan of 12 tasks `t-ta00` to `t-ta11`, the first 10 tagged `#web`.
fn twelve_tasks() -> Session {
    let (mut s, _, _) = super::versions::clocked();
    let mut text = String::from("# Plan\n");
    for i in 0..12 {
        let tag = if i < 10 { " #web" } else { "" };
        let _ = writeln!(text, "- [ ] Task {i}{tag} @id(t-ta{i:02})");
    }
    write_text_as(&mut s, "Plan.md", &text, &APP);
    s
}

#[test]
fn r_3_2_45_same_work_compares_only_where_each_agent_took_five() {
    let mut s = twelve_tasks();
    let codex = Claimant {
        by: Some("agent:codex".to_owned()),
        ..as_claude()
    };
    for i in 0..12 {
        let at = super::claims::task(&s, &format!("t-ta{i:02}"));
        let (who, actor) = if i % 2 == 0 {
            (as_claude(), claude())
        } else {
            (codex.clone(), Actor::Agent("codex".into()))
        };
        s.claim(&at, &who, false, &actor).unwrap();
    }
    let (cards, same_work) = agents(&s, None, None, None);
    assert_eq!(same_work, Some(vec!["#web".to_owned()]));
    for c in &cards {
        assert_eq!(c.work.taken, 5);
        let cov = c.coverage.unwrap();
        assert_eq!((cov.hits, cov.n), (5, 6));
    }
    // All work: every task, no coverage.
    let Stats::Agents {
        agents, same_work, ..
    } = s
        .stats(&StatsRequest {
            kind: StatsKind::Agents,
            days: None,
            project: None,
            actor: None,
            tag: None,
            same_work: Some(false),
            by: None,
            model: None,
        })
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(same_work, None);
    assert!(
        agents
            .iter()
            .all(|c| c.work.taken == 6 && c.coverage.is_none())
    );
}

/// `stats { kind: agents }` over `days`, all agents, with the comparison as `same_work` says.
fn agents_over(s: &Session, days: u32, same_work: Option<bool>) -> Vec<AgentScorecard> {
    let Stats::Agents { agents, .. } = s
        .stats(&StatsRequest {
            kind: StatsKind::Agents,
            days: Some(days),
            project: None,
            actor: None,
            tag: None,
            same_work,
            by: None,
            model: None,
        })
        .unwrap()
    else {
        panic!("not agents")
    };
    agents
}

#[test]
fn r_3_2_42_a_blocker_for_a_person_or_nobody_is_a_question_one_for_an_agent_is_not() {
    // R-3.2.42: a blocker the agent adds is a question when it is assigned to nobody or to no
    // agent; one assigned to an agent, or that no task has, is none. The time blocked by a
    // question is waiting on people, its completion the answer.
    let (mut s, clock, _) = super::versions::clocked();
    let plan = "# Plan\n- [ ] Work @id(t-wrk1)\n- [ ] Ask Sam @assign(sam) @id(t-sam1)\n- [ ] Nobody's @id(t-nob1)\n- [ ] Bot's @assign(agent:codex) @id(t-bot1)\n";
    write_text_as(&mut s, "Plan.md", plan, &APP);
    claim(&mut s, "t-wrk1");
    clock.advance(jiff::SignedDuration::from_mins(10));
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    let asked = text.replace(
        "Work",
        "Work @blocked-by(t-sam1) @blocked-by(t-nob1) @blocked-by(t-bot1) @blocked-by(t-gone)",
    );
    write_text_as(&mut s, "Plan.md", &asked, &claude());
    // Sam answers after 30 minutes.
    clock.advance(jiff::SignedDuration::from_mins(30));
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    write_text_as(
        &mut s,
        "Plan.md",
        &text.replace("- [ ] Ask Sam", "- [x] Ask Sam"),
        &APP,
    );
    // The agent drops the blockers and finishes 20 minutes later.
    clock.advance(jiff::SignedDuration::from_mins(20));
    let text = s.read_note(&vp("Plan.md")).unwrap().text;
    let done = text
        .replace(
            " @blocked-by(t-sam1) @blocked-by(t-nob1) @blocked-by(t-bot1) @blocked-by(t-gone)",
            "",
        )
        .replace("- [ ] Work", "- [x] Work");
    write_text_as(&mut s, "Plan.md", &done, &claude());
    let (cards, _) = agents(&s, Some("claude"), None, None);
    let c = &cards[0];
    assert_eq!(c.work.finished, 1);
    assert_eq!((c.questions, c.answered), (2, 1), "Sam's and nobody's");
    let answer = c.answer_time.unwrap();
    assert_eq!((answer.n, answer.median_minutes), (1, 30));
    // Blocked by a question from minute 10 to 60 (nobody's stayed open until it was dropped).
    assert_eq!(c.waiting_minutes, 50);
    assert_eq!(c.claim_to_done.unwrap().median_minutes, 60);
    assert_eq!(c.working_time.unwrap().median_minutes, 10);
}

/// The only agent's groups, each with its taken count and the count `of` picks.
fn groups_of(
    s: &Session,
    of: impl Fn(&crate::session::api::WorkCounts) -> u32,
) -> Vec<(String, u32, u32)> {
    let (cards, _) = agents(s, None, None, None);
    cards[0]
        .groups
        .iter()
        .map(|g| (g.group.clone(), g.counts.taken, of(&g.counts)))
        .collect()
}

#[test]
fn r_3_2_42_a_project_narrows_the_tasks_and_groups_name_projects_and_tags() {
    // R-3.2.42, R-3.10.48: `project` narrows to the project's tasks (a task without an `@id`
    // found by its note and title); `groups` lists each project and tag with its counts.
    let (mut s, _, _) = super::versions::clocked();
    let web = "---\ntype: project\nkey: web\n---\n# Web\n\n- [ ] Launch #ops @id(t-lau1)\n- [ ] Polish #ops\n";
    write_text_as(&mut s, "projects/web/index.md", web, &APP);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n- [ ] Other #ops @id(t-oth1)\n",
        &APP,
    );
    claim(&mut s, "t-lau1");
    claim(&mut s, "t-oth1");
    let text = s.read_note(&vp("projects/web/index.md")).unwrap().text;
    write_text_as(
        &mut s,
        "projects/web/index.md",
        &text.replace("- [ ] Polish", "- [x] Polish"),
        &claude(),
    );
    let (cards, _) = agents(&s, None, Some("web"), None);
    let w = cards[0].work;
    assert_eq!((w.taken, w.unclaimed, w.finished), (2, 1, 1));
    let (cards, _) = agents(&s, None, None, Some("ops"));
    assert_eq!(cards[0].work.taken, 3);
    let groups = groups_of(&s, |c| c.finished);
    assert_eq!(
        groups,
        vec![("#ops".into(), 3, 1), ("project:web".into(), 2, 1)]
    );
}

#[test]
fn r_3_2_45_a_removed_task_keeps_the_project_and_tags_it_was_last_seen_with() {
    // R-3.2.42, R-3.2.45 (assumed 2026-12-01, not confirmed; review question
    // vault-core-session#3): a task handed back because a person removed it is no longer in the
    // index, yet it still counts in its last note's project (rolled up into the parent project)
    // and under its title's tags, so a filtered finish rate keeps the failure.
    let (mut s, _, _) = super::versions::clocked();
    write_text_as(
        &mut s,
        "projects/web/index.md",
        "---\ntype: project\nkey: web\n---\n# Web\n",
        &APP,
    );
    let api = "---\ntype: project\nkey: api\n---\n# API\n\n- [ ] Launch #ops/deploy @id(t-lau1)\n- [ ] Polish #ops @id(t-pol1)\n";
    write_text_as(&mut s, "projects/web/api/index.md", api, &APP);
    claim(&mut s, "t-lau1");
    claim(&mut s, "t-pol1");
    // A person removes Launch; the agent finishes Polish.
    let text = s.read_note(&vp("projects/web/api/index.md")).unwrap().text;
    let mut kept: Vec<&str> = text.lines().filter(|l| !l.contains("Launch")).collect();
    kept.push("");
    write_text_as(&mut s, "projects/web/api/index.md", &kept.join("\n"), &APP);
    let text = s.read_note(&vp("projects/web/api/index.md")).unwrap().text;
    let polished = text.replace("- [ ] Polish", "- [x] Polish");
    write_text_as(&mut s, "projects/web/api/index.md", &polished, &claude());
    assert!(!polished.contains("Launch"));
    for (project, tag) in [
        (Some("api"), None),
        (Some("web"), None),
        (None, Some("ops")),
        (Some("api"), Some("#ops")),
    ] {
        let (cards, _) = agents(&s, None, project, tag);
        let w = cards[0].work;
        assert_eq!(
            (w.taken, w.finished, w.handed_back),
            (2, 1, 1),
            "{project:?} {tag:?}"
        );
        assert_eq!((cards[0].finish_rate.hits, cards[0].finish_rate.n), (1, 2));
    }
    let (cards, _) = agents(&s, None, Some("api"), Some("ops/deploy"));
    assert_eq!(cards[0].work.handed_back, 1);
    let groups = groups_of(&s, |c| c.handed_back);
    assert_eq!(
        groups,
        vec![
            ("#ops".into(), 1, 0),
            ("#ops/deploy".into(), 1, 1),
            ("project:api".into(), 2, 1)
        ]
    );
}

/// The agent's (taken, finished, handed back) under a filter; all zero without a card.
fn counts_in(s: &Session, project: Option<&str>, tag: Option<&str>) -> (u32, u32, u32) {
    let (cards, _) = agents(s, None, project, tag);
    cards.first().map_or((0, 0, 0), |c| {
        (c.work.taken, c.work.finished, c.work.handed_back)
    })
}

#[test]
fn r_3_2_45_a_removed_task_outside_the_project_or_tag_is_left_out() {
    // R-3.2.42, R-3.2.45 (assumed 2026-12-01, not confirmed; review question
    // vault-core-session#3): a task no longer in the vault counts only where it was last seen;
    // a project its note is not in, or a tag its title lacks, leaves it out. That holds for a
    // removed task with an `@id`, for one without (kept by note and title), and for one whose
    // note is in no project folder.
    let (mut s, _, _) = super::versions::clocked();
    write_text_as(
        &mut s,
        "projects/web/index.md",
        "---\ntype: project\nkey: web\n---\n# Web\n",
        &APP,
    );
    let api = "---\ntype: project\nkey: api\n---\n# API\n\n- [ ] Launch #ops/deploy @id(t-lau1)\n- [ ] Polish #ops\n";
    write_text_as(&mut s, "projects/web/api/index.md", api, &APP);
    let other =
        "---\ntype: project\nkey: other\n---\n# Other\n\n- [ ] Elsewhere #infra @id(t-els1)\n";
    write_text_as(&mut s, "projects/other/index.md", other, &APP);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n- [ ] Loose #ops @id(t-loo1)\n",
        &APP,
    );
    for id in ["t-lau1", "t-els1", "t-loo1"] {
        claim(&mut s, id);
    }
    // The agent finishes Polish, which has no `@id`; a person then removes Launch, Polish and
    // Loose.
    let text = s.read_note(&vp("projects/web/api/index.md")).unwrap().text;
    let polished = text.replace("- [ ] Polish", "- [x] Polish");
    write_text_as(&mut s, "projects/web/api/index.md", &polished, &claude());
    for path in ["projects/web/api/index.md", "Plan.md"] {
        let text = s.read_note(&vp(path)).unwrap().text;
        let mut kept: Vec<&str> = text
            .lines()
            .filter(|l| !["Launch", "Polish", "Loose"].iter().any(|t| l.contains(t)))
            .collect();
        kept.push("");
        write_text_as(&mut s, path, &kept.join("\n"), &APP);
    }
    for path in ["projects/web/api/index.md", "Plan.md"] {
        let text = s.read_note(&vp(path)).unwrap().text;
        assert!(
            !["Launch", "Polish", "Loose"]
                .iter()
                .any(|t| text.contains(t))
        );
    }
    for (project, tag, want) in [
        // Only Elsewhere, which is still there: nothing handed back.
        (Some("other"), None, (1, 0, 0)),
        (None, Some("infra"), (1, 0, 0)),
        (None, Some("#infra"), (1, 0, 0)),
        (Some("api"), Some("infra"), (0, 0, 0)),
        (Some("other"), Some("ops"), (0, 0, 0)),
        // Launch and Polish, not Loose (no project folder) nor Elsewhere.
        (Some("api"), None, (2, 1, 1)),
        (Some("web"), None, (2, 1, 1)),
        // Launch only: Polish (by note and title) and Loose lack `#ops/deploy`.
        (None, Some("ops/deploy"), (1, 0, 1)),
        // Launch, Polish and Loose; not Elsewhere.
        (None, Some("ops"), (3, 1, 2)),
        // Polish (by note and title) and Launch, not Loose.
        (Some("api"), Some("ops"), (2, 1, 1)),
    ] {
        assert_eq!(counts_in(&s, project, tag), want, "{project:?} {tag:?}");
    }
}

#[test]
fn r_3_10_48_weeks_add_up_to_the_finished_tasks_from_the_window_s_first_day() {
    // R-3.10.48 (regression): takings came from `days` × 24 hours back, the weeks and `from`
    // from the window's first UTC day, so a task finished on the day before was counted in
    // `finished` and in no week. The window starts at its first day's UTC midnight.
    let (mut s, clock, _) = super::versions::clocked();
    let plan =
        "# Plan\n- [ ] Early @id(t-ear1)\n- [ ] First @id(t-fir1)\n- [ ] Later @id(t-lat1)\n";
    write_text_as(&mut s, "Plan.md", plan, &APP);
    let finish = |s: &mut Session, title: &str| {
        let text = s.read_note(&vp("Plan.md")).unwrap().text;
        let done = text.replace(&format!("- [ ] {title}"), &format!("- [x] {title}"));
        write_text_as(s, "Plan.md", &done, &claude());
    };
    // NOW is 09:46 UTC: Early is taken and finished on the day before the window.
    claim(&mut s, "t-ear1");
    clock.advance(jiff::SignedDuration::from_mins(5));
    finish(&mut s, "Early");
    // First is finished on the window's first day, Later ten days on.
    clock.advance(DAY);
    claim(&mut s, "t-fir1");
    claim(&mut s, "t-lat1");
    finish(&mut s, "First");
    clock.advance(DAY * 9);
    finish(&mut s, "Later");
    // 14 days ending an hour before NOW's time of day, 14 days on: from NOW's next day.
    clock.advance(DAY * 4 - jiff::SignedDuration::from_hours(1));
    let Stats::Agents { from, agents, .. } = s
        .stats(&StatsRequest {
            kind: StatsKind::Agents,
            days: Some(14),
            project: None,
            actor: None,
            tag: None,
            same_work: None,
            by: None,
            model: None,
        })
        .unwrap()
    else {
        panic!()
    };
    let first_day = (NOW + DAY)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date();
    assert_eq!(from, first_day);
    let c = &agents[0];
    assert_eq!(c.work.finished, 2, "First and Later");
    let weeks: u32 = c.finished_per_week.iter().map(|w| w.count).sum();
    assert_eq!(weeks, c.work.finished);
    assert_eq!(c.finished_per_week[0].day, first_day);
    assert_eq!(c.finished_per_week[0].count, 1, "First, on the first day");
    assert_eq!(agents_over(&s, 14, Some(false))[0].work.taken, 2);
}

/// R-3.2.46 through the session: on the scorecards of the history `ScaleHistory` makes (kept
/// in the buckets' file, as an earlier session left them), one agent's card, `stats { kind:
/// agents, actor }` after one new record, answers in under 50 ms in a release build: the
/// buckets brought up to date without being copied or written again, one agent's tasks
/// walked. Too slow for a debug build, it runs in the gate's release run (`make scale`).
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_46_one_agent_s_card_through_the_session() {
    use std::time::Duration;

    use crate::history::buckets::{Buckets, Mark};
    use crate::history::scorecard::tests::ScaleHistory;

    let h = ScaleHistory::new();
    let last = &h.recs.last().unwrap().record;
    let b = Buckets {
        through: Some(Mark {
            id: last.id.clone(),
            time: last.time,
        }),
        // Without the versions' texts: the lines don't matter here, and that is quicker.
        scorecards: h.absorb(false),
        ..Buckets::default()
    };
    let end = last.time;
    drop(h);
    let fs = Arc::new(MemoryFs::new());
    fs.write_atomic(&vp(crate::history::BUCKETS_PATH), &b.to_bytes())
        .unwrap();
    drop(b);
    fs.write_atomic(&vp(crate::vault::CONFIG_PATH), b"name = \"Big\"\n")
        .unwrap();
    let clock = Arc::new(ManualClock::new(end + jiff::SignedDuration::from_mins(1)));
    let env = VaultEnv {
        clock: clock.clone(),
        id_gen: Box::new(SeededIdGen::new(7)),
    };
    let s = Session::open("v1", fs.clone(), env)
        .unwrap()
        .with_now(now());
    let agent = Actor::Agent("a3".into());
    let change = |n: u64| {
        let t = end + jiff::SignedDuration::from_secs(i64::try_from(n).unwrap());
        fs.append(
            &crate::history::log_path(),
            super::modify_line(t, n, agent.clone(), "notes/n3.md").as_bytes(),
        )
        .unwrap();
    };
    // The first call reads the buckets' file; each timed one follows one new record. The bound
    // is on the warm run (`test_support::bench`): a first run can wait on the machine, not the
    // code (the binary's pages read back from disk), and answers the same.
    change(1);
    let (cards, _) = agents(&s, Some("a3"), None, None);
    assert_eq!(cards.len(), 1);
    let mut record = 1;
    // The timed calls' own answer: each must count the agent's work (a card read right after a
    // new record), not only the warm-up's.
    let mut timed_taken = Vec::new();
    let t = test_support::bench::first_and_warm_of("one agent's card", &["a3"], |agent| {
        record += 1;
        change(record);
        let (cards, _) = agents(&s, Some(*agent), None, None);
        timed_taken.push(cards[0].work.taken);
        (cards.len(), cards[0].work.taken)
    });
    assert!(cards[0].work.taken > 0);
    assert_eq!(timed_taken.len(), 2, "{timed_taken:?}");
    assert!(timed_taken.iter().all(|&n| n > 0), "{timed_taken:?}");
    test_support::bench::within("a card (warm)", t.warm, Duration::from_millis(50));
}

/// What one step of [`r_3_2_47_model_and_client_rows_add_up_to_the_agent_s_row`] does, with
/// the model (`0` opus, `1` sonnet, `2` none stated) the agent states for it.
#[derive(Debug, Clone)]
enum Step {
    Claim(usize, usize),
    Finish(usize, usize),
    Note(usize),
    /// A person rewrites the agent's latest note: rework.
    Rework,
    /// A person undoes the agent's latest change.
    Undo,
    Advance(u8),
}

fn step() -> impl proptest::strategy::Strategy<Value = Step> {
    use proptest::prelude::*;
    prop_oneof![
        (0..6usize, 0..3usize).prop_map(|(t, m)| Step::Claim(t, m)),
        (0..6usize, 0..3usize).prop_map(|(t, m)| Step::Finish(t, m)),
        (0..3usize).prop_map(Step::Note),
        Just(Step::Rework),
        Just(Step::Undo),
        (0..10u8).prop_map(Step::Advance),
    ]
}

/// Every count a row adds up from its sources (R-3.2.47).
fn row_counts(c: &AgentScorecard) -> Vec<u32> {
    let w = c.work;
    vec![
        c.changes,
        c.undone.hits,
        c.undone.n,
        c.undone_pending,
        c.undone_count,
        c.reworked.hits,
        c.reworked.n,
        c.reworked_pending,
        c.reworked_count,
        c.lint.hits,
        c.lint.n,
        c.reopened.hits,
        c.reopened.n,
        c.reopened_pending,
        c.reopened_count,
        w.taken,
        w.unclaimed,
        w.finished,
        w.handed_back,
        w.released_by_others,
        w.closed_by_others,
        w.closed_with_parent,
        w.still_open,
        w.went_stale,
        w.external,
    ]
}

fn summed(rows: &[AgentScorecard]) -> Vec<u32> {
    rows.iter().map(row_counts).fold(Vec::new(), |sum, r| {
        if sum.is_empty() {
            r
        } else {
            sum.iter().zip(&r).map(|(a, b)| a + b).collect()
        }
    })
}

fn run_steps(steps: &[Step]) -> Session {
    let (mut s, clock, _) = super::versions::clocked();
    let mut plan = String::from("# Plan\n");
    for i in 0..6 {
        let _ = writeln!(plan, "- [ ] Task {i} @id(t-pp{i:02})");
    }
    write_text_as(&mut s, "Plan.md", &plan, &APP);
    let models = [Some(stated("opus")), Some(stated("sonnet")), None];
    let mut notes = 0;
    for step in steps {
        let current = s.read_note(&vp("Plan.md")).unwrap().text;
        match *step {
            Step::Claim(t, m) => {
                s.vault().set_agent_details(models[m].clone());
                let at = super::claims::task(&s, &format!("t-pp{t:02}"));
                // A task already taken or closed is refused: nothing to count.
                let _ = s.claim(&at, &as_claude(), false, &claude());
            }
            Step::Finish(t, m) => {
                s.vault().set_agent_details(models[m].clone());
                let open = format!("- [ ] Task {t} ");
                if current.contains(&open) {
                    let done = current.replace(&open, &format!("- [x] Task {t} "));
                    write_text_as(&mut s, "Plan.md", &done, &claude());
                }
            }
            Step::Note(m) => {
                s.vault().set_agent_details(models[m].clone());
                notes += 1;
                write_text_as(
                    &mut s,
                    "Plan.md",
                    &format!("{current}- note {notes}\n"),
                    &claude(),
                );
            }
            Step::Rework => {
                let latest = format!("- note {notes}\n");
                if notes > 0 && current.contains(&latest) {
                    let redone = current.replace(&latest, &format!("- note {notes} redone\n"));
                    write_text_as(&mut s, "Plan.md", &redone, &APP);
                }
            }
            Step::Undo => {
                let last = s
                    .vault
                    .history()
                    .records()
                    .unwrap()
                    .into_iter()
                    .rev()
                    .find(|r| r.actor == claude());
                if let Some(last) = last {
                    // An undo that no longer fits is refused: nothing to count.
                    let _ = s.undo(last.id.as_str(), &APP);
                }
            }
            Step::Advance(days) => clock.advance(DAY * i32::from(days)),
        }
    }
    s
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]

    #[test]
    fn r_3_2_47_model_and_client_rows_add_up_to_the_agent_s_row(
        steps in proptest::collection::vec(step(), 1..24),
    ) {
        // R-3.2.47: the rows by model and by client split the agent's row; every count, the
        // settled undo and rework windows included, adds up to it.
        // All work: the same-work comparison narrows each row's tasks to what the rows have
        // in common (R-3.2.45), so it is off here.
        let s = run_steps(&steps);
        let all_work = |by| {
            let Stats::Agents { agents, .. } = s
                .stats(&StatsRequest {
                    same_work: Some(false),
                    ..request_by(by)
                })
                .unwrap()
            else {
                panic!("not agents")
            };
            agents
        };
        let by_agent = all_work(ScoreBy::Agent);
        proptest::prop_assert!(by_agent.len() <= 1);
        let whole = summed(&by_agent);
        for by in [ScoreBy::Model, ScoreBy::Client] {
            let rows = all_work(by);
            proptest::prop_assert_eq!(&summed(&rows), &whole, "{:?}", by);
        }
    }
}

#[test]
fn r_3_2_47_same_work_compares_one_agent_s_models() {
    // R-3.2.45, R-3.2.47: rows, not agents, are compared; one agent that took five or more
    // tasks of a project under each of two models compares them by model, never by agent.
    let mut s = twelve_tasks();
    for i in 0..12 {
        let model = if i % 2 == 0 { "opus" } else { "sonnet" };
        s.vault().set_agent_details(Some(stated(model)));
        claim(&mut s, &format!("t-ta{i:02}"));
    }
    let Stats::Agents {
        agents, same_work, ..
    } = s.stats(&request_by(ScoreBy::Model)).unwrap()
    else {
        panic!("not agents")
    };
    assert_eq!(same_work, Some(vec!["#web".to_owned()]));
    assert_eq!(agents.len(), 2);
    for c in &agents {
        assert_eq!(c.work.taken, 5);
        let cov = c.coverage.unwrap();
        assert_eq!((cov.hits, cov.n), (5, 6));
    }
    let Stats::Agents {
        agents, same_work, ..
    } = s.stats(&request_by(ScoreBy::Agent)).unwrap()
    else {
        panic!("not agents")
    };
    assert_eq!(same_work, None, "one row: nothing to compare");
    assert_eq!(agents.len(), 1);
    assert!(agents[0].coverage.is_none());
}
