#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use proptest::prelude::*;

use super::*;
use crate::history::{ChangeId, ClaimAction, ClaimNote};

const CLAUDE: &str = "agent:claude";
const CODEX: &str = "agent:codex";
const SAM: &str = "user:sam";

fn at(hours: i64) -> Timestamp {
    Timestamp::constant(1_795_600_000, 0)
        .checked_add(SignedDuration::from_hours(hours))
        .unwrap()
}

fn actor(s: &str) -> Actor {
    s.parse().unwrap()
}

/// One record by `who` at `hours` on `path`, with `events` and, for a claim or release, its note;
/// with the texts of its versions where it has them.
pub(crate) struct Rec {
    pub(crate) record: ChangeRecord,
    events: Vec<TaskEvent>,
    texts: Vec<(ContentHash, String)>,
}

fn rec(seq: u64, hours: i64, who: &str, path: &str) -> Rec {
    Rec {
        record: ChangeRecord::test_write(
            at(hours),
            seq,
            actor(who),
            VaultPath::new(path).unwrap(),
            None,
            ContentHash::of(format!("{seq}").as_bytes()),
        ),
        events: Vec::new(),
        texts: Vec::new(),
    }
}

fn ev(kind: EventKind, task: &str) -> TaskEvent {
    TaskEvent {
        kind,
        task: Some(task.to_owned()),
        title: format!("Task {task}"),
        value: None,
        blocker: None,
        context: Vec::new(),
    }
}

fn blocker(kind: EventKind, task: &str, on: &str) -> TaskEvent {
    TaskEvent {
        blocker: Some(on.to_owned()),
        ..ev(kind, task)
    }
}

impl Rec {
    fn with(mut self, e: TaskEvent) -> Self {
        self.events.push(e);
        self
    }

    fn claim(mut self, task: &str, action: ClaimAction, by: &str) -> Self {
        self.record.claim = Some(Box::new(ClaimNote {
            task: TaskId::parse(task).unwrap(),
            action,
            by: Some(by.to_owned()),
            instance: None,
            assigned: false,
        }));
        let kind = match action {
            ClaimAction::Claim => EventKind::Claimed,
            ClaimAction::Release => EventKind::Released,
        };
        self.events.insert(0, ev(kind, task));
        self
    }
}

/// Adds `recs[from..]` to `s` in order, undo targets looked up among `recs`, each record's
/// versions read from its texts.
fn absorb_into(s: &mut Scorecards, recs: &[Rec], from: usize) {
    for (i, r) in recs.iter().enumerate().skip(from) {
        let undone = r.record.undoes.as_ref().and_then(|id| {
            recs[..i].iter().find(|x| &x.record.id == id).map(|x| {
                (
                    x.record.actor.clone(),
                    x.record.agent.as_deref().cloned(),
                    x.record.time,
                )
            })
        });
        s.absorb_record(
            &Absorbed {
                record: &r.record,
                events: &r.events,
                hidden: false,
                undone,
            },
            &mut |h| Ok(r.texts.iter().find(|(x, _)| x == h).map(|(_, t)| t.clone())),
        )
        .unwrap();
    }
}

/// The scorecards of `recs`, absorbed in order.
fn absorb(recs: &[Rec]) -> Scorecards {
    let mut s = Scorecards::default();
    absorb_into(&mut s, recs, 0);
    s
}

fn nobody_asks(_: &str) -> Option<bool> {
    None
}

fn never(_: &str) -> bool {
    false
}

const STALE: SignedDuration = SignedDuration::from_mins(120);

fn takings_with(
    s: &Scorecards,
    now: i64,
    asks: &dyn Fn(&str) -> Option<bool>,
    closed: &dyn Fn(&str) -> bool,
) -> Vec<Taking> {
    s.takings(
        Timestamp::MIN,
        at(now),
        STALE,
        &Lookups {
            asks,
            closed_with_parent: closed,
        },
    )
}

fn takings(s: &Scorecards, now: i64) -> Vec<Taking> {
    takings_with(s, now, &nobody_asks, &never)
}

fn only(t: &[Taking]) -> &Taking {
    assert_eq!(t.len(), 1, "{t:?}");
    &t[0]
}

#[test]
fn r_3_2_42_claim_then_release_by_a_person_is_handed_back_by_someone_else() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, SAM, "a.md").claim("t-aaaa", ClaimAction::Release, SAM),
    ]);
    let t = takings(&s, 2);
    let t = only(&t);
    assert_eq!(t.fate, Fate::HandedBack);
    assert!(t.released_by_other);
    assert_eq!(t.claim_to_done, None);
}

#[test]
fn r_3_2_42_a_release_by_the_agent_itself_is_handed_back_not_by_someone_else() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Release, CLAUDE),
    ]);
    let t = takings(&s, 2);
    assert_eq!(only(&t).fate, Fate::HandedBack);
    assert!(!only(&t).released_by_other);
}

#[test]
fn r_3_2_42_a_claim_moved_with_its_task_to_another_note_stays_one_taking() {
    // R-3.3.79: the task moves (removed from one note, added to another) and the agent
    // finishes it there: one taking, finished, with claim to done across the move.
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, SAM, "a.md").with(ev(EventKind::Removed, "t-aaaa")),
        rec(3, 1, SAM, "b.md").with(ev(EventKind::Created, "t-aaaa")),
        rec(4, 3, CLAUDE, "b.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    let t = takings(&s, 4);
    let t = only(&t);
    assert_eq!(t.fate, Fate::Finished);
    assert_eq!(t.claim_to_done, Some(SignedDuration::from_hours(3)));
    assert_eq!(s.tasks["t-aaaa"].path, "b.md");
}

