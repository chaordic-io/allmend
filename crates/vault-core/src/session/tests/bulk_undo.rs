// SPDX-License-Identifier: AGPL-3.0-or-later
//! Undoing an actor's changes since a time (R-3.10.42): docs/proposals/version-history.md
//! step 3, §Q-a 4 (a) and 6 (a).

use proptest::prelude::*;

use super::versions::{MIN, claude, clocked, rev, text};
use super::*;
use crate::history::ChangeFilter;
use crate::session::ApiError;

fn since(s: &Session) -> String {
    s.vault.clock().now().to_string()
}

fn by(actor: &Actor, since: &str) -> UndoSince {
    UndoSince {
        since: since.to_owned(),
        actor: Some(actor.clone()),
        ..UndoSince::default()
    }
}

fn record_count(s: &Session) -> usize {
    s.vault.history().records().unwrap().len()
}

fn reasons(r: &BulkUndo) -> Vec<(String, SkipReason)> {
    r.skipped
        .iter()
        .map(|k| (k.path.to_string(), k.reason))
        .collect()
}

/// The undos' own changes of a bulk undo: what "Undo" of it takes back.
fn undo_ids(r: &BulkUndo) -> Vec<String> {
    r.undone
        .iter()
        .filter_map(|u| u.undo.as_ref().map(ToString::to_string))
        .collect()
}

fn user() -> Actor {
    Actor::User("ana".into())
}

/// Plan.md, Notes.md and Ideas.md by the user, at 10:00.
fn three_notes(s: &mut Session) {
    write_text_as(s, "Plan.md", "# Plan\n\nOne\nTwo\nThree\n", &user());
    write_text_as(s, "Notes.md", "# Notes\n\nAlpha\nBeta\n", &user());
    write_text_as(s, "Ideas.md", "# Ideas\n\nFirst\n", &user());
}

#[test]
fn r_3_10_42_undoes_an_agents_changes_keeps_later_edits_and_reports_the_rest() {
    // Proposal §5 "Bulk undo": three files, an agent's edits, and the user's later edits: the
    // agent's edits are undone, the user's edit stays, and an unclean file is reported, not
    // written (§Q-a 4 (a)).
    let (mut s, clock, _) = clocked();
    three_notes(&mut s);
    clock.advance(MIN);
    let t0 = since(&s);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\nOne\nTwo (agent)\nThree\n",
        &claude(),
    );
    write_text_as(
        &mut s,
        "Notes.md",
        "# Notes\n\nAlpha\nBeta (agent)\n",
        &claude(),
    );
    write_text_as(
        &mut s,
        "Ideas.md",
        "# Ideas\n\nFirst\nSecond (agent)\n",
        &claude(),
    );
    clock.advance(MIN);
    // The user's later edits: Plan.md elsewhere (clean), Notes.md on the agent's line (not).
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\nOne\nTwo (agent)\nThree\nFour (ana)\n",
        &user(),
    );
    write_text_as(
        &mut s,
        "Notes.md",
        "# Notes\n\nAlpha\nBeta (agent, ana)\n",
        &user(),
    );
    let notes_before = text(&s, "Notes.md");

    // The dry run says what will happen and writes nothing.
    let count = record_count(&s);
    let dry = s.undo_since(&by(&claude(), &t0), &APP, true).unwrap();
    assert!(dry.dry_run);
    assert_eq!(record_count(&s), count, "a dry run writes nothing");
    assert_eq!(dry.undone.len(), 2);
    assert!(dry.undone.iter().all(|u| u.undo.is_none()));
    assert_eq!(
        reasons(&dry),
        vec![("Notes.md".to_owned(), SkipReason::MovedOn)]
    );

    let run = s
        .undo_since(
            &UndoSince {
                until: Some(dry.until.clone()),
                ..by(&claude(), &t0)
            },
            &APP,
            false,
        )
        .unwrap();
    assert!(!run.dry_run);
    // Newest first, the same as the dry run said.
    let ids = |r: &BulkUndo| {
        r.undone
            .iter()
            .map(|u| u.change.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&run), ids(&dry));
    assert_eq!(
        run.undone
            .iter()
            .map(|u| u.path.as_str())
            .collect::<Vec<_>>(),
        ["Ideas.md", "Plan.md"]
    );
    assert_eq!(reasons(&run), reasons(&dry));
    assert!(
        run.undone
            .iter()
            .find(|u| u.path.as_str() == "Plan.md")
            .unwrap()
            .merged
    );
    assert_eq!(
        text(&s, "Plan.md"),
        "# Plan\n\nOne\nTwo\nThree\nFour (ana)\n"
    );
    assert_eq!(text(&s, "Ideas.md"), "# Ideas\n\nFirst\n");
    assert_eq!(
        text(&s, "Notes.md"),
        notes_before,
        "the unclean file is left as it is"
    );
    // Every undo is a change by the undoing actor that names what it undid.
    for u in &run.undone {
        let undo = s
            .vault
            .history()
            .get(u.undo.as_ref().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(undo.actor, APP);
        assert_eq!(undo.undoes.as_ref(), Some(&u.change));
    }
    // Run again: the undone ones are undone already, the unclean one still unclean.
    let again = s.undo_since(&by(&claude(), &t0), &APP, true).unwrap();
    assert_eq!(again.undone, []);
    let mut why = reasons(&again);
    why.sort();
    assert_eq!(
        why,
        vec![
            ("Ideas.md".to_owned(), SkipReason::AlreadyUndone),
            ("Notes.md".to_owned(), SkipReason::MovedOn),
            ("Plan.md".to_owned(), SkipReason::AlreadyUndone),
        ]
    );
}

