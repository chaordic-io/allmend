// SPDX-License-Identifier: AGPL-3.0-or-later
//! The read log in the session (R-3.3.97, R-3.10.36): the task an instance holds, suggestions
//! from similar tasks' reads in a pack's related tier, and the reads grouped for the timeline.

use super::claims::task;
use super::*;
use crate::ops::Claimant;
use crate::session::api::ReadsFilter;
use crate::session::context::{ContextOptions, ContextReason};
use crate::vault::ClaimMode;
use crate::vault::reads::{self, Read, ReadKind};

const EVENT: &str = "# Event\n\n\
- [ ] Book the band #event @id(t-band)\n\
- [x] Book the caterer #event @done(2026-11-20) @id(t-cate)\n\
- [x] Book the venue #event @done(2026-11-21) @id(t-venu)\n\
- [ ] Book the florist #event @id(t-flor)\n\
- [x] Fix the printer @done(2026-11-22) @id(t-prin)\n";

fn note_read(minutes_ago: i64, path: &str, task: &str) -> Read {
    Read {
        time: NOW - jiff::SignedDuration::from_mins(minutes_ago),
        actor: "agent:claude".into(),
        instance: Some("one".into()),
        kind: ReadKind::Note,
        path: Some(path.into()),
        id: None,
        task: Some(task.into()),
    }
}

fn claim_as(s: &mut Session, id: &str, instance: &str) {
    claim_by(s, "claude", id, instance);
}

fn claim_by(s: &mut Session, agent: &str, id: &str, instance: &str) {
    let at = task(s, id);
    let who = Claimant {
        by: Some(format!("agent:{agent}")),
        instance: Some(instance.into()),
        mode: Some(ClaimMode::Unassigned),
    };
    s.claim(&at, &who, false, &Actor::Agent(agent.into()))
        .unwrap();
}

fn held(s: &Session, by: &str, instance: &str) -> Option<String> {
    s.held_task(by, instance).map(|t| t.to_string())
}

/// The notes a pack's related tier suggests from similar tasks' reads (R-3.10.34), with their
/// reasons in English, for the task `id`.
fn read_by_similar(s: &Session, id: &str) -> Vec<(String, String)> {
    let pack = s
        .task_context(
            &task(s, id),
            &ContextOptions {
                include: Some(vec!["related".into()]),
                ..ContextOptions::default()
            },
        )
        .unwrap();
    pack.items
        .iter()
        .filter(|i| matches!(i.reason, ContextReason::ReadBySimilar { .. }))
        .map(|i| (i.path.to_string(), i.reason.english()))
        .collect()
}

#[test]
fn r_3_3_97_a_read_belongs_to_the_task_its_instance_holds() {
    let (mut s, _) = session(&[("Event.md", EVENT)]);
    assert_eq!(s.held_task("agent:claude", "one"), None);
    claim_as(&mut s, "t-band", "one");
    claim_as(&mut s, "t-flor", "two");
    assert_eq!(
        s.held_task("agent:claude", "one")
            .map(|t| t.to_string())
            .as_deref(),
        Some("t-band")
    );
    assert_eq!(
        s.held_task("agent:claude", "two")
            .map(|t| t.to_string())
            .as_deref(),
        Some("t-flor")
    );
    assert_eq!(s.held_task("agent:claude", "three"), None);
    let band = task(&s, "t-band");
    let releaser = Claimant {
        by: Some("agent:claude".into()),
        instance: Some("one".into()),
        mode: Some(ClaimMode::Unassigned),
    };
    s.release(&band, &releaser, &Actor::Agent("claude".into()))
        .unwrap();
    assert_eq!(s.held_task("agent:claude", "one"), None, "released");
}

#[test]
fn r_3_3_97_a_read_belongs_only_to_the_task_its_own_identity_holds() {
    // R-3.3.79: the holder is the claim's identity and instance; two agents may name their
    // instances alike.
    let (mut s, _) = session(&[("Event.md", EVENT)]);
    claim_by(&mut s, "claude", "t-band", "laptop");
    claim_by(&mut s, "codex", "t-flor", "laptop");
    assert_eq!(
        held(&s, "agent:claude", "laptop").as_deref(),
        Some("t-band")
    );
    assert_eq!(
        held(&s, "agent:Claude", "laptop").as_deref(),
        Some("t-band")
    );
    assert_eq!(held(&s, "agent:codex", "laptop").as_deref(), Some("t-flor"));
    assert_eq!(held(&s, "agent:gemini", "laptop"), None);
}