#[test]
fn r_3_2_42_a_task_removed_while_held_is_handed_back() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, SAM, "a.md").with(ev(EventKind::Removed, "t-aaaa")),
    ]);
    assert_eq!(only(&takings(&s, 2)).fate, Fate::HandedBack);
}

#[test]
fn r_3_2_42_a_completion_by_someone_else_is_handed_back_closed_by_another() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, SAM, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    let t = takings(&s, 2);
    assert_eq!(only(&t).fate, Fate::HandedBack);
    assert!(only(&t).closed_by_other);
}

#[test]
fn r_3_2_42_completed_without_a_claim_is_taken_and_finished_unclaimed() {
    let s = absorb(&[rec(1, 0, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa"))]);
    let t = takings(&s, 1);
    let t = only(&t);
    assert_eq!(t.fate, Fate::Finished);
    assert!(t.unclaimed);
    assert_eq!(t.claim_to_done, None);
}

#[test]
fn r_3_2_42_a_task_without_an_id_completed_by_an_agent_is_kept_by_note_and_title() {
    let mut e = ev(EventKind::Completed, "x");
    e.task = None;
    let s = absorb(&[rec(1, 0, CLAUDE, "a.md").with(e)]);
    assert!(s.tasks.contains_key("a.md\u{1f}Task x"));
    assert!(only(&takings(&s, 1)).unclaimed);
}

#[test]
fn r_3_2_42_a_persons_task_no_agent_touched_is_not_kept() {
    let s = absorb(&[
        rec(1, 0, SAM, "a.md").with(ev(EventKind::Created, "t-aaaa")),
        rec(2, 1, SAM, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    assert!(s.tasks.is_empty());
}

#[test]
fn r_3_2_42_a_claim_still_held_is_open_or_closed_with_its_parent() {
    // R-3.2.41: a task under a closed task counts as closed, by the index's rule (the lookup).
    let s = absorb(&[rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE)]);
    assert_eq!(only(&takings(&s, 1)).fate, Fate::Open);
    let closed = |k: &str| k == "t-aaaa";
    assert_eq!(
        only(&takings_with(&s, 1, &nobody_asks, &closed)).fate,
        Fate::ClosedWithParent
    );
}

#[test]
fn r_3_2_42_went_stale_when_held_and_unchanged_for_the_stale_time() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, CLAUDE, "a.md").with(ev(EventKind::Edited, "t-aaaa")),
        rec(3, 2, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    assert!(!only(&takings(&s, 10)).went_stale);
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 3, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    assert!(only(&takings(&s, 10)).went_stale);
    // Still held, and unchanged since: stale by now.
    let s = absorb(&[rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE)]);
    assert!(!only(&takings(&s, 1)).went_stale);
    assert!(only(&takings(&s, 3)).went_stale);
}

#[test]
fn r_3_2_42_another_apps_change_while_held_is_noted() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, "external", "a.md").with(ev(EventKind::Edited, "t-aaaa")),
    ]);
    assert!(only(&takings(&s, 1)).external);
}

#[test]
fn r_3_2_42_reopened_by_another_within_14_days_settled_and_pending() {
    let recs = vec![
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
        rec(3, 24 * 3, SAM, "a.md").with(ev(EventKind::Reopened, "t-aaaa")),
    ];
    let s = absorb(&recs);
    // Pending until 14 days after the completion.
    assert_eq!(only(&takings(&s, 24 * 5)).reopened, None);
    assert_eq!(only(&takings(&s, 24 * 15)).reopened, Some(true));
    // A reopen after 14 days is not counted; nor one by the agent itself.
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
        rec(3, 24 * 15, SAM, "a.md").with(ev(EventKind::Reopened, "t-aaaa")),
        rec(4, 24 * 16, CLAUDE, "a.md").with(ev(EventKind::Reopened, "t-aaaa")),
    ]);
    assert_eq!(only(&takings(&s, 24 * 20)).reopened, Some(false));
}

/// A person's question `t-qqqq` blocking the agent's task from hour 1, answered at hour 4.
fn question_history(answer_by: &str) -> Vec<Rec> {
    vec![
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, CLAUDE, "a.md")
            .with(ev(EventKind::Created, "t-qqqq"))
            .with(blocker(EventKind::BlockerAdded, "t-aaaa", "t-qqqq")),
        rec(3, 4, answer_by, "a.md").with(ev(EventKind::Completed, "t-qqqq")),
        rec(4, 6, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]
}

#[test]
fn r_3_2_42_waiting_on_people_counts_a_persons_blocker_and_not_an_agents() {
    let s = absorb(&question_history(SAM));
    let person = |v: &str| (v == "t-qqqq").then_some(true);
    let t = takings_with(&s, 7, &person, &never);
    let t = t.iter().find(|t| t.key == "t-aaaa").unwrap();
    assert_eq!(t.claim_to_done, Some(SignedDuration::from_hours(6)));
    assert_eq!(t.waiting, SignedDuration::from_hours(3));
    assert_eq!(t.questions.len(), 1);
    assert_eq!(t.questions[0].answered, Some(at(4)));
    // The same blocker assigned to an agent: no waiting, no question.
    let agent = |v: &str| (v == "t-qqqq").then_some(false);
    let t = takings_with(&s, 7, &agent, &never);
    let t = t.iter().find(|t| t.key == "t-aaaa").unwrap();
    assert_eq!(t.waiting, SignedDuration::ZERO);
    assert_eq!(t.questions, Vec::new());
}