#[test]
fn r_3_10_42_creates_deletes_and_renames_come_back_and_the_whole_undo_can_be_undone() {
    let (mut s, clock, _) = clocked();
    three_notes(&mut s);
    clock.advance(MIN);
    let t0 = since(&s);
    let before: Vec<String> = ["Plan.md", "Notes.md", "Ideas.md"]
        .iter()
        .map(|p| text(&s, p))
        .collect();
    write_text_as(&mut s, "New.md", "# New\n", &claude());
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Ideas.md"),
        }],
        &claude(),
    )
    .unwrap();
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Notes.md"),
            to: vp("Archive.md"),
        }],
        &claude(),
    )
    .unwrap();
    // A change the agent took back itself, and its undo, cancel out.
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\n", &claude());
    let last = s
        .changes(&ChangeFilter::default())
        .unwrap()
        .last()
        .unwrap()
        .id
        .to_string();
    s.undo(&last, &claude()).unwrap();
    clock.advance(MIN);
    let run = s.undo_since(&by(&claude(), &t0), &APP, false).unwrap();
    assert!(run.skipped.is_empty(), "{:?}", run.skipped);
    assert!(
        s.read_note(&vp("New.md")).is_err(),
        "the created note is gone"
    );
    assert!(s.read_note(&vp("Archive.md")).is_err());
    for (p, t) in ["Plan.md", "Notes.md", "Ideas.md"].iter().zip(&before) {
        assert_eq!(&text(&s, p), t, "{p}");
    }
    // "Undo" of the bulk undo: its own changes, undone the same way, give back the text after
    // the agent's work.
    let back = s.undo_changes(&undo_ids(&run), &APP, false).unwrap();
    assert!(back.skipped.is_empty(), "{:?}", back.skipped);
    assert_eq!(text(&s, "New.md"), "# New\n");
    assert!(s.read_note(&vp("Ideas.md")).is_err());
    assert_eq!(text(&s, "Archive.md"), before[1]);
    assert_eq!(text(&s, "Plan.md"), before[0]);
}