#[test]
fn r_3_3_97_of_several_held_tasks_the_latest_claimed_and_never_a_completed_one() {
    let clock = Arc::new(ManualClock::new(NOW));
    let (mut s, _) = session_on_clock(clock.clone(), &[("Event.md", EVENT)]);
    claim_as(&mut s, "t-flor", "one");
    clock.advance(jiff::SignedDuration::from_mins(5));
    claim_as(&mut s, "t-band", "one");
    assert_eq!(held(&s, "agent:claude", "one").as_deref(), Some("t-band"));
    // A task completed while claimed is held no more: the earlier one is.
    let at = task(&s, "t-band");
    let line = s.notes[&at.path].tasks[at.index].location.line;
    s.apply_ops(
        &[Op::Complete {
            task: TaskAddress {
                vault: "v1".into(),
                path: at.path,
                line,
                id: None,
            },
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(held(&s, "agent:claude", "one").as_deref(), Some("t-flor"));
}

/// A session over a new in-memory vault on `clock`, holding `files`.
fn session_on_clock(clock: Arc<ManualClock>, files: &[(&str, &str)]) -> (Session, Arc<MemoryFs>) {
    let fs = Arc::new(MemoryFs::new());
    let env = VaultEnv {
        clock,
        id_gen: Box::new(crate::ids::SeededIdGen::new(7)),
    };
    let mut s = Session::init(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &APP,
        env,
    )
    .unwrap()
    .with_now(now());
    let ops: Vec<Op> = files
        .iter()
        .map(|(p, text)| Op::WriteNote {
            vault: "v1".into(),
            path: vp(p),
            expected: None,
            text: (*text).to_owned(),
        })
        .collect();
    s.apply_ops(&ops, &APP).unwrap();
    (s, fs)
}

#[test]
fn r_3_10_34_a_similar_task_shares_the_project_a_link_or_a_tag_in_any_case() {
    let (s, fs) = session(&[
        (
            "Launch/index.md",
            "---\ntype: project\n---\n# Launch\n\n## Tasks\n\
- [ ] Plan the launch #Event see [[Spec]] @id(t-plan)\n\
- [x] Draft the press note @done(2026-11-20) @id(t-pres)\n",
        ),
        (
            "Other.md",
            "# Other\n\n\
- [x] Review [[Spec]] @done(2026-11-20) @id(t-revi)\n\
- [x] Book the hall #event @done(2026-11-20) @id(t-hall)\n\
- [x] Water the plants @done(2026-11-20) @id(t-plnt)\n",
        ),
        ("Press.md", "# Press\n"),
        ("Reviews.md", "# Reviews\n"),
        ("Halls.md", "# Halls\n"),
        ("Plants.md", "# Plants\n"),
        ("Spec.md", "# Spec\n"),
    ]);
    for r in [
        // The project, a link, a tag in another letter case: each makes a task similar.
        note_read(40, "Press.md", "t-pres"),
        note_read(30, "Reviews.md", "t-revi"),
        note_read(20, "Halls.md", "t-hall"),
        // A done task sharing nothing.
        note_read(10, "Plants.md", "t-plnt"),
    ] {
        reads::record(fs.as_ref(), &r).unwrap();
    }
    let mut paths: Vec<String> = read_by_similar(&s, "t-plan")
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    paths.sort();
    assert_eq!(paths, ["Halls.md", "Press.md", "Reviews.md"]);
}

#[test]
fn r_3_10_34_only_note_reads_of_notes_still_there_while_holding_a_task_count() {
    let (s, fs) = session(&[("Event.md", EVENT), ("Caterers.md", "# Caterers\n")]);
    let as_kind = |kind, path: &str| Read {
        kind,
        ..note_read(10, path, "t-cate")
    };
    for r in [
        as_kind(ReadKind::Task, "Caterers.md"),
        as_kind(ReadKind::Context, "Caterers.md"),
        as_kind(ReadKind::Backlinks, "Caterers.md"),
        // Read without holding a task.
        Read {
            task: None,
            ..note_read(10, "Caterers.md", "")
        },
        // A note no longer in the vault.
        note_read(10, "Gone.md", "t-cate"),
    ] {
        reads::record(fs.as_ref(), &r).unwrap();
    }
    assert_eq!(read_by_similar(&s, "t-band"), []);
}

#[test]
fn r_3_10_34_related_starts_with_notes_read_on_similar_completed_tasks() {
    let (s, fs) = session(&[
        ("Event.md", EVENT),
        ("Caterers.md", "# Caterers\n"),
        ("Budget.md", "# Budget\n"),
        ("Printers.md", "# Printers\n"),
    ]);
    for r in [
        // Two similar done tasks read Caterers, one read Budget.
        note_read(50, "Caterers.md", "t-cate"),
        note_read(40, "Caterers.md", "t-cate"),
        note_read(30, "Caterers.md", "t-venu"),
        note_read(20, "Budget.md", "t-venu"),
        // An open similar task's reads don't count (not completed), nor a done task sharing
        // nothing, nor the task's own reads, nor the task's own note.
        note_read(10, "Budget.md", "t-flor"),
        note_read(10, "Budget.md", "t-flor"),
        note_read(10, "Printers.md", "t-prin"),
        note_read(10, "Printers.md", "t-band"),
        note_read(10, "Event.md", "t-cate"),
    ] {
        reads::record(fs.as_ref(), &r).unwrap();
    }
    let read = read_by_similar(&s, "t-band");
    assert_eq!(
        read,
        [
            (
                "Caterers.md".to_owned(),
                "read by agents on 2 similar tasks".to_owned()
            ),
            (
                "Budget.md".to_owned(),
                "read by agents on 1 similar task".to_owned()
            ),
        ]
    );
    // They come first in the tier, before search's hits.
    let pack = s
        .task_context(
            &task(&s, "t-band"),
            &ContextOptions {
                include: Some(vec!["related".into()]),
                ..ContextOptions::default()
            },
        )
        .unwrap();
    let related: Vec<&str> = pack
        .items
        .iter()
        .filter(|i| i.tier == crate::session::context::ContextTier::Related)
        .map(|i| i.path.as_str())
        .collect();
    assert_eq!(related.get(..2), Some(&["Caterers.md", "Budget.md"][..]));
}

#[test]
fn r_3_10_36_reads_grouped_per_actor_task_and_day_newest_first() {
    let (s, fs) = session(&[("Event.md", EVENT), ("Caterers.md", "# Caterers\n")]);
    let day = jiff::SignedDuration::from_hours(24);
    let mut other = note_read(5, "Caterers.md", "t-band");
    other.actor = "agent:Codex".into();
    for r in [
        Read {
            time: NOW - day,
            ..note_read(0, "Caterers.md", "t-cate")
        },
        note_read(30, "Caterers.md", "t-band"),
        Read {
            kind: ReadKind::Task,
            path: None,
            id: Some("t-cate".into()),
            ..note_read(20, "", "t-band")
        },
        Read {
            task: None,
            ..note_read(10, "Caterers.md", "")
        },
        other,
    ] {
        reads::record(fs.as_ref(), &r).unwrap();
    }
    let all = s.agent_reads(&ReadsFilter::default()).unwrap();
    let shape: Vec<(String, Option<String>, Option<String>, usize)> = all
        .iter()
        .map(|g| {
            (
                g.actor.clone(),
                g.task.clone(),
                g.task_title.clone(),
                g.reads.len(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                "agent:Codex".into(),
                Some("t-band".into()),
                Some("Book the band #event".into()),
                1
            ),
            ("agent:claude".into(), None, None, 1),
            (
                "agent:claude".into(),
                Some("t-band".into()),
                Some("Book the band #event".into()),
                2
            ),
            (
                "agent:claude".into(),
                Some("t-cate".into()),
                Some("Book the caterer #event".into()),
                1
            ),
        ]
    );
    // Within a group, oldest first.
    let band = &all[2];
    assert_eq!(band.reads[0].kind, ReadKind::Note);
    assert_eq!(band.reads[1].id.as_deref(), Some("t-cate"));
    // One agent, its name in any case; since a time.
    let codex = s
        .agent_reads(&ReadsFilter {
            actor: Some("agent:codex".into()),
            ..ReadsFilter::default()
        })
        .unwrap();
    assert_eq!(codex.len(), 1);
    let today = s
        .agent_reads(&ReadsFilter {
            since: Some((NOW - jiff::SignedDuration::from_hours(1)).to_string()),
            ..ReadsFilter::default()
        })
        .unwrap();
    assert_eq!(today.iter().map(|g| g.reads.len()).sum::<usize>(), 4);
    assert!(
        s.agent_reads(&ReadsFilter {
            since: Some("yesterday".into()),
            ..ReadsFilter::default()
        })
        .is_err()
    );
}

#[test]
fn r_3_6_90_the_switch_turns_the_log_off_and_on() {
    let (s, fs) = session(&[("Event.md", EVENT)]);
    assert!(s.reads_enabled());
    s.set_reads_enabled(false).unwrap();
    assert!(!s.reads_enabled());
    reads::record(fs.as_ref(), &note_read(1, "Event.md", "t-band")).unwrap();
    assert_eq!(s.agent_reads(&ReadsFilter::default()).unwrap(), []);
    s.set_reads_enabled(true).unwrap();
    assert!(s.reads_enabled());
}