#[test]
fn r_3_2_42_overlapping_blockers_count_their_union_once() {
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, CLAUDE, "a.md")
            .with(blocker(EventKind::BlockerAdded, "t-aaaa", "t-qqq1"))
            .with(blocker(EventKind::BlockerAdded, "t-aaaa", "t-qqq2")),
        rec(3, 3, SAM, "a.md").with(ev(EventKind::Completed, "t-qqq1")),
        rec(4, 4, SAM, "a.md").with(blocker(EventKind::BlockerRemoved, "t-aaaa", "t-qqq2")),
        rec(5, 5, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    let person = |_: &str| Some(true);
    let t = takings_with(&s, 7, &person, &never);
    let t = t.iter().find(|t| t.key == "t-aaaa").unwrap();
    assert_eq!(t.waiting, SignedDuration::from_hours(3));
    assert_eq!(t.questions.len(), 2);
}

/// The agent finishes `t-aaaa`, which Sam's `t-bbbb` is blocked by; with an Outcome or not.
fn outcome_history(outcome: bool) -> Vec<Rec> {
    let mut done = rec(3, 2, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa"));
    if outcome {
        done = done.with(ev(EventKind::Outcome, "t-aaaa"));
    }
    vec![
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(2, 1, SAM, "b.md").with(blocker(EventKind::BlockerAdded, "t-bbbb", "t-aaaa")),
        done,
    ]
}

#[test]
fn r_3_2_42_an_outcome_given_or_missing_on_a_task_another_was_blocked_by() {
    let s = absorb(&outcome_history(true));
    let t = takings(&s, 3);
    assert_eq!(
        t.iter().find(|t| t.key == "t-aaaa").unwrap().outcome,
        Some(true)
    );
    let s = absorb(&outcome_history(false));
    let t = takings(&s, 3);
    assert_eq!(
        t.iter().find(|t| t.key == "t-aaaa").unwrap().outcome,
        Some(false)
    );
    // Blocking nothing: the Outcome isn't asked for.
    let s = absorb(&[
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        rec(3, 2, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
    ]);
    assert_eq!(only(&takings(&s, 3)).outcome, None);
}

#[test]
fn r_3_2_43_an_undo_by_another_within_14_days_counts_on_the_changes_day() {
    let first = rec(1, 0, CLAUDE, "a.md");
    let mut own = rec(2, 1, CLAUDE, "a.md");
    own.record.undoes = Some(first.record.id.clone());
    let mut late = rec(3, 24 * 15, SAM, "a.md");
    late.record.undoes = Some(first.record.id.clone());
    let s = absorb(&[first, own, late]);
    let day = utc_day(at(0));
    // Neither the agent's own undo nor one after 15 days counts.
    assert_eq!(s.days[&day]["claude"].undone, 0);
    let first = rec(1, 0, CLAUDE, "a.md");
    let mut by_sam = rec(2, 24 * 13, SAM, "a.md");
    by_sam.record.undoes = Some(first.record.id.clone());
    let s = absorb(&[first, by_sam]);
    assert_eq!(s.days[&day]["claude"].undone, 1);
    assert_eq!(s.days[&day]["claude"].changes, 1);
}

/// An agent's client, version and stated `model` (R-3.3.111).
fn details(model: &str) -> AgentDetails {
    AgentDetails {
        client: Some("claude-code".into()),
        client_version: Some("2.1.3".into()),
        model: Some(model.into()),
    }
}

/// `r`, stated with `model`.
fn stated(mut r: Rec, model: &str) -> Rec {
    r.record.agent = Some(Box::new(details(model)));
    r
}

/// `r` writing `text` after `before`'s version, both readable.
fn writing(mut r: Rec, before: Option<&Rec>, text: &str) -> Rec {
    let after = ContentHash::of(text.as_bytes());
    r.record.before = before.and_then(|b| b.record.after);
    r.record.op = crate::history::ChangeOp::between(r.record.before.as_ref(), Some(&after));
    r.record.after = Some(after);
    if let Some(b) = before {
        r.texts.extend(
            b.texts
                .iter()
                .filter(|(h, _)| Some(*h) == b.record.after)
                .cloned(),
        );
    }
    r.texts.push((after, text.to_owned()));
    r
}

#[test]
fn r_3_2_43_an_undo_s_removed_lines_are_undone_not_reworked() {
    // Regression (product owner, 2026-12-02: "your recommendation"): an undo by someone else
    // counted as undone and, through the lines it took away, as reworked too.
    let added = writing(rec(1, 0, CLAUDE, "a.md"), None, "# A\n\none\ntwo\n");
    let mut undo = writing(rec(2, 1, SAM, "a.md"), Some(&added), "# A\n");
    undo.record.undoes = Some(added.record.id.clone());
    let s = absorb(&[added, undo]);
    let d = &s.days[&utc_day(at(0))]["claude"];
    assert_eq!(d.lines_added, 3);
    assert_eq!(d.undone, 1);
    assert_eq!(d.lines_reworked, 0, "an undo is no rework");
    // The lines the undo took away no longer wait; the one it kept still does.
    let left: u32 = s.pending["a.md"]
        .iter()
        .flat_map(|e| e.lines.values())
        .sum();
    assert_eq!(left, 1);
    // The same edit without `undoes` is rework.
    let added = writing(rec(1, 0, CLAUDE, "a.md"), None, "# A\n\none\ntwo\n");
    let edit = writing(rec(2, 1, SAM, "a.md"), Some(&added), "# A\n");
    let s = absorb(&[added, edit]);
    assert_eq!(s.days[&utc_day(at(0))]["claude"].lines_reworked, 2);
}

#[test]
fn r_3_2_47_counts_are_kept_per_model_and_rework_and_undo_count_against_the_model_that_wrote() {
    let day = utc_day(at(0));
    let opus = stated(writing(rec(1, 0, CLAUDE, "a.md"), None, "one\n"), "opus");
    let sonnet = stated(
        writing(rec(2, 1, CLAUDE, "a.md"), Some(&opus), "one\ntwo\n"),
        "sonnet",
    );
    let plain = writing(rec(3, 2, CLAUDE, "b.md"), None, "x\n");
    // Sam changes the line Sonnet added, and undoes Claude's change of b.md.
    let edit = writing(rec(4, 3, SAM, "a.md"), Some(&sonnet), "one\nTWO\n");
    let mut undo = writing(rec(5, 4, SAM, "b.md"), Some(&plain), "");
    undo.record.undoes = Some(plain.record.id.clone());
    let s = absorb(&[opus, sonnet, plain, edit, undo]);
    let opus_key = card_key("claude", Some(&details("opus")));
    let sonnet_key = card_key("claude", Some(&details("sonnet")));
    let days = &s.days[&day];
    assert_eq!(days[&opus_key].changes, 1);
    assert_eq!(days[&opus_key].lines_reworked, 0);
    assert_eq!(days[&sonnet_key].lines_added, 1);
    assert_eq!(days[&sonnet_key].lines_reworked, 1);
    // A change without details keeps the agent's plain key, as before models were recorded.
    assert_eq!(days["claude"].changes, 1);
    assert_eq!(days["claude"].undone, 1);
    // The same agent under another model is no other actor: Sonnet's edit of Opus's line
    // reworks nothing.
    let opus = stated(writing(rec(1, 0, CLAUDE, "a.md"), None, "one\n"), "opus");
    let sonnet = stated(
        writing(rec(2, 1, CLAUDE, "a.md"), Some(&opus), "ONE\n"),
        "sonnet",
    );
    let s = absorb(&[opus, sonnet]);
    assert_eq!(s.days[&day][&opus_key].lines_reworked, 0);
    // Keys read back.
    assert_eq!(split_card_key(&opus_key), ("claude", Some(details("opus"))));
    assert_eq!(split_card_key("claude"), ("claude", None));
    let only_model = AgentDetails {
        model: Some("m".into()),
        ..AgentDetails::default()
    };
    assert_eq!(
        split_card_key(&card_key("claude", Some(&only_model))),
        ("claude", Some(only_model))
    );
    assert_eq!(card_key("claude", Some(&AgentDetails::default())), "claude");
}

#[test]
fn r_3_2_47_a_taking_is_the_model_s_that_claimed_it() {
    // Assumed 2026-12-02, not confirmed (agent-models §Q3 (a)).
    let claim = stated(
        rec(1, 0, CLAUDE, "a.md").claim("t-aaaa", ClaimAction::Claim, CLAUDE),
        "opus",
    );
    let done = stated(
        rec(2, 1, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
        "sonnet",
    );
    // A person's claim for the agent says nothing about its model.
    let for_codex = stated(
        rec(3, 2, SAM, "b.md").claim("t-bbbb", ClaimAction::Claim, CODEX),
        "ignored",
    );
    let s = absorb(&[claim, done, for_codex]);
    let t = takings(&s, 3);
    let claude = t.iter().find(|x| x.agent == "claude").unwrap();
    assert_eq!(claude.details, Some(details("opus")));
    assert_eq!(claude.fate, Fate::Finished);
    let codex = t.iter().find(|x| x.agent == "codex").unwrap();
    assert_eq!(codex.details, None);
    // Unclaimed: the completion's model.
    let done = stated(
        rec(1, 0, CLAUDE, "a.md").with(ev(EventKind::Completed, "t-aaaa")),
        "sonnet",
    );
    let s = absorb(&[done]);
    assert_eq!(only(&takings(&s, 3)).details, Some(details("sonnet")));
}

/// Absorbs `steps` of (seq, hours, actor, path, text after), each the next version of its
/// path, with the texts readable.
fn absorb_texts(steps: &[(u64, i64, &str, &str, &str)]) -> Scorecards {
    let mut s = Scorecards::default();
    let mut texts: HashMap<ContentHash, String> = HashMap::new();
    let mut last: HashMap<&str, ContentHash> = HashMap::new();
    for (seq, hours, who, path, text) in steps {
        let after = ContentHash::of(text.as_bytes());
        texts.insert(after, (*text).to_owned());
        let r = ChangeRecord::test_write(
            at(*hours),
            *seq,
            actor(who),
            VaultPath::new(path).unwrap(),
            last.get(path).copied(),
            after,
        );
        last.insert(path, after);
        s.absorb_record(
            &Absorbed {
                record: &r,
                events: &[],
                hidden: false,
                undone: None,
            },
            &mut |h| Ok(texts.get(h).cloned()),
        )
        .unwrap();
    }
    s
}

#[test]
fn r_3_2_43_lines_another_actor_changes_within_7_days_are_reworked() {
    let s = absorb_texts(&[
        (1, 0, CLAUDE, "a.md", "# A\n\none\ntwo\nthree\n"),
        // The agent's own later edit of its line is no rework.
        (2, 1, CLAUDE, "a.md", "# A\n\none\ntwo\nthree!\n"),
        // Sam changes one of its lines and removes another.
        (3, 2, SAM, "a.md", "# A\n\nONE\nthree!\n"),
        // After 7 days a change is no rework.
        (4, 24 * 8, SAM, "a.md", "# A\n"),
    ]);
    let d = &s.days[&utc_day(at(0))]["claude"];
    assert_eq!(d.lines_added, 5);
    assert_eq!(d.lines_reworked, 2);
    assert!(s.pending.is_empty());
}

#[test]
fn r_3_2_43_rework_follows_a_rename() {
    let mut s = absorb_texts(&[(1, 0, CLAUDE, "a.md", "line\n")]);
    let mut r = ChangeRecord::test_write(
        at(1),
        2,
        actor(SAM),
        VaultPath::new("b.md").unwrap(),
        Some(ContentHash::of(b"line\n")),
        ContentHash::of(b"other\n"),
    );
    r.from = Some(VaultPath::new("a.md").unwrap());
    s.absorb_record(
        &Absorbed {
            record: &r,
            events: &[],
            hidden: false,
            undone: None,
        },
        &mut |h| {
            Ok(Some(if *h == ContentHash::of(b"line\n") {
                "line\n".to_owned()
            } else {
                "other\n".to_owned()
            }))
        },
    )
    .unwrap();
    assert_eq!(s.days[&utc_day(at(0))]["claude"].lines_reworked, 1);
}

#[test]
fn r_3_2_43_lint_introduced_counts_new_note_codes_and_not_fixed_ones() {
    let s = absorb_texts(&[
        (1, 0, CLAUDE, "a.md", "- [ ] Fine\n"),
        (2, 1, CLAUDE, "a.md", "- [ ] Broken @due(2026-13-45)\n"),
        (3, 2, CLAUDE, "a.md", "- [ ] Fixed @due(2026-12-01)\n"),
    ]);
    let d = &s.days[&utc_day(at(0))]["claude"];
    assert_eq!(d.note_changes, 3);
    assert_eq!(d.lint_introduced, 1);
    assert_eq!(d.lint_codes.get("invalid-date"), Some(&1));
}

#[test]
fn r_3_2_43_note_lint_codes_leave_out_codes_that_need_other_notes() {
    let codes = note_lint_codes(
        &VaultPath::new("a.md").unwrap(),
        "See [[Nowhere]].\n- [ ] x @blocked-by(t-zzzz)\n",
    );
    assert!(codes.is_empty(), "{codes:?}");
}

#[test]
fn r_3_2_43_a_day_settles_when_its_window_has_passed() {
    let day = jiff::civil::date(2026, 11, 1);
    let end: Timestamp = "2026-11-02T00:00:00Z".parse().unwrap();
    assert!(!day_settled(day, end, 14));
    let later = end
        .checked_add(SignedDuration::from_hours(24 * 14))
        .unwrap();
    assert!(day_settled(day, later, 14));
    assert!(!day_settled(
        day,
        later.checked_sub(SignedDuration::from_secs(1)).unwrap(),
        14
    ));
}

#[test]
fn r_3_2_44_wilson_interval_matches_published_values() {
    // Brown, Cai and DasGupta (2001): 19 of 22 gives about 0.666 to 0.953 (the proposal's "86%,
    // likely 67–95%"); 0 of 10 gives 0 to about 0.278.
    let (low, high) = wilson(19, 22);
    assert!((low - 0.666).abs() < 0.002, "{low}");
    assert!((high - 0.953).abs() < 0.002, "{high}");
    let (low, high) = wilson(0, 10);
    assert!(low.abs() < f64::EPSILON);
    assert!((high - 0.2775).abs() < 0.001, "{high}");
}

#[test]
fn r_3_2_44_rates_show_counts_only_under_5_cases_and_a_range_under_30() {
    assert_eq!(Rate::of(0, 0).show, RateShow::Few);
    assert_eq!(Rate::of(0, 0).rate, None);
    assert_eq!(Rate::of(3, 4).show, RateShow::Few);
    assert_eq!(Rate::of(3, 5).show, RateShow::Range);
    assert_eq!(Rate::of(29, 29).show, RateShow::Range);
    assert_eq!(Rate::of(10, 30).show, RateShow::Rate);
    assert_eq!((MIN_CASES, RANGE_BELOW, SAME_WORK_MIN), (5, 30, 5));
    assert_eq!((UNDO_DAYS, REOPEN_DAYS, REWORK_DAYS), (14, 14, 7));
}

#[test]
fn r_3_2_44_spread_is_nearest_rank() {
    let mins = |m: &[i64]| m.iter().map(|m| SignedDuration::from_mins(*m)).collect();
    let s = Spread::of(mins(&[50, 10, 40, 30, 20])).unwrap();
    assert_eq!((s.n, s.median_minutes, s.p80_minutes), (5, 30, 40));
    let s = Spread::of(mins(&[7])).unwrap();
    assert_eq!((s.median_minutes, s.p80_minutes), (7, 7));
    assert_eq!(Spread::of(Vec::new()), None);
}

/// A small deterministic generator for the coverage check (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let x = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d);
        #[allow(clippy::cast_precision_loss)] // 53 bits of a u64 make a uniform in [0, 1)
        let u = (x >> 11) as f64 / (1u64 << 53) as f64;
        u
    }
}

#[test]
fn r_3_2_44_the_interval_covers_the_true_rate_at_about_95_percent() {
    // A statistical test with a fixed seed: over 2,000 draws of n = 20 at p = 0.3, the Wilson
    // interval contains p in about 95% of them (it is known to stay near the nominal level).
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (n, p, draws) = (20u32, 0.3f64, 2_000u32);
    let mut covered = 0u32;
    for _ in 0..draws {
        let hits = (0..n).filter(|_| rng.next() < p).count();
        let (low, high) = wilson(u32::try_from(hits).unwrap(), n);
        if low <= p && p <= high {
            covered += 1;
        }
    }
    let share = f64::from(covered) / f64::from(draws);
    assert!((0.92..=0.98).contains(&share), "{share}");
}

proptest! {
    /// R-3.2.44: every rate lies within its interval, and the bounds within 0 and 1.
    #[test]
    fn r_3_2_44_every_rate_lies_within_its_interval(n in 1u32..2_000, hits in 0u32..2_000) {
        let r = Rate::of(hits, n);
        let (rate, low, high) = (r.rate.unwrap(), r.low.unwrap(), r.high.unwrap());
        prop_assert!(0.0 <= low && low <= rate && rate <= high && high <= 1.0, "{low} {rate} {high}");
        prop_assert!(r.hits <= r.n);
    }
}

/// One random step: who, how many hours later, which task, what, and the note's text after it
/// (which of [`POOL`]'s lines it has), in which note.
type Step = (u8, i64, u8, u8, bool, u8, u8);

fn arb_history() -> impl Strategy<Value = Vec<Step>> {
    prop::collection::vec(
        (
            0u8..4,
            0i64..30,
            0u8..4,
            0u8..10,
            any::<bool>(),
            any::<u8>(),
            0u8..2,
        ),
        0..50,
    )
}

const TASKS: [&str; 4] = ["t-aaaa", "t-bbbb", "t-cccc", "t-dddd"];
const WHO: [&str; 4] = [CLAUDE, CODEX, SAM, "external"];
const NOTES: [&str; 2] = ["a.md", "b.md"];
/// The lines a note's text is made of (one with a lint code, R-3.2.43).
const POOL: [&str; 8] = [
    "# Note",
    "one",
    "two",
    "three",
    "- [ ] Broken @due(2026-13-45)",
    "four",
    "one",
    "  ",
];

/// The text of [`POOL`]'s lines `mask` picks.
fn text_of(mask: u8) -> String {
    POOL.iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .fold(String::new(), |mut text, (_, l)| {
            text.push_str(l);
            text.push('\n');
            text
        })
}

fn build(steps: &[Step]) -> Vec<Rec> {
    let mut out = Vec::new();
    let mut hours = 0;
    // Each note's text as last written.
    let mut now: HashMap<&str, (ContentHash, String)> = HashMap::new();
    for (i, (who, step, task, what, flag, mask, note)) in steps.iter().enumerate() {
        hours += step;
        let who = WHO[usize::from(*who)];
        let task = TASKS[usize::from(*task)];
        let path = NOTES[usize::from(*note)];
        let mut r = rec(i as u64, hours, who, path);
        // A rename moves the other note here.
        let from = (*what == 9).then(|| NOTES[1 - usize::from(*note)]);
        let before = now.remove(from.unwrap_or(path));
        let text = text_of(*mask);
        let after = ContentHash::of(text.as_bytes());
        r.record.from = from.map(|f| VaultPath::new(f).unwrap());
        r.record.before = before.as_ref().map(|(h, _)| *h);
        r.record.after = Some(after);
        r.texts.extend(before);
        r.texts.push((after, text.clone()));
        now.insert(path, (after, text));
        // R-3.2.47: an agent's record states one of two models, or none.
        if who.starts_with("agent:") && mask % 3 != 0 {
            r.record.agent = Some(Box::new(details(
                ["model-a", "model-b"][usize::from(mask % 3 - 1)],
            )));
        }
        let r = match what {
            0 => r.claim(task, ClaimAction::Claim, who),
            1 => r.claim(task, ClaimAction::Release, who),
            2 => r.with(ev(EventKind::Completed, task)),
            3 => r.with(ev(EventKind::Reopened, task)),
            4 => r.with(ev(EventKind::Cancelled, task)),
            5 => r.with(ev(EventKind::Edited, task)),
            6 => r.with(blocker(EventKind::BlockerAdded, task, TASKS[(i + 1) % 4])),
            7 => r.with(ev(
                if *flag {
                    EventKind::Removed
                } else {
                    EventKind::Outcome
                },
                task,
            )),
            8 => {
                let mut r = r;
                r.record.undoes = out.last().map(|x: &Rec| x.record.id.clone());
                r
            }
            _ => r,
        };
        out.push(r);
    }
    out
}

proptest! {
    /// R-3.2.42: absorbing in any number of steps gives what one absorb gives (the table is a
    /// function of the records), and each agent takes each task at most once, with one fate.
    #[test]
    fn r_3_2_42_lifecycles_absorbed_in_steps_equal_one_absorb(
        steps in arb_history(),
        cut in 0usize..50,
    ) {
        let recs = build(&steps);
        let whole = absorb(&recs);
        let cut = cut.min(recs.len());
        // Absorbing a prefix and then the rest, through the bytes kept in between.
        let mut part = absorb(&recs[..cut]);
        let bytes = serde_json::to_vec(&part).unwrap();
        part = serde_json::from_slice(&bytes).unwrap();
        absorb_into(&mut part, &recs, cut);
        prop_assert_eq!(&part, &whole);
        let now = 2_000;
        let t = takings(&whole, now);
        let mut seen = std::collections::BTreeSet::new();
        for x in &t {
            prop_assert!(seen.insert((x.agent.clone(), x.key.clone())), "taken twice: {x:?}");
            prop_assert!(x.waiting >= SignedDuration::ZERO);
            prop_assert_eq!(x.finished.is_some(), x.fate == Fate::Finished);
            if let Some(c) = x.claim_to_done {
                prop_assert!(c >= SignedDuration::ZERO);
                prop_assert!(x.waiting <= c);
            }
        }
    }

    /// R-3.2.47: the models only split an agent's numbers: added up per agent they are the
    /// numbers of the same history with no model stated, and so are its takings.
    #[test]
    fn r_3_2_47_models_split_an_agent_s_numbers_and_change_none(steps in arb_history()) {
        let recs = build(&steps);
        let with = absorb(&recs);
        let mut plain = build(&steps);
        for r in &mut plain {
            r.record.agent = None;
        }
        let without = absorb(&plain);
        let per_agent = |s: &Scorecards| -> BTreeMap<(Date, String), AgentDay> {
            let mut out: BTreeMap<(Date, String), AgentDay> = BTreeMap::new();
            for (day, agents) in &s.days {
                for (key, counts) in agents {
                    out.entry((*day, split_card_key(key).0.to_owned())).or_default().add(counts);
                }
            }
            out
        };
        prop_assert_eq!(per_agent(&with), per_agent(&without));
        let strip = |t: Vec<Taking>| -> Vec<Taking> {
            t.into_iter().map(|mut x| { x.details = None; x }).collect()
        };
        prop_assert_eq!(strip(takings(&with, 2_000)), takings(&without, 2_000));
    }

    /// R-3.2.43: a settled day's counts never change as later records come in (a number never
    /// drops, or rises, just because time passed).
    #[test]
    fn r_3_2_43_settled_days_never_change(steps in arb_history(), more in arb_history()) {
        let recs = build(&steps);
        let s = absorb(&recs);
        let last = recs.last().map_or(at(0), |r| r.record.time);
        let now = last.checked_add(SignedDuration::from_hours(1)).unwrap();
        let mut all = build(&steps);
        let base = (now.as_second() - at(0).as_second()) / 3600 + 1;
        // The extension's ids are new; its undos are remapped to them.
        let mut ids: HashMap<ChangeId, ChangeId> = HashMap::new();
        for (i, mut r) in build(&more).into_iter().enumerate() {
            let t = at(base).checked_add(r.record.time.duration_since(at(0))).unwrap();
            r.record.time = t;
            let id = ChangeId::new(t, 10_000 + i as u64);
            ids.insert(std::mem::replace(&mut r.record.id, id.clone()), id);
            r.record.undoes = r.record.undoes.as_ref().and_then(|u| ids.get(u).cloned());
            all.push(r);
        }
        let later = absorb(&all);
        for settle in [UNDO_DAYS, REWORK_DAYS] {
            let before = s.agent_days(Date::MIN, Date::MAX, now, settle);
            let after = later.agent_days(Date::MIN, Date::MAX, now, settle);
            for (agent, (_, settled)) in before {
                prop_assert_eq!(&after[agent].1, &settled);
            }
        }
    }
}

/// The history R-3.2.46 sizes the scorecards for: 1,000,000 records by 20 agents over a year
/// (100,000 tasks in 5,000 notes, each claimed, changed eight times and finished or released),
/// ending at the returned time. Each record writes the next version of its note, a 30-line
/// note with one line changed; `scale_text` reads those versions.
pub(crate) struct ScaleHistory {
    pub(crate) recs: Vec<Rec>,
    /// Per version hash, its note and version number.
    versions: HashMap<ContentHash, (usize, u64)>,
}

/// The agents of [`ScaleHistory`].
pub(crate) const SCALE_AGENTS: usize = 20;

impl ScaleHistory {
    pub(crate) fn new() -> Self {
        const TASKS: usize = 100_000;
        const NOTES: usize = 5_000;
        let mut recs: Vec<Rec> = Vec::with_capacity(TASKS * 10);
        let mut versions = HashMap::with_capacity(TASKS * 10);
        let mut latest: Vec<Option<(ContentHash, u64)>> = vec![None; NOTES];
        let mut seq = 0u64;
        let step = 365 * 24 * 3600 / i64::try_from(TASKS).unwrap();
        for i in 0..TASKS {
            let id = format!("t-{i:06x}");
            let note = i % NOTES;
            let path = format!("notes/n{note}.md");
            let agent = format!("agent:a{}", i % SCALE_AGENTS);
            let base = i64::try_from(i).unwrap() * step;
            let mut at_s = |k: i64, who: &str| {
                seq += 1;
                let v = latest[note].map_or(0, |(_, v)| v + 1);
                let after = ContentHash::of(format!("{note}:{v}").as_bytes());
                versions.insert(after, (note, v));
                let t = Timestamp::constant(1_795_600_000 + base + k * 60, 0);
                let record = ChangeRecord::test_write(
                    t,
                    seq,
                    actor(who),
                    VaultPath::new(&path).unwrap(),
                    latest[note].map(|(h, _)| h),
                    after,
                );
                latest[note] = Some((after, v));
                Rec {
                    record,
                    events: Vec::new(),
                    texts: Vec::new(),
                }
            };
            recs.push(at_s(0, &agent).claim(&id, ClaimAction::Claim, &agent));
            for k in 1..9 {
                recs.push(at_s(k, &agent).with(ev(EventKind::Edited, &id)));
            }
            recs.push(if i % 7 == 0 {
                at_s(9, &agent).claim(&id, ClaimAction::Release, &agent)
            } else {
                at_s(9, &agent).with(ev(EventKind::Completed, &id))
            });
        }
        Self { recs, versions }
    }

    /// The text of a version: a 30-line note (a third of its lines tasks, the rest text with a
    /// link), its version's line a task done.
    pub(crate) fn text(&self, hash: &ContentHash) -> Option<String> {
        use std::fmt::Write as _;
        let (note, v) = *self.versions.get(hash)?;
        let mut text = format!("# Note {note}\n\n");
        for j in 0..30u64 {
            if j == v % 30 {
                let _ = writeln!(text, "- [x] Step {v} of note {note} @done(2026-11-01)");
            } else if j % 3 == 0 {
                let _ = writeln!(text, "- [ ] Line {j} of note {note} #work @due(2026-12-01)");
            } else {
                let _ = writeln!(
                    text,
                    "Line {j} of note {note}: what was found, and [[Note {j}]]."
                );
            }
        }
        Some(text)
    }

    /// The scorecards of the whole history, absorbed with the versions' texts when `texts`.
    pub(crate) fn absorb(&self, texts: bool) -> Scorecards {
        let mut s = Scorecards::default();
        for r in &self.recs {
            s.absorb_record(
                &Absorbed {
                    record: &r.record,
                    events: &r.events,
                    hidden: false,
                    undone: None,
                },
                &mut |h| Ok(if texts { self.text(h) } else { None }),
            )
            .unwrap();
        }
        s
    }
}

/// R-3.2.46: the scorecards' side of the history [`ScaleHistory`] makes, in a release build:
/// absorbing it all with its versions' texts (the cold rebuild's share beyond the activity
/// cache, R-3.3.96: the lines and lint of every agent change) under 60 s, one agent's takings
/// over 30 days under 50 ms, every agent's over 90 days under 300 ms.
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_46_scorecards_of_a_million_records() {
    use std::time::{Duration, Instant};
    let h = ScaleHistory::new();
    assert_eq!(h.recs.len(), 1_000_000);
    let started = Instant::now();
    let s = h.absorb(true);
    let absorbed = started.elapsed();
    assert!(
        s.days
            .values()
            .any(|d| d.values().any(|a| a.lines_added > 0))
    );
    let now = h.recs.last().unwrap().record.time;
    let look = Lookups {
        asks: &nobody_asks,
        closed_with_parent: &never,
    };
    let window = |d: i64| now.checked_sub(SignedDuration::from_hours(24 * d)).unwrap();
    // The bounds are on the warm runs (`test_support::bench`): a first run can wait on the
    // machine, not the code (the binary's pages read back from disk), and answers the same.
    let mut one: Vec<Taking> = Vec::new();
    let card = test_support::bench::first_and_warm_of("one agent 30 d", &["a3"], |agent| {
        one = s.takings_of(Some(*agent), window(30), now, STALE, &look);
        one.len()
    });
    let mut all = 0;
    let table = test_support::bench::first_and_warm_of("all 90 d", &[90], |days| {
        all = s.takings(window(*days), now, STALE, &look).len();
        all
    });
    eprintln!("absorb {absorbed:?}, one agent 30 d {card:?}, all 90 d {table:?}");
    assert!(!one.is_empty() && all > one.len());
    assert!(
        absorbed < Duration::from_secs(60),
        "absorb took {absorbed:?}"
    );
    assert!(
        card.warm < Duration::from_millis(50),
        "a card took {card:?}"
    );
    assert!(
        table.warm < Duration::from_millis(300),
        "the table took {table:?}"
    );
}

#[test]
fn r_3_2_43_added_lines_past_their_7_days_are_dropped_whichever_note_changes() {
    // R-3.2.43 (regression): an agent's added lines were dropped only when their own note
    // changed again, so a note nobody touched again kept them in the buckets for good.
    let s = absorb_texts(&[
        (1, 0, CLAUDE, "a.md", "one\ntwo\n"),
        (2, 1, CLAUDE, "c.md", "three\n"),
    ]);
    assert_eq!(s.pending.len(), 2);
    let s = absorb_texts(&[
        (1, 0, CLAUDE, "a.md", "one\ntwo\n"),
        (2, 1, CLAUDE, "c.md", "three\n"),
        (3, 24 * 8, SAM, "b.md", "other\n"),
    ]);
    assert!(s.pending.is_empty(), "{:?}", s.pending);
    assert_eq!(s.days[&utc_day(at(0))]["claude"].lines_added, 3);
}