#[test]
fn r_3_10_42_only_the_named_actor_in_this_vault_letter_case_of_an_agent_aside() {
    // Isolation: another actor's changes, another agent with a similar name, and another
    // vault's files are untouched; an agent is every letter case of its name.
    let (mut s, clock, _) = clocked();
    let (mut other, other_clock, _) = clocked();
    three_notes(&mut s);
    three_notes(&mut other);
    clock.advance(MIN);
    other_clock.advance(MIN);
    let t0 = since(&s);
    let claudette = Actor::Agent("claudette".into());
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\nOne\n",
        &Actor::Agent("Claude".into()),
    );
    write_text_as(
        &mut s,
        "Notes.md",
        "# Notes\n\nAlpha\nBeta\nGamma\n",
        &claudette,
    );
    write_text_as(&mut s, "Ideas.md", "# Ideas\n\nFirst\nByAna\n", &user());
    write_text_as(&mut other, "Plan.md", "# Plan\n\nOther vault\n", &claude());
    clock.advance(MIN);
    let run = s
        .undo_since(&by(&Actor::Agent("CLAUDE".into()), &t0), &APP, false)
        .unwrap();
    assert_eq!(run.undone.len(), 1);
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nOne\nTwo\nThree\n");
    assert_eq!(text(&s, "Notes.md"), "# Notes\n\nAlpha\nBeta\nGamma\n");
    assert_eq!(text(&s, "Ideas.md"), "# Ideas\n\nFirst\nByAna\n");
    assert_eq!(text(&other, "Plan.md"), "# Plan\n\nOther vault\n");
    // A case-only rename by the agent goes back to the old spelling.
    clock.advance(MIN);
    let t1 = since(&s);
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Ideas.md"),
            to: vp("ideas.md"),
        }],
        &claude(),
    )
    .unwrap();
    let run = s.undo_since(&by(&claude(), &t1), &APP, false).unwrap();
    assert_eq!(run.undone.len(), 1, "{:?}", run.skipped);
    assert!(s.notes.contains_key(&vp("Ideas.md")));
    // By kind: every agent's.
    let kind = UndoSince {
        since: t0,
        actor_kind: Some("agents".into()),
        ..UndoSince::default()
    };
    let run = s.undo_since(&kind, &APP, false).unwrap();
    assert_eq!(text(&s, "Notes.md"), "# Notes\n\nAlpha\nBeta\n");
    assert!(
        run.undone
            .iter()
            .all(|u| u.actor.kind() == crate::history::ActorKind::Agent)
    );
    assert_eq!(text(&s, "Ideas.md"), "# Ideas\n\nFirst\nByAna\n");
}

#[test]
fn r_3_10_42_requests_are_checked_before_anything_is_written() {
    let (mut s, _, _) = clocked();
    three_notes(&mut s);
    let t0 = "2026-11-25T00:00:00Z";
    let none = UndoSince {
        since: t0.into(),
        ..UndoSince::default()
    };
    assert_eq!(
        s.undo_since(&none, &APP, false).unwrap_err().field,
        Some("actor")
    );
    let bad = UndoSince {
        since: "yesterday".into(),
        ..by(&user(), t0)
    };
    assert_eq!(
        s.undo_since(&bad, &APP, false).unwrap_err().field,
        Some("since")
    );
    let kind = UndoSince {
        actor_kind: Some("robots".into()),
        ..by(&user(), t0)
    };
    assert_eq!(
        s.undo_since(&kind, &APP, false).unwrap_err().code,
        "invalid"
    );
    assert_eq!(
        s.undo_changes(&["c-0000000000000000000000".into()], &APP, false)
            .unwrap_err()
            .code,
        "notFound"
    );
    assert_eq!(
        s.undo_changes(&["nope".into()], &APP, false)
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[test]
fn r_3_10_42_an_agent_undoes_and_restores_only_its_own_changes() {
    // §Q-a 6 (a): an agent can clean up after itself, never someone else's work. Every route
    // refuses before writing: a bulk undo naming another actor or a kind, a list holding
    // another's change, one undo, and a restore over another's change.
    let (mut s, clock, _) = clocked();
    three_notes(&mut s);
    clock.advance(MIN);
    let t0 = since(&s);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\nOne\nTwo\nThree\nFour\n",
        &claude(),
    );
    clock.advance(MIN);
    write_text_as(&mut s, "Notes.md", "# Notes\n\nAlpha\n", &user());
    let records = s.changes(&ChangeFilter::default()).unwrap();
    let users = records.last().unwrap().id.to_string();
    let agents = records[records.len() - 2].id.to_string();
    let count = record_count(&s);
    let refused = |e: ApiError| {
        assert_eq!(e.code, "invalid", "{e:?}");
        e
    };
    refused(
        s.undo_since(&by(&user(), &t0), &claude(), false)
            .unwrap_err(),
    );
    let kind = UndoSince {
        since: t0.clone(),
        actor_kind: Some("agents".into()),
        ..UndoSince::default()
    };
    refused(s.undo_since(&kind, &claude(), true).unwrap_err());
    let e = refused(
        s.undo_changes(&[agents.clone(), users.clone()], &claude(), false)
            .unwrap_err(),
    );
    assert_eq!(
        e.refusal,
        Some(crate::session::Refusal::NotOwnChange {
            change: users.clone(),
            actor: "user:ana".into()
        })
    );
    refused(s.undo(&users, &claude()).unwrap_err());
    // Restoring Notes.md's first version would take back the user's change.
    let first = s.note_versions(&vp("Notes.md"), None).unwrap();
    let oldest = first
        .groups
        .last()
        .unwrap()
        .versions
        .last()
        .unwrap()
        .change
        .to_string();
    refused(
        s.restore_version(&vp("Notes.md"), &oldest, rev(&s, "Notes.md"), &claude())
            .unwrap_err(),
    );
    assert_eq!(record_count(&s), count, "nothing was written");
    // Its own: allowed, in any letter case of its name.
    let me = Actor::Agent("Claude".into());
    let run = s.undo_since(&by(&me, &t0), &me, false).unwrap();
    assert_eq!(run.undone.len(), 1);
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nOne\nTwo\nThree\n");
    // Restore over its own changes only: Plan.md's versions since the first are the agent's.
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\n", &claude());
    let v = s.note_versions(&vp("Plan.md"), None).unwrap();
    let oldest = v
        .groups
        .last()
        .unwrap()
        .versions
        .last()
        .unwrap()
        .change
        .to_string();
    // The undo above was the agent's too, so the restore is allowed.
    s.restore_version(&vp("Plan.md"), &oldest, rev(&s, "Plan.md"), &claude())
        .unwrap();
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nOne\nTwo\nThree\n");
    // A deleted note: only the agent's own delete.
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Ideas.md"),
        }],
        &user(),
    )
    .unwrap();
    let gone = s.deleted_notes(None).unwrap();
    let delete = gone[0].change.to_string();
    refused(
        s.restore_version(&vp("Ideas.md"), &delete, None, &claude())
            .unwrap_err(),
    );
    s.restore_version(&vp("Ideas.md"), &delete, None, &APP)
        .unwrap();
}

/// One edit of the model: who, which note, what.
#[derive(Debug, Clone)]
enum Edit {
    Insert(usize),
    Remove(usize),
    Replace(usize),
}

fn edit() -> impl Strategy<Value = (bool, usize, Edit)> {
    let e = prop_oneof![
        (0..6usize).prop_map(Edit::Insert),
        (0..6usize).prop_map(Edit::Remove),
        (0..6usize).prop_map(Edit::Replace),
    ];
    (any::<bool>(), 0..3usize, e)
}

const FILES: [&str; 3] = ["A.md", "B.md", "C.md"];

/// Applies `edits` after the base notes, each a minute apart; lines are unique (`a<n>` by the
/// agent, `u<n>` by the user), so a line says who wrote it.
fn run_model(s: &mut Session, clock: &ManualClock, edits: &[(bool, usize, Edit)]) {
    for (n, (agent, file, e)) in edits.iter().enumerate() {
        clock.advance(MIN);
        let path = FILES[*file];
        let old = text(s, path);
        let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
        let fresh = format!("{}{n}", if *agent { "a" } else { "u" });
        // The heading stays first: line 0 is never edited.
        let at = |i: usize, len: usize| 1 + i % len.max(1);
        match e {
            Edit::Insert(i) => {
                let k = at(*i, lines.len());
                lines.insert(k.min(lines.len()), fresh);
            }
            Edit::Remove(i) if lines.len() > 1 => {
                let k = at(*i, lines.len() - 1);
                lines.remove(k);
            }
            Edit::Replace(i) if lines.len() > 1 => {
                let k = at(*i, lines.len() - 1);
                lines[k] = fresh;
            }
            _ => continue,
        }
        let new = lines.join("\n") + "\n";
        let actor = if *agent { claude() } else { user() };
        write_text_as(s, path, &new, &actor);
    }
}

fn model_session() -> (Session, std::sync::Arc<ManualClock>, String) {
    let (mut s, clock, _) = clocked();
    for (i, p) in FILES.iter().enumerate() {
        write_text_as(&mut s, p, &format!("# {p}\nb{i}0\nb{i}1\nb{i}2\n"), &user());
    }
    clock.advance(MIN);
    let t0 = since(&s);
    (s, clock, t0)
}

fn texts(s: &Session) -> Vec<String> {
    FILES.iter().map(|p| text(s, p)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn r_3_10_42_a_bulk_undo_never_loses_text_and_its_dry_run_says_what_it_does(
        edits in proptest::collection::vec(edit(), 1..12),
    ) {
        let (mut s, clock, t0) = model_session();
        run_model(&mut s, &clock, &edits);
        clock.advance(MIN);
        let before = texts(&s);
        let count = record_count(&s);
        // A dry run writes nothing.
        let dry = s.undo_since(&by(&claude(), &t0), &APP, true).unwrap();
        prop_assert_eq!(record_count(&s), count);
        prop_assert_eq!(&texts(&s), &before);
        let run = s
            .undo_since(&UndoSince { until: Some(dry.until.clone()), ..by(&claude(), &t0) }, &APP, false)
            .unwrap();
        // The dry run said what the run did.
        let key = |r: &BulkUndo| {
            (
                r.undone.iter().map(|u| (u.change.clone(), u.merged)).collect::<Vec<_>>(),
                r.skipped.iter().map(|k| (k.change.clone(), k.reason)).collect::<Vec<_>>(),
            )
        };
        prop_assert_eq!(key(&run), key(&dry));
        let after = texts(&s);
        for (i, p) in FILES.iter().enumerate() {
            // A file none of whose changes was undone is as it was.
            if !run.undone.iter().any(|u| u.path.as_str() == *p) {
                prop_assert_eq!(&after[i], &before[i], "{} untouched", p);
            }
            // No line the user wrote is lost (E13).
            for line in before[i].lines().filter(|l| l.starts_with('u')) {
                prop_assert!(after[i].lines().any(|l| l == line), "{} lost {}", p, line);
            }
        }
        // Every undone change's texts stay in history, so it can be had back.
        let history = s.vault.history();
        for u in &run.undone {
            let r = history.get(&u.change).unwrap().unwrap();
            for h in [r.before, r.after].into_iter().flatten() {
                prop_assert!(history.blob(&h).unwrap().is_some());
            }
        }
        // Undoing the bulk undo's own changes gives back the text before it.
        let back = s.undo_changes(&undo_ids(&run), &APP, false).unwrap();
        prop_assert!(back.skipped.is_empty(), "{:?}", back.skipped);
        prop_assert_eq!(texts(&s), before);
    }

    #[test]
    fn r_3_10_42_with_only_the_agents_changes_a_bulk_undo_is_every_undo_newest_first(
        edits in proptest::collection::vec(edit(), 1..12),
    ) {
        let only_agent: Vec<_> = edits.into_iter().map(|(_, f, e)| (true, f, e)).collect();
        let (mut s, clock, t0) = model_session();
        let start = texts(&s);
        run_model(&mut s, &clock, &only_agent);
        clock.advance(MIN);
        let run = s.undo_since(&by(&claude(), &t0), &APP, false).unwrap();
        prop_assert!(run.skipped.is_empty(), "{:?}", run.skipped);
        prop_assert!(run.undone.iter().all(|u| !u.merged));
        prop_assert_eq!(texts(&s), start);
    }
}

/// An agent's edit of Plan.md at t0 (a minute after [`three_notes`]); returns t0.
fn agent_edits_plan(s: &mut Session, clock: &ManualClock) -> String {
    three_notes(s);
    clock.advance(MIN);
    let t0 = since(s);
    write_text_as(
        s,
        "Plan.md",
        "# Plan\n\nOne\nTwo (agent)\nThree\n",
        &claude(),
    );
    t0
}

#[test]
fn r_3_10_42_a_file_removed_since_the_change_is_moved_on_and_not_brought_back() {
    // R-3.10.42: unlike one undo, a bulk undo never brings back a file someone removed after
    // the change (a merge onto nothing would write a fragment): it is reported `moved_on`.
    let (mut s, clock, _) = clocked();
    three_notes(&mut s);
    clock.advance(MIN);
    let t0 = since(&s);
    // The agent took a line out; undone onto nothing, only that line would come back.
    write_text_as(&mut s, "Plan.md", "# Plan\n\nOne\nThree\n", &claude());
    clock.advance(MIN);
    s.apply_ops(
        &[Op::DeleteNote {
            path: vp("Plan.md"),
        }],
        &user(),
    )
    .unwrap();
    let count = record_count(&s);
    let dry = s.undo_since(&by(&claude(), &t0), &APP, true).unwrap();
    let want = vec![("Plan.md".to_owned(), SkipReason::MovedOn)];
    assert_eq!(reasons(&dry), want);
    assert_eq!(dry.undone.len(), 0);
    let run = s
        .undo_since(
            &UndoSince {
                until: Some(dry.until.clone()),
                ..by(&claude(), &t0)
            },
            &APP,
            false,
        )
        .unwrap();
    assert_eq!(reasons(&run), want);
    assert_eq!(run.undone.len(), 0);
    assert_eq!(record_count(&s), count, "nothing was written");
    assert!(s.read_note(&vp("Plan.md")).is_err());
    assert_eq!(s.vault.fs().read(&vp("Plan.md")).unwrap(), None);
}

#[test]
fn r_3_10_42_a_change_whose_text_history_lost_is_unavailable() {
    // R-3.10.42: a change whose earlier text is compacted or removed is reported
    // `unavailable` and left, in the dry run and the run.
    let (mut s, clock, fs) = clocked();
    let t0 = agent_edits_plan(&mut s, &clock);
    let edit = s.changes(&ChangeFilter::default()).unwrap().pop().unwrap();
    fs.remove(&crate::history::blob_path(&edit.before.unwrap()))
        .unwrap();
    let count = record_count(&s);
    let want = vec![("Plan.md".to_owned(), SkipReason::Unavailable)];
    let dry = s.undo_since(&by(&claude(), &t0), &APP, true).unwrap();
    assert_eq!(reasons(&dry), want);
    let run = s.undo_since(&by(&claude(), &t0), &APP, false).unwrap();
    assert_eq!(reasons(&run), want);
    assert_eq!(run.undone.len(), 0);
    assert_eq!(record_count(&s), count, "nothing was written");
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nOne\nTwo (agent)\nThree\n");
}

#[test]
fn r_3_10_42_until_from_the_dry_run_leaves_what_was_made_after_it() {
    // R-3.10.42: passing the dry run's `until` back undoes what it showed and nothing made
    // after it, even by the same actor.
    let (mut s, clock, _) = clocked();
    let t0 = agent_edits_plan(&mut s, &clock);
    let dry = s.undo_since(&by(&claude(), &t0), &APP, true).unwrap();
    assert_eq!(dry.undone.len(), 1);
    clock.advance(MIN);
    write_text_as(
        &mut s,
        "Ideas.md",
        "# Ideas\n\nFirst\nLater (agent)\n",
        &claude(),
    );
    let later = s
        .changes(&ChangeFilter::default())
        .unwrap()
        .pop()
        .unwrap()
        .id;
    let run = s
        .undo_since(
            &UndoSince {
                until: Some(dry.until.clone()),
                ..by(&claude(), &t0)
            },
            &APP,
            false,
        )
        .unwrap();
    assert_eq!(
        run.undone.iter().map(|u| &u.change).collect::<Vec<_>>(),
        dry.undone.iter().map(|u| &u.change).collect::<Vec<_>>()
    );
    assert!(run.undone.iter().all(|u| u.change != later));
    assert!(run.skipped.iter().all(|k| k.change != later));
    assert_eq!(text(&s, "Plan.md"), "# Plan\n\nOne\nTwo\nThree\n");
    assert_eq!(text(&s, "Ideas.md"), "# Ideas\n\nFirst\nLater (agent)\n");
}
