// SPDX-License-Identifier: AGPL-3.0-or-later
//! Context packs (R-3.10.34, R-3.1.72; decision
//! 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links): the `Context:` list
//! written with "Give this to an agent", and the pack: the task and the list's text as text,
//! the list's links and what the rules find (its blockers, its links, its project, its
//! neighbours, search, recent changes and the vault's rules) as links with a reason.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;
use crate::session::{
    CONTEXT_TIER_CAP, ContextKind, ContextOptions, ContextPack, ContextReason, ContextTier,
};

const EVENTS: &str = "---\ntype: project\n---\n# Events\n\nWe run the offsite in March.\n\n## Tasks\n- [ ] Draft the venue shortlist @assign(agent:claude) @blocked-by(t-bud1) @id(t-venu)\n  Find three venues near the station, see [[Venue requirements]].\n  Context:\n    - [[Budget 2027#Events]] — the numbers we agreed\n    - Ask Sam before booking anything\n  - [ ] Check catering options @id(t-cat1)\n  - [ ] Book the venue @id(t-book)\n- [x] Pick the date @done(2026-11-20) @id(t-date)\n  Outcome: 12 March, see [[Date poll]]\n- [ ] Approve the budget @assign(sam) @id(t-bud1)\n  Outcome: 2,000 per person, see [[Budget 2027]]\n";

fn fixture() -> Vec<(&'static str, String)> {
    vec![
        ("Events/index.md", EVENTS.to_owned()),
        (
            "Events/decisions/Catering.md",
            "# Catering\nNo fish.\n".to_owned(),
        ),
        (
            "Events/Date poll.md",
            "# Date poll\nMarch wins.\n".to_owned(),
        ),
        (
            "Venue requirements.md",
            "# Venue requirements\n80 people.\n".to_owned(),
        ),
        (
            "Budget 2027.md",
            "# Budget 2027\n\n## Travel\nTrains.\n\n## Events\nVenues up to 2,000.\n".to_owned(),
        ),
        (
            "Old venues.md",
            "# Old venues\nThe shortlist from the 2025 venue search.\n".to_owned(),
        ),
        ("Unrelated.md", "# Unrelated\nGardening.\n".to_owned()),
        (
            "AGENTS.md",
            format!("Use British English.\n\n{}", crate::vault::AGENTS_MD),
        ),
    ]
}

fn fixture_session() -> Session {
    let files = fixture();
    let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    session(&refs).0
}

/// The whole list written as MCP's `update_task` writes its `context` (R-3.3.89, and the CLI's
/// `--context`/`--uncontext` through it): `links` replace the list. The files changed.
fn replace_list(s: &mut Session, task: &TaskAddress, links: &[String]) -> usize {
    let at = s.locate(task).unwrap();
    s.run_op(&APP, None, &|set, _| {
        crate::ops::with_context(set, &at, crate::ops::OpOutcome::default(), Some(links), &[])
    })
    .unwrap()
    .outcome
    .changes
    .len()
}

/// "Give this to an agent" and "Edit context" (R-3.6.85): what to attach and what to take off.
fn edit(task: TaskAddress, add: &[&str], remove: &[&str], assign: Option<&str>) -> Op {
    let owned = |l: &[&str]| l.iter().map(|x| (*x).to_owned()).collect();
    Op::SetContext {
        task,
        add: owned(add),
        add_text: Vec::new(),
        remove: owned(remove),
        assign: assign.map(str::to_owned),
    }
}

fn pack(s: &Session, line: u32, options: &ContextOptions) -> ContextPack {
    s.get_task_context(&at("Events/index.md", line), options)
        .unwrap()
}

/// Each item as one line: its tier, kind, name, reason and text (line breaks as `/`).
fn shown(p: &ContextPack) -> Vec<String> {
    p.items
        .iter()
        .map(|i| {
            format!(
                "{} {:?} {} — {} | {}",
                i.tier.name(),
                i.kind,
                i.name,
                i.reason.english(),
                i.text.trim_end().replace('\n', "/")
            )
        })
        .collect()
}

#[test]
fn r_3_10_34_a_pack_is_the_task_as_text_and_links_with_reasons() {
    // Golden (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links):
    // the task as text; the `Context:` list as written, its text bullet word for word and its
    // link bullet as the link with the words after it; then the found links with their reasons
    // in rank order, a task's Outcome as its text, a change as its one line. No note's content.
    let s = fixture_session();
    let p = pack(&s, 9, &ContextOptions::default());
    let got = shown(&p);
    let task = "task Task t-venu — the task itself | Project: Events/In: Events/index.md//- [ ] Draft the venue shortlist @assign(agent:claude) @blocked-by(t-bud1) @id(t-venu)/  Find three venues near the station, see [[Venue requirements]]./  Context:/    - [[Budget 2027#Events]] — the numbers we agreed/    - Ask Sam before booking anything/  - [ ] Check catering options @id(t-cat1)/  - [ ] Book the venue @id(t-book)";
    let want = [
        task,
        "attached Note Budget 2027.md#Events — attached by app | the numbers we agreed",
        "attached Text Events/index.md:13 — attached by app | Ask Sam before booking anything",
        "answers Task t-bud1 — a blocker, with its answer | Outcome: 2,000 per person, see [[Budget 2027]]",
        "answers Note Budget 2027.md — linked from a blocker's answer | ",
        "linked Note Venue requirements.md — linked from the task | ",
        "project Note Events/index.md — the overview of Events | ",
        "project Note Events/decisions/Catering.md — a decision in Events | ",
        "project Task t-date — an Outcome in Events | Outcome: 12 March, see [[Date poll]]",
        "project Note Events/Date poll.md — a decision in Events | ",
        "related Note Old venues.md — matches 'venue' and 'shortlist' | ",
        "recent Change Old venues.md — changed recently | app created (Old venues.md) at 2026-11-25T09:46Z",
        "recent Change Budget 2027.md — changed recently | app created (Budget 2027.md) at 2026-11-25T09:46Z",
        "recent Change Venue requirements.md — changed recently | app created (Venue requirements.md) at 2026-11-25T09:46Z",
        "recent Change Events/Date poll.md — changed recently | app created (Events/Date poll.md) at 2026-11-25T09:46Z",
        "recent Change Events/decisions/Catering.md — changed recently | app created (Events/decisions/Catering.md) at 2026-11-25T09:46Z",
        "recent Change Events/index.md — changed recently | app created (Events/index.md) at 2026-11-25T09:46Z",
        "rules Note AGENTS.md — your rules for agents | ",
    ];
    assert_eq!(got, want);
    // No note's content: not the linked notes', the overview's or the rules'.
    for body in [
        "Venues up to 2,000.",
        "80 people.",
        "No fish.",
        "March wins.",
        "The shortlist from",
        "We run the offsite",
        "Use British English.",
    ] {
        assert!(p.items.iter().all(|i| !i.text.contains(body)), "{body}");
    }
    assert_eq!(
        p.task.id.as_ref().map(ToString::to_string).as_deref(),
        Some("t-venu")
    );
    assert_eq!(p.items[1].heading.as_deref(), Some("Events"));
    assert_eq!(p.items[1].title, "Budget 2027");
    // The same vault gives the same pack.
    assert_eq!(pack(&s, 9, &ContextOptions::default()), p);
}

#[test]
fn r_3_10_34_neighbours_are_the_parent_siblings_and_waiting_tasks() {
    let s = fixture_session();
    // "Check catering options": its parent and its sibling, by title.
    let p = pack(&s, 14, &ContextOptions::default());
    let n: Vec<_> = p
        .items
        .iter()
        .filter(|i| i.tier == ContextTier::Neighbours)
        .map(|i| (i.title.as_str(), i.reason.clone(), i.text.as_str()))
        .collect();
    assert_eq!(
        n,
        [
            ("Draft the venue shortlist", ContextReason::Parent, ""),
            ("Book the venue", ContextReason::Sibling, ""),
        ]
    );
    // The task itself names its parent.
    assert!(
        p.items[0]
            .text
            .starts_with("Parent task: Draft the venue shortlist\n")
    );
    // "Approve the budget": the task waiting on it.
    let p = pack(&s, 18, &ContextOptions::default());
    assert!(p.items.iter().any(|i| i.tier == ContextTier::Neighbours
        && i.reason == ContextReason::Waiting
        && i.title == "Draft the venue shortlist"));
}

#[test]
fn r_3_10_34_exclude_leaves_out_found_items_only() {
    // `exclude` leaves out found items the person removed, by path, section or task id; the
    // task itself and its `Context:` list are never left out (a bullet is taken off instead).
    let s = fixture_session();
    let p = pack(
        &s,
        9,
        &ContextOptions {
            exclude: vec![
                "Budget 2027.md#Events".into(),
                "Budget 2027.md".into(),
                "t-bud1".into(),
                "Venue requirements.md".into(),
                "Events/index.md:13".into(),
                "t-venu".into(),
            ],
            ..ContextOptions::default()
        },
    );
    let names: Vec<(ContextTier, &str)> =
        p.items.iter().map(|i| (i.tier, i.name.as_str())).collect();
    assert!(names.contains(&(ContextTier::Task, "t-venu")));
    assert!(names.contains(&(ContextTier::Attached, "Budget 2027.md#Events")));
    assert!(names.contains(&(ContextTier::Attached, "Events/index.md:13")));
    for i in p.items.iter().filter(|i| i.tier.found()) {
        assert!(
            !["Budget 2027.md", "t-bud1", "Venue requirements.md"].contains(&i.name.as_str()),
            "{i:?}"
        );
    }
    // The blocker's note, its linked note and their changes are gone; the rest stays.
    assert!(
        !p.items
            .iter()
            .any(|i| i.tier.found() && i.path.as_str() == "Budget 2027.md")
    );
    assert!(p.items.iter().any(|i| i.path.as_str() == "Old venues.md"));
}

#[test]
fn r_3_10_34_include_gives_only_the_tiers_named() {
    // The detail panel reads only the attached tier (R-3.6.85); the task always comes; an
    // unknown tier (`expanded` is gone with the decision) is invalid.
    let s = fixture_session();
    let p = pack(
        &s,
        9,
        &ContextOptions {
            include: Some(vec!["attached".into()]),
            ..ContextOptions::default()
        },
    );
    let tiers: Vec<ContextTier> = p.items.iter().map(|i| i.tier).collect();
    assert_eq!(
        tiers,
        [
            ContextTier::Task,
            ContextTier::Attached,
            ContextTier::Attached
        ]
    );
    let e = s
        .get_task_context(
            &at("Events/index.md", 9),
            &ContextOptions {
                include: Some(vec!["expanded".into()]),
                ..ContextOptions::default()
            },
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}

#[test]
fn r_3_10_34_a_found_tier_lists_at_most_its_cap() {
    // A count cap, not a size (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-
    // follows-the-links): 15 notes match the task's words, the pack links 10, in rank order;
    // what the task links to itself is never capped.
    // Search takes 8 hits a word: three words, five notes each, find 15.
    let words = ["venue", "shortlist", "draft"];
    let mut files: Vec<(String, String)> = (0..15)
        .map(|n| {
            let body = format!("# Match {n:02}\nAbout the {}.\n", words[n % 3]);
            (format!("Match {n:02}.md"), body)
        })
        .collect();
    let links = (0..12).fold(String::new(), |mut acc, n| {
        let _ = write!(acc, " [[L{n}]]");
        acc
    });
    files.push((
        "Inbox.md".into(),
        format!("- [ ] Draft the venue shortlist{links}\n"),
    ));
    files.extend((0..12).map(|n| (format!("L{n}.md"), format!("# L{n}\n"))));
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let (s, _) = session(&refs);
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    let count = |t: ContextTier| p.items.iter().filter(|i| i.tier == t).count();
    assert_eq!(count(ContextTier::Related), CONTEXT_TIER_CAP);
    assert_eq!(count(ContextTier::Linked), 12);
    assert!(count(ContextTier::Recent) <= CONTEXT_TIER_CAP);
}

#[test]
fn r_3_10_34_a_note_for_the_agent_is_written_as_text_and_given_word_for_word() {
    // R-3.6.85 "Add a note for the agent": `set_context`'s `add_text` writes a bullet without a
    // link, once, and the pack gives it as text, word for word, in the list's order.
    let (mut s, _) = session(&[
        ("Inbox.md", "- [ ] Q @id(t-q001)\n  Context:\n    - [[A]]\n"),
        ("A.md", "# A\nA's body.\n"),
    ]);
    let note = Op::SetContext {
        task: at("Inbox.md", 1),
        add: vec!["B".into()],
        add_text: vec!["  Use the 2027 numbers, not 2026's ".into(), String::new()],
        remove: Vec::new(),
        assign: None,
    };
    s.apply_ops(std::slice::from_ref(&note), &APP).unwrap();
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)\n  Context:\n    - [[A]]\n    - [[B]]\n    - Use the 2027 numbers, not 2026's\n"
    );
    // The same text again writes nothing.
    assert_eq!(s.apply_ops(&[note], &APP).unwrap().changes.len(), 0);
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    let attached: Vec<(ContextKind, &str)> = p
        .items
        .iter()
        .filter(|i| i.tier == ContextTier::Attached)
        .map(|i| (i.kind, i.text.as_str()))
        .collect();
    // `[[B]]` names no note yet: its bullet is given as written, as text.
    assert_eq!(
        attached,
        [
            (ContextKind::Note, ""),
            (ContextKind::Text, "[[B]]"),
            (ContextKind::Text, "Use the 2027 numbers, not 2026's"),
        ]
    );
    assert!(p.items.iter().all(|i| !i.text.contains("A's body.")));
    // A text with a line break is refused, nothing written.
    let bad = Op::SetContext {
        task: at("Inbox.md", 1),
        add: Vec::new(),
        add_text: vec!["two\nlines".into()],
        remove: Vec::new(),
        assign: None,
    };
    assert_eq!(s.apply_ops(&[bad], &APP).unwrap_err().code, "invalid");
}

#[test]
fn r_3_10_34_a_text_that_would_read_back_as_a_link_is_refused_and_a_leading_dash_dropped() {
    // Decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links: a text
    // stays text. `[[A]] has the numbers` would read back as an attached link (it was written
    // so before), and `- Ask Sam` as `- - Ask Sam`, a list in a bullet: the first is refused,
    // the second written `- Ask Sam`, through `set_context` (the app) and `with_context` (MCP's
    // `update_task`, the CLI) alike.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    - [[A]]\n";
    let (mut s, _) = session(&[("Inbox.md", text), ("A.md", "# A\n")]);
    let note = |t: &str| Op::SetContext {
        task: at("Inbox.md", 1),
        add: Vec::new(),
        add_text: vec![t.to_owned()],
        remove: Vec::new(),
        assign: None,
    };
    let e = s
        .apply_ops(&[note("[[A]] has the numbers")], &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, text);
    s.apply_ops(&[note("- Ask Sam")], &APP).unwrap();
    let with_dash = format!("{text}    - Ask Sam\n");
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, with_dash);
    let at = s.locate(&at("Inbox.md", 1)).unwrap();
    let texts = |t: &str| vec![t.to_owned()];
    let out = s.run_op(&APP, None, &|set, _| {
        crate::ops::with_context(
            set,
            &at,
            crate::ops::OpOutcome::default(),
            None,
            &texts("* Ask Sam"),
        )
    });
    assert_eq!(out.unwrap().outcome.changes.len(), 0);
    let refused = s.run_op(&APP, None, &|set, _| {
        crate::ops::with_context(
            set,
            &at,
            crate::ops::OpOutcome::default(),
            None,
            &texts("[ ] x"),
        )
    });
    assert!(refused.is_err());
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, with_dash);
}

#[test]
fn r_3_10_34_a_task_is_named_by_its_id_or_path_and_line_only() {
    // Review question vault-core-session#7: `exclude` names a task only by its id, or
    // `path:line` without one, so removing one task removes that one item, and a note's path
    // names the note, not the tasks in it.
    let text = "- [ ] P\n  - [ ] A, see [[Inbox]]\n  - [ ] B\n  - [ ] C\n  - [ ] D @id(t-d001)\n";
    let (s, _) = session(&[("Inbox.md", text)]);
    let get = |exclude: &[&str]| {
        s.get_task_context(
            &at("Inbox.md", 2),
            &ContextOptions {
                exclude: exclude.iter().map(|e| (*e).to_owned()).collect(),
                ..ContextOptions::default()
            },
        )
        .unwrap()
    };
    let tasks = |p: &ContextPack| -> Vec<String> {
        p.items
            .iter()
            .filter(|i| i.kind == ContextKind::Task && i.tier != ContextTier::Task)
            .map(|i| i.title.clone())
            .collect()
    };
    assert_eq!(tasks(&get(&[])), ["P", "B", "C", "D"]);
    // One task without an id, by `path:line`: only it goes.
    assert_eq!(tasks(&get(&["Inbox.md:3"])), ["P", "C", "D"]);
    // A task with an id by its id; its `path:line` is no name of it, nor is its note's path.
    assert_eq!(tasks(&get(&["t-d001"])), ["P", "B", "C"]);
    assert_eq!(tasks(&get(&["Inbox.md:5"])), ["P", "B", "C", "D"]);
    assert_eq!(tasks(&get(&["Inbox.md"])), ["P", "B", "C", "D"]);
    // A note's path leaves out the note, not the tasks in it: the project's overview goes, its
    // blocker and its Outcome task stay.
    let s = fixture_session();
    let p = pack(
        &s,
        9,
        &ContextOptions {
            exclude: vec!["Events/index.md".into()],
            ..ContextOptions::default()
        },
    );
    assert!(!p.items.iter().any(|i| i.reason
        == ContextReason::ProjectOverview {
            project: "Events".into()
        }));
    for id in ["t-bud1", "t-date"] {
        assert!(p.items.iter().any(|i| i.id.as_deref() == Some(id)), "{id}");
    }
}

#[test]
fn r_3_10_34_each_found_items_name_given_as_exclude_removes_exactly_that_item() {
    // vault-core-session#2: the pack gives each item the name `exclude` takes, so the CLI and
    // the app never rebuild the rule. Given back as `exclude`, a found item's name takes out
    // that one item (a note's path also its sections and its changes) and nothing else.
    type Key = (String, String, Option<u32>, Option<String>, Option<String>);
    let inbox = "- [ ] Parent @id(t-par1)\n  - [ ] Plan the venue @id(t-ven1)\n    Context:\n      - [[Budget#Events]]\n      - [[Notes]]\n  - [ ] Book a sibling\n  - [ ] Plan the venue budget\n";
    let (small, _) = session(&[
        ("Inbox.md", inbox),
        (
            "Budget.md",
            "# Budget\n## Events\nVenues.\n## Travel\nTrains.\n",
        ),
        ("Notes.md", "# Notes\nThe venue plan.\n"),
    ]);
    let events = fixture_session();
    let cases: [(&Session, TaskAddress); 2] = [
        (&small, at("Inbox.md", 2)),
        (&events, at("Events/index.md", 9)),
    ];
    let keys = |p: &ContextPack| -> Vec<(Key, String, bool)> {
        let mut all: Vec<_> = p
            .items
            .iter()
            .filter(|i| i.kind != ContextKind::Change)
            .map(|i| {
                let key = (
                    format!("{:?}", i.kind),
                    i.path.to_string(),
                    i.line,
                    i.id.clone(),
                    i.heading.clone(),
                );
                (key, i.name.clone(), i.tier.found())
            })
            .collect();
        all.sort();
        all
    };
    let mut seen_task_without_id = false;
    for (s, task) in cases {
        let full = s
            .get_task_context(&task, &ContextOptions::default())
            .unwrap();
        let before = keys(&full);
        for (key, name, found) in &before {
            if !found {
                continue; // the task and its list are always kept
            }
            seen_task_without_id |= key.0 == "Task" && key.3.is_none();
            let without = s
                .get_task_context(
                    &task,
                    &ContextOptions {
                        exclude: vec![name.clone()],
                        ..ContextOptions::default()
                    },
                )
                .unwrap();
            // A note's path names its sections too (R-3.10.34); never the tasks in it.
            let whole_note = key.0 != "Task" && key.4.is_none();
            let named =
                |k: &Key, f: bool| f && (k == key || (whole_note && k.0 != "Task" && k.1 == key.1));
            let expected: Vec<_> = before
                .iter()
                .filter(|(k, _, f)| !named(k, *f))
                .cloned()
                .collect();
            assert_eq!(keys(&without), expected, "{name}");
        }
    }
    assert!(seen_task_without_id);
}

/// A note for the property test: its title, and a body word no title, link or bullet has.
fn note_body(n: usize) -> String {
    format!("# N{n}\nBODY{n} venue shortlist text.\n\n## Part\nMORE{n}.\n")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// The decision's invariants for any vault: no item's text holds another note's body (only
    /// the task's own text, the list's text and the words after its links); every bullet of the
    /// `Context:` list is one item, in its order; each found tier at most its cap; nothing
    /// hidden is an item; the same vault gives the same pack.
    #[test]
    fn r_3_10_34_a_pack_never_copies_a_notes_content(
        notes in 1usize..25,
        bullets in proptest::collection::vec(
            prop_oneof![
                (0..30usize).prop_map(|n| format!("[[N{n}]]")),
                (0..30usize).prop_map(|n| format!("[[N{n}#Part]] — see part {n}")),
                "[a-z]{1,8}( [a-z]{1,8}){0,3}",
                Just("[[@t-zzzz]]".to_owned()),
                Just("[[.hidden/N1]]".to_owned()),
                Just("[cfg](../.allmend/config.toml)".to_owned()),
            ],
            0..8,
        ),
        links in proptest::collection::vec(0..30usize, 0..5),
        done in proptest::collection::vec(0..30usize, 0..12),
    ) {
        let mut inbox = String::from("---\ntype: project\n---\n# Inbox\n\n## Tasks\n- [ ] Draft the venue shortlist");
        for n in &links {
            let _ = write!(inbox, " [[N{n}]]");
        }
        inbox.push_str(" @id(t-main)\n");
        if !bullets.is_empty() {
            inbox.push_str("  Context:\n");
            for b in &bullets {
                let _ = writeln!(inbox, "    - {b}");
            }
        }
        for (k, n) in done.iter().enumerate() {
            let _ = writeln!(inbox, "- [x] Venue decision {k} @done(2026-11-{:02})\n  Outcome: chose [[N{n}]]", k % 28 + 1);
        }
        let bodies: Vec<(String, String)> = (0..notes).map(|n| (format!("P/N{n}.md"), note_body(n))).collect();
        let mut files: Vec<(&str, &str)> = vec![("P/index.md", inbox.as_str()), (".hidden/N1.md", "# N1\nBODY hidden.\n")];
        files.extend(bodies.iter().map(|(p, t)| (p.as_str(), t.as_str())));
        let (s, _) = session(&files);
        let p = s.get_task_context(&at("P/index.md", 7), &ContextOptions::default()).unwrap();
        prop_assert_eq!(p.items[0].tier, ContextTier::Task);
        for i in &p.items {
            prop_assert!(!i.text.contains("BODY") && !i.text.contains("MORE"), "{:?}", i);
            // R-3.10.34: nothing hidden (a path segment starting with `.`) is ever a link.
            prop_assert!(!hidden(i.path.as_str()), "{:?}", i);
        }
        let attached: Vec<&str> = p.items.iter().filter(|i| i.tier == ContextTier::Attached).map(|i| i.text.as_str()).collect();
        prop_assert_eq!(attached.len(), bullets.len());
        let lines: Vec<Option<u32>> = p.items.iter().filter(|i| i.tier == ContextTier::Attached && i.kind == ContextKind::Text).map(|i| i.line).collect();
        prop_assert!(lines.windows(2).all(|w| w[0] < w[1]));
        let mut per: std::collections::BTreeMap<ContextTier, usize> = std::collections::BTreeMap::new();
        for i in p.items.iter().filter(|i| i.tier.found() && i.reason != ContextReason::Linked) {
            *per.entry(i.tier).or_default() += 1;
        }
        prop_assert!(per.values().all(|n| *n <= CONTEXT_TIER_CAP), "{:?}", per);
        prop_assert_eq!(&s.get_task_context(&at("P/index.md", 7), &ContextOptions::default()).unwrap(), &p);
    }
}

#[test]
fn r_3_10_34_give_writes_the_assignee_id_and_list_in_one_change() {
    // R-3.10.34, R-3.6.85: "Give this to an agent" assigns, gives the task an id and writes
    // the list in one change of the note, so one undo takes it all back.
    let inbox =
        "# Inbox\n- [ ] Draft the venue shortlist\n  Find three venues.\n  - [ ] Check catering\n";
    let (mut s, _) = session(&[
        ("Inbox.md", inbox),
        ("Venue requirements.md", "# Venue requirements\n"),
    ]);
    let give = |links: &[&str], assign: Option<&str>| edit(at("Inbox.md", 2), links, &[], assign);
    let r = s
        .apply_ops(
            &[give(
                &["Venue requirements", "t-zzzz", ""],
                Some("agent:claude"),
            )],
            &APP,
        )
        .unwrap();
    assert_eq!(r.changes.len(), 1);
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[1].starts_with("- [ ] Draft the venue shortlist @assign(agent:claude) @id(t-"),
        "{text}"
    );
    assert_eq!(
        &lines[2..],
        [
            "  Find three venues.",
            "  Context:",
            "    - [[Venue requirements]]",
            "    - [[@t-zzzz]]",
            "  - [ ] Check catering",
        ]
    );
    // The same list again, and the same agent in another case, write nothing.
    let id = r.task.as_ref().unwrap().id.clone();
    let again = edit(
        TaskAddress {
            id: id.clone(),
            ..at("Inbox.md", 2)
        },
        &["[[Venue requirements]]", "[[@t-zzzz]]"],
        &[],
        Some("agent:Claude"),
    );
    assert_eq!(s.apply_ops(&[again], &APP).unwrap().changes.len(), 0);
    // Undo takes all of it back.
    s.undo(r.change.as_ref().unwrap().as_str(), &APP).unwrap();
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, inbox);
    // An entry with no link, and an assignee that is no agent, are refused, nothing written.
    for op in [give(&["[x] no"], None), give(&["A"], Some("sam"))] {
        let e = s.apply_ops(&[op], &APP).unwrap_err();
        assert_eq!(e.code, "invalid");
    }
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, inbox);
}

#[test]
fn r_3_10_34_an_agent_attaching_is_named_and_a_rename_keeps_the_list() {
    // §Q7 (a): agents attach as people do, each write attributed.
    let (mut s, _) = session(&[
        ("Inbox.md", "- [ ] Q @id(t-q001)\n"),
        ("Venue.md", "# Venue\n"),
    ]);
    let claude = Actor::Agent("claude".into());
    s.apply_ops(&[edit(at("Inbox.md", 1), &["Venue"], &[], None)], &claude)
        .unwrap();
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    assert_eq!(
        p.items[1].reason,
        ContextReason::Attached {
            by: Some("agent:claude".into())
        }
    );
    // A rename rewrites the link like any other, so the item still resolves.
    s.apply_ops(
        &[Op::RenameNote {
            path: vp("Venue.md"),
            to: vp("Venues.md"),
        }],
        &APP,
    )
    .unwrap();
    assert!(
        s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("    - [[Venues]]\n")
    );
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    assert_eq!(p.items[1].path.as_str(), "Venues.md");
    assert_eq!(p.items[1].tier, ContextTier::Attached);
}

#[test]
fn r_3_10_34_a_pack_stays_within_its_time_on_a_large_vault() {
    // docs/proposals/context-packs.md §5: a pack for a task in R-3.2.28's 10,000-note vault in
    // under 100 ms warm (a release build; debug builds get 20 times that).
    let slack: u32 = if cfg!(debug_assertions) { 20 } else { 1 };
    let fs = Arc::new(MemoryFs::new());
    for i in 0..10_000 {
        let mut text = format!(
            "# Note {i}\n\nSome text about venue{} and [[Note {}]].\n\n## Tasks\n",
            i % 100,
            (i + 1) % 10_000
        );
        for k in 0..5 {
            let _ = writeln!(text, "- [ ] Task {i}-{k} about the venue{k} shortlist");
        }
        fs.write_atomic(&vp(&format!("area{}/note{i}.md", i % 20)), text.as_bytes())
            .unwrap();
    }
    fs.write_atomic(&vp(crate::vault::CONFIG_PATH), b"name = \"Big\"\n")
        .unwrap();
    let mut s = Session::open("v1", fs, env()).unwrap().with_now(now());
    // The task is in a project with done tasks that have Outcomes, has a `Context:` list of
    // several items, and its note has a history longer than who-attached-it looks back over,
    // so every tier, the history reads among them, runs under the budget.
    let plan = vp("Launch/index.md");
    let write = |s: &mut Session, text: String, actor: &Actor| {
        let expected = s.read_note(&plan).ok().map(|d| d.hash);
        s.apply_ops(
            &[Op::WriteNote {
                vault: "v1".into(),
                path: plan.clone(),
                expected,
                text,
            }],
            actor,
        )
        .unwrap();
    };
    let text = |overview: usize, extra: &str| {
        let mut t = format!(
            "---\ntype: project\n---\n# Launch\n\nOverview {overview}.\n\n## Tasks\n- [ ] Draft the venue shortlist for the station @id(t-plan)\n  See [[Note 7]] and [[Note 8]].\n  Context:\n"
        );
        for k in 9..17 {
            let _ = writeln!(t, "    - [[Note {k}]]");
        }
        t.push_str(extra);
        for k in 1..10 {
            let _ = writeln!(
                t,
                "- [x] Decide part {k} @done(2026-11-{k:02}) @id(t-dp{k:02})\n  Outcome: chose [[Note {}]]",
                100 + k
            );
        }
        t
    };
    let claude = Actor::Agent("claude".into());
    write(&mut s, text(0, ""), &claude);
    for k in 1..=40 {
        write(&mut s, text(k, ""), &APP);
    }
    write(&mut s, text(40, "    - [[Note 17]]\n"), &claude);
    // A month of heavy agent use in the read log, which the related tier reads on every pack
    // (R-3.3.97): 300 note reads a day over many tasks, the project's done tasks among them.
    for day in 0..30 {
        for n in 0..300_i64 {
            let task = if n % 10 == 0 {
                format!("t-dp{:02}", 1 + n % 9)
            } else {
                format!("t-x{:03}", n % 997)
            };
            let read = crate::vault::reads::Read {
                time: NOW
                    - jiff::SignedDuration::from_hours(24 * day)
                    - jiff::SignedDuration::from_secs(n),
                actor: "agent:claude".into(),
                instance: Some("one".into()),
                kind: crate::vault::reads::ReadKind::Note,
                path: Some(format!("area{}/note{}.md", n * 31 % 20, n * 31)),
                id: None,
                task: Some(task),
            };
            crate::vault::reads::record(s.vault.fs().as_ref(), &read).unwrap();
        }
    }
    let address = at("Launch/index.md", 9);
    // Warm: the search index built, as after the app's first search.
    s.get_task_context(&address, &ContextOptions::default())
        .unwrap();
    let start = Instant::now();
    let p = s
        .get_task_context(&address, &ContextOptions::default())
        .unwrap();
    let took = start.elapsed();
    assert!(p.items.iter().any(|i| i.tier == ContextTier::Related));
    assert!(
        p.items
            .iter()
            .any(|i| matches!(i.reason, ContextReason::ReadBySimilar { .. })),
        "the read log's suggestions are in the timed pack"
    );
    assert!(p.items.iter().any(|i| i.tier == ContextTier::Project));
    let attached: Vec<_> = p
        .items
        .iter()
        .filter(|i| i.tier == ContextTier::Attached)
        .map(|i| (i.path.as_str(), i.reason.clone()))
        .collect();
    assert_eq!(attached.len(), 9, "{attached:?}");
    assert!(attached.contains(&(
        "area17/note17.md",
        ContextReason::Attached {
            by: Some("agent:claude".into())
        }
    )));
    assert!(attached.contains(&("area9/note9.md", ContextReason::Attached { by: None })));
    assert!(
        took < Duration::from_millis(100) * slack,
        "the pack took {took:?}"
    );
}

#[test]
fn r_3_1_72_a_list_given_back_as_bare_links_keeps_the_bullets_as_written() {
    // Minimal writes: MCP's `update_task` may give the kept items as bare links; an item with
    // the same link keeps its spelling and its reason, so nothing the person wrote is rewritten.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    - [[Plans/Budget]] — the events line\n";
    let (mut s, _) = session(&[("Inbox.md", text), ("Plans/Budget.md", "# Budget\n")]);
    let task = at("Inbox.md", 1);
    assert_eq!(replace_list(&mut s, &task, &["[[plans/budget]]".into()]), 0);
    replace_list(&mut s, &task, &["[[Plans/Budget]]".into(), "New".into()]);
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)\n  Context:\n    - [[Plans/Budget]] — the events line\n    - [[New]]\n"
    );
    // Give attaching a link the list has, however spelled, writes nothing.
    let r = s
        .apply_ops(&[edit(task, &["[[plans/budget]]", "New"], &[], None)], &APP)
        .unwrap();
    assert_eq!(r.changes.len(), 0);
}

#[test]
fn r_3_1_72_items_given_back_by_path_keep_the_spelling_written_by_title() {
    // Minimal writes, R-3.1.72: the app names a note by its path and a file by its path; an
    // item written by title, or as a markdown link relative to its note, that names the same
    // note or file keeps its spelling and its reason, and taking it off by that path takes it off.
    let text = "- [ ] Pick a CMS @id(t-cms1)\n  Context:\n    - [[Budget 2027#events]] — the numbers we agreed on\n    - [plan](../attachments/plan.pdf) — the plan\n";
    let (mut s, fs) = session(&[
        ("Work/Inbox.md", text),
        (
            "Plans/Budget 2027.md",
            "# Budget 2027\n## Events\nVenues.\n",
        ),
    ]);
    fs.write_atomic(&vp("attachments/plan.pdf"), b"%PDF")
        .unwrap();
    s.refresh().unwrap();
    let task = at("Work/Inbox.md", 1);
    let by_path = ["[[Plans/Budget 2027#Events]]", "[[attachments/plan.pdf]]"];
    let links: Vec<String> = by_path.map(str::to_owned).to_vec();
    assert_eq!(replace_list(&mut s, &task, &links), 0);
    let r = s
        .apply_ops(
            &[edit(task.clone(), &by_path, &[], Some("agent:claude"))],
            &APP,
        )
        .unwrap();
    assert_eq!(r.changes.len(), 1);
    let after = s.read_note(&vp("Work/Inbox.md")).unwrap().text;
    assert!(after.ends_with("  Context:\n    - [[Budget 2027#events]] — the numbers we agreed on\n    - [plan](../attachments/plan.pdf) — the plan\n"), "{after}");
    s.apply_ops(
        &[edit(task, &[], &["[[attachments/plan.pdf]]"], None)],
        &APP,
    )
    .unwrap();
    let after = s.read_note(&vp("Work/Inbox.md")).unwrap().text;
    assert!(
        after.ends_with("  Context:\n    - [[Budget 2027#events]] — the numbers we agreed on\n"),
        "{after}"
    );
}

#[test]
fn r_3_1_72_a_bullet_without_a_link_survives_an_edit_of_the_list() {
    // R-3.1.72: a bullet without a link attaches nothing and is kept as written. The CLI's
    // `--context` and MCP's `update_task` give it back exactly as `get_task` read it.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    - just words\n    - https://example.com\n    - [[A]]\n";
    let (mut s, _) = session(&[("Inbox.md", text), ("A.md", "# A\n"), ("B.md", "# B\n")]);
    let links: Vec<String> = ["just words", "https://example.com", "[[A]]", "B", " "]
        .map(str::to_owned)
        .to_vec();
    replace_list(&mut s, &at("Inbox.md", 1), &links);
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)\n  Context:\n    - just words\n    - https://example.com\n    - [[A]]\n    - [[B]]\n"
    );
}

#[test]
fn r_3_6_85_give_keeps_every_bullet_the_dialog_never_showed() {
    // Regression (R-3.6.85, decision 2026-11-30-give-and-edit-context-send-what-to-add-and-remove):
    // Give and Edit context sent the whole list built from the pack's items, so a bullet the pack
    // never shows (one without a link, a link that resolves to nothing) was deleted. Now they
    // send only what to attach and what to take off: those bullets stay byte for byte, their
    // markers, indentation and spacing too, while a removed one goes and an added one is appended.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    * ask Sam first  \n    - [[Gone note]] — was the plan\n      - [[A]] — the brief\n    - [[B]]\n  - [ ] Sub\n";
    let (mut s, _) = session(&[
        ("Inbox.md", text),
        ("A.md", "# A\n"),
        ("B.md", "# B\n"),
        ("C.md", "# C\n"),
    ]);
    let r = s
        .apply_ops(
            &[edit(
                at("Inbox.md", 1),
                &["[[A]]", "[[C]]"],
                &["[[B]]"],
                Some("agent:claude"),
            )],
            &APP,
        )
        .unwrap();
    assert_eq!(r.changes.len(), 1);
    let after = s.read_note(&vp("Inbox.md")).unwrap().text;
    let lines: Vec<&str> = after.lines().collect();
    assert!(
        lines[0].starts_with("- [ ] Q @assign(agent:claude)"),
        "{after}"
    );
    assert_eq!(
        &lines[1..],
        [
            "  Context:",
            "    * ask Sam first  ",
            "    - [[Gone note]] — was the plan",
            "      - [[A]] — the brief",
            "    - [[C]]",
            "  - [ ] Sub",
        ],
        "{after}"
    );
    // Nothing to attach and nothing to take off writes nothing.
    let r = s
        .apply_ops(&[edit(at("Inbox.md", 1), &["[[A]]"], &[], None)], &APP)
        .unwrap();
    assert_eq!(r.changes.len(), 0);
}

#[test]
fn r_3_6_85_removing_an_item_takes_off_the_bullet_that_brought_it() {
    // The pack reads `[[A#No such heading]]` as the whole note A, which the dialog removes as
    // `[[A]]`: that takes the bullet off; a section A has stays.
    let text = "- [ ] Q @id(t-q001)
  Context:
    - [[A#No such heading]] — why
    - [[A#Part]]
";
    let (mut s, _) = session(&[
        ("Inbox.md", text),
        (
            "Notes/A.md",
            "# A
## Part
x
",
        ),
    ]);
    s.apply_ops(
        &[edit(at("Inbox.md", 1), &[], &["[[Notes/A]]"], None)],
        &APP,
    )
    .unwrap();
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)
  Context:
    - [[A#Part]]
"
    );
}

#[test]
fn r_3_1_72_a_link_named_like_an_unlinked_bullet_is_attached() {
    // Review question delta2#1 (assumed 2026-11-30): only an exact as-written match keeps a
    // bullet without a link; `[[Budget]]` with a bullet `Budget` in the list is a new link, so
    // attaching the note the bullet names works once the note exists. Without the fix the op
    // wrote nothing and the note was never attached.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    - Budget\n";
    let (mut s, _) = session(&[("Inbox.md", text), ("Budget.md", "# Budget\n")]);
    // As the CLI's `--context "[[Budget]]"` gives it: the list as read, the link appended.
    let links =
        crate::format::context_entries_with(&["Budget".into()], &["[[Budget]]".into()], &[]);
    assert_eq!(replace_list(&mut s, &at("Inbox.md", 1), &links), 1);
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)\n  Context:\n    - Budget\n    - [[Budget]]\n"
    );
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    assert!(
        p.items
            .iter()
            .any(|i| i.tier == ContextTier::Attached && i.path.as_str() == "Budget.md")
    );
    // The link alone, as MCP's `update_task` may give it: the bullet goes, the link stays.
    replace_list(&mut s, &at("Inbox.md", 1), &["[[Budget]]".into()]);
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)\n  Context:\n    - [[Budget]]\n"
    );
    // Give's `add` of `[[Budget]]` with a bullet `Budget` attaches the note too, and its
    // `remove` of `[[Budget]]` leaves the bullet `Budget` alone.
    let (mut s, _) = session(&[("Inbox.md", text), ("Budget.md", "# Budget\n")]);
    s.apply_ops(&[edit(at("Inbox.md", 1), &["[[Budget]]"], &[], None)], &APP)
        .unwrap();
    s.apply_ops(&[edit(at("Inbox.md", 1), &[], &["[[Budget]]"], None)], &APP)
        .unwrap();
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, text);
}

#[test]
fn r_3_1_72_two_spellings_of_one_note_given_back_write_the_bullet_once() {
    // R-3.1.72 "each link once": the CLI's `--context` and MCP's `update_task` give the list
    // back with a path-form link appended; both name the item written by title, which is kept
    // as written once, not twice.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    - [[Budget 2027]] — why\n";
    let (mut s, _) = session(&[("Inbox.md", text), ("Plans/Budget 2027.md", "# Budget\n")]);
    let links = ["[[Budget 2027]]".into(), "[[Plans/Budget 2027]]".into()];
    assert_eq!(replace_list(&mut s, &at("Inbox.md", 1), &links), 0);
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, text);
}

#[test]
fn r_3_6_85_give_to_the_assignee_already_there_gives_the_task_an_id() {
    // app-ui#1: a task already `@assign(agent:scout)` without an `@id`, given to scout with no
    // change to its list, still gets an `@id`, so the ready prompt can name it. Without the fix
    // nothing was written and Give ended silently.
    let text = "- [ ] Sort the newsletter @assign(agent:scout)\n";
    let (mut s, _) = session(&[("Inbox.md", text)]);
    let r = s
        .apply_ops(
            &[edit(at("Inbox.md", 1), &[], &[], Some("agent:scout"))],
            &APP,
        )
        .unwrap();
    assert_eq!(r.changes.len(), 1);
    let id = r.task.and_then(|t| t.id).expect("an id");
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        format!("- [ ] Sort the newsletter @assign(agent:scout) @id({id})\n")
    );
    // With its id, the same Give again writes nothing.
    let again = s
        .apply_ops(
            &[edit(at("Inbox.md", 1), &[], &[], Some("agent:scout"))],
            &APP,
        )
        .unwrap();
    assert_eq!(again.changes.len(), 0);
}

#[test]
fn r_3_1_72_a_heading_the_note_lacks_keeps_its_own_bullet_when_given_back() {
    // Never lose an edit; decision 2026-11-30-give-and-edit-context-send-what-to-add-and-remove:
    // `[[Budget#Missing]]` resolves to Budget's note (it has no such heading), as `[[Budget]]`
    // does. Given back as read, in either order, each bullet keeps its own line; without the fix
    // the second one matched the first's bullet and was deleted with its reason.
    for text in [
        "- [ ] Q @id(t-q001)\n  Context:\n    - [[Budget]]\n    - [[Budget#Missing]] — why\n",
        "- [ ] Q @id(t-q001)\n  Context:\n    - [[Budget#Missing]] — why\n    - [[Budget]]\n",
    ] {
        let (mut s, _) = session(&[("Inbox.md", text), ("Budget.md", "# Budget\n")]);
        let task = at("Inbox.md", 1);
        // The entries as MCP's `get_task` reads them, each bullet as written.
        let read: Vec<String> = text
            .lines()
            .filter_map(|l| l.strip_prefix("    - "))
            .map(str::to_owned)
            .collect();
        assert_eq!(read.len(), 2);
        assert_eq!(replace_list(&mut s, &task, &read), 0, "{text}");
        assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, text);
    }
}

/// A context bullet for the property test: one with a link, one without, one whose link
/// resolves to nothing, each with an optional reason and any of the three markers.
fn bullet() -> impl Strategy<Value = (String, String)> {
    (
        prop_oneof![
            (0..4u8).prop_map(|n| format!("[[N{n}]]")),
            "[a-z]{1,8}( [a-z]{1,8})?",
            (0..4u8).prop_map(|n| format!("[[Missing {n}]]")),
        ],
        proptest::option::of("[a-z ]{1,10}"),
        prop_oneof![Just("-"), Just("*"), Just("+")],
    )
        .prop_map(|(entry, why, marker)| {
            let entry = why.map_or(entry.clone(), |w| format!("{entry} — {}", w.trim()));
            let entry = entry.trim().to_owned();
            (format!("    {marker} {entry}"), entry)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Never lose an edit (R-3.6.85): whatever the list holds, Give with some bullets taken off
    /// and some links attached keeps every other bullet's line exactly as it was, in order.
    #[test]
    fn r_3_6_85_give_keeps_every_bullet_not_taken_off(
        bullets in proptest::collection::vec(bullet(), 1..6),
        off in proptest::collection::vec(any::<bool>(), 6),
        add in proptest::collection::vec(0..6u8, 0..3),
    ) {
        let lines: Vec<&str> = bullets.iter().map(|(l, _)| l.as_str()).collect();
        let text = format!("- [ ] Q @id(t-q001)\n  Context:\n{}\n", lines.join("\n"));
        let notes: Vec<(String, String)> =
            (0..6).map(|n| (format!("N{n}.md"), format!("# N{n}\n"))).collect();
        let mut files: Vec<(&str, &str)> = vec![("Inbox.md", &text)];
        files.extend(notes.iter().map(|(p, t)| (p.as_str(), t.as_str())));
        let (mut s, _) = session(&files);
        // Taken off: the dialog removes items by their link, as the app names them.
        let removed: Vec<String> = bullets
            .iter()
            .zip(&off)
            .filter(|(_, o)| **o)
            .filter_map(|((_, e), _)| crate::format::entry_link(e).map(|l| format!("[[{}]]", l.target)))
            .collect();
        let added: Vec<String> = add.iter().map(|n| format!("[[N{n}]]")).collect();
        let op = Op::SetContext {
            task: at("Inbox.md", 1),
            add: added,
            add_text: Vec::new(),
            remove: removed.clone(),
            assign: None,
        };
        s.apply_ops(&[op], &APP).unwrap();
        let after = s.read_note(&vp("Inbox.md")).unwrap().text;
        let after_lines: Vec<&str> = after.lines().collect();
        let named = |e: &str| {
            crate::format::entry_link(e).is_some_and(|l| removed.contains(&format!("[[{}]]", l.target)))
        };
        // Every bullet not taken off is there exactly as written, byte for byte, in its order.
        let mut rest = after_lines.iter();
        for (line, _) in bullets.iter().filter(|(_, e)| !named(e)) {
            prop_assert!(rest.any(|l| l == line), "{line:?} lost or changed in\n{after}");
        }
    }
}

/// Whether a vault path has a hidden segment (one starting with `.`, R-3.10.34).
fn hidden(path: &str) -> bool {
    path.split('/').any(|s| s.starts_with('.'))
}

#[test]
fn r_3_10_34_a_blockers_choices_links_here_files_and_nothing_hidden() {
    // R-3.10.34 (vault-core-session#1): a blocker's text is its Outcome and its ticked options as
    // `Outcome: …` and `Chosen: …` lines, in order; what links to the task is in the linked tier
    // as "links to the task" (the task's own link to itself left out); a file, attached or
    // linked, is a `file` item; nothing hidden (`.allmend/`, `.hidden/`) is ever a link.
    let main = "- [ ] Main @blocked-by(t-blk1) @id(t-main)\n  See [[@t-main]], [plan](plan.pdf), [[.hidden/Secret]], [cfg](.allmend/config.toml) and [h](.hidden/a.pdf).\n  Context:\n    - [brief](brief.pdf) — the brief\n    - [[.hidden/Secret]]\n    - [h](.hidden/a.pdf)\n- [ ] Pick a venue @id(t-blk1)\n  Outcome: the hall\n  - [x] Hall\n  - [ ] Barn\n  - [x] Garden\n- [ ] Follow up on [[@t-main]]\n";
    let (mut s, fs) = session(&[
        ("Inbox.md", main),
        ("Notes.md", "# Notes\nAbout [[@t-main]].\n"),
        (".hidden/Secret.md", "# Secret\n"),
    ]);
    for f in ["plan.pdf", "brief.pdf", ".hidden/a.pdf"] {
        fs.write_atomic(&vp(f), b"%PDF").unwrap();
    }
    s.refresh().unwrap();
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    let got: Vec<(ContextTier, ContextKind, &str, ContextReason, &str)> = p
        .items
        .iter()
        .filter(|i| i.tier != ContextTier::Task && i.tier != ContextTier::Recent)
        .map(|i| {
            (
                i.tier,
                i.kind,
                i.name.as_str(),
                i.reason.clone(),
                i.text.as_str(),
            )
        })
        .collect();
    let attached = ContextReason::Attached {
        by: Some("app".into()),
    };
    assert_eq!(
        got,
        [
            (
                ContextTier::Attached,
                ContextKind::File,
                "brief.pdf",
                attached.clone(),
                "the brief"
            ),
            (
                ContextTier::Attached,
                ContextKind::Text,
                "Inbox.md:5",
                attached.clone(),
                "[[.hidden/Secret]]"
            ),
            (
                ContextTier::Attached,
                ContextKind::Text,
                "Inbox.md:6",
                attached,
                "[h](.hidden/a.pdf)"
            ),
            (
                ContextTier::Answers,
                ContextKind::Task,
                "t-blk1",
                ContextReason::Blocker,
                "Outcome: the hall\nChosen: Hall\nChosen: Garden"
            ),
            (
                ContextTier::Linked,
                ContextKind::File,
                "plan.pdf",
                ContextReason::Linked,
                ""
            ),
            (
                ContextTier::Linked,
                ContextKind::Task,
                "Inbox.md:12",
                ContextReason::LinksHere,
                ""
            ),
            (
                ContextTier::Linked,
                ContextKind::Note,
                "Notes.md",
                ContextReason::LinksHere,
                ""
            ),
        ]
    );
    assert!(p.items.iter().all(|i| !hidden(i.path.as_str())), "{p:?}");
}

#[test]
fn r_3_10_34_exclude_takes_a_path_starting_with_at_as_given() {
    // R-3.10.34, R-3.3.89 (vault-core-session#2): the name the pack gives is given back as it
    // is, so a note under `@Inbox/` is left out by its name; a task id may still be given as
    // `@t-…`. Without the fix the leading `@` was taken off every name and the note stayed.
    let (s, _) = session(&[
        ("Inbox.md", "- [ ] Draft the venue shortlist @id(t-main)\n"),
        ("@Inbox/Venue.md", "# Venue\nThe venue shortlist.\n"),
        (
            "Done.md",
            "- [x] Venue shortlist drafted @id(t-old1)\n  Outcome: kept\n",
        ),
    ]);
    let get = |exclude: &[&str]| {
        s.get_task_context(
            &at("Inbox.md", 1),
            &ContextOptions {
                exclude: exclude.iter().map(|e| (*e).to_owned()).collect(),
                ..ContextOptions::default()
            },
        )
        .unwrap()
    };
    let names = |p: &ContextPack| -> Vec<String> {
        p.items
            .iter()
            .filter(|i| i.tier == ContextTier::Related)
            .map(|i| i.name.clone())
            .collect()
    };
    let all = names(&get(&[]));
    assert!(all.contains(&"@Inbox/Venue.md".to_owned()), "{all:?}");
    assert!(all.contains(&"t-old1".to_owned()), "{all:?}");
    assert!(!names(&get(&["@Inbox/Venue.md"])).contains(&"@Inbox/Venue.md".to_owned()));
    assert!(!names(&get(&["@t-old1"])).contains(&"t-old1".to_owned()));
    // The path without its `@` names nothing.
    assert_eq!(names(&get(&["Inbox/Venue.md"])), all);
}

#[test]
fn r_3_10_34_a_heading_is_matched_as_names_are_folded() {
    // vault-core-session#3: the pack reads a link's heading as the list's edits do (NFC, then
    // lower case): `[[Notes#Café]]` typed in NFC names the heading an editor saved in NFD, so
    // the item is that section, and removing it as the section takes off its bullet.
    let text = "- [ ] Q @id(t-q001)\n  Context:\n    - [[Notes#Café]]\n";
    let (mut s, _) = session(&[
        ("Inbox.md", text),
        ("Notes.md", "# Notes\n## Cafe\u{301}\nx\n"),
    ]);
    let p = s
        .get_task_context(&at("Inbox.md", 1), &ContextOptions::default())
        .unwrap();
    assert_eq!(p.items[1].heading.as_deref(), Some("Café"));
    assert_eq!(p.items[1].name, "Notes.md#Café");
    // The whole note names another item: the bullet stays.
    s.apply_ops(&[edit(at("Inbox.md", 1), &[], &["[[Notes]]"], None)], &APP)
        .unwrap();
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, text);
    s.apply_ops(
        &[edit(at("Inbox.md", 1), &[], &["[[Notes#Café]]"], None)],
        &APP,
    )
    .unwrap();
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "- [ ] Q @id(t-q001)\n"
    );
}

#[test]
fn r_3_6_85_add_a_note_checks_a_text_as_set_context_writes_it() {
    // Review question app-ui#2 (assumed 2026-11-30, not confirmed): "Add a note for the agent"
    // asks the core before listing a text; each verdict is `format::context_text`'s.
    use crate::session::api::ContextTextCheck as C;
    let check = crate::session::context_text_check;
    let text = |t: &str| C::Text { text: t.to_owned() };
    assert_eq!(check("  Ask Sam first "), text("Ask Sam first"));
    assert_eq!(check("- Ask Sam"), text("Ask Sam"));
    assert_eq!(check("See [[Budget]] first"), text("See [[Budget]] first"));
    assert_eq!(check(""), C::Empty);
    assert_eq!(check("   "), C::Empty);
    assert_eq!(check("-"), C::Empty);
    assert_eq!(check("- * +"), C::Empty);
    assert_eq!(check("[[Budget]] has the numbers"), C::Link);
    assert_eq!(check("[[@t-q001]] first"), C::Link);
    assert_eq!(check("[the plan](Plan.md)"), C::Link);
    assert_eq!(check("[ ] a box"), C::Markdown);
    assert_eq!(check("[x] done"), C::Markdown);
    assert_eq!(check("> a quote"), C::Markdown);
    assert_eq!(check("# Plan"), C::Markdown);
    assert_eq!(check("two\nlines"), C::LineBreak);
    assert_eq!(check("two\rlines"), C::LineBreak);
    assert_eq!(
        serde_json::to_value(text("x")).unwrap(),
        serde_json::json!({ "kind": "text", "text": "x" })
    );
    assert_eq!(
        serde_json::to_value(C::LineBreak).unwrap(),
        serde_json::json!({ "kind": "line_break" })
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The check and the write agree (R-3.6.85): a text checked `text` is written as exactly that
    /// bullet; `empty` writes nothing; every refusal is a refusal of `set_context` too, nothing
    /// written.
    #[test]
    fn r_3_6_85_the_check_agrees_with_what_set_context_writes(
        raw in prop_oneof![
            "[-*+ >#\\[\\]x()a-z@!\n]{0,12}",
            "[a-z ]{1,8}",
            Just("[[A]] b".to_owned()),
        ],
    ) {
        use crate::session::api::ContextTextCheck as C;
        let before = "- [ ] Q @id(t-q001)\n";
        let (mut s, _) = session(&[("Inbox.md", before), ("A.md", "# A\n")]);
        let op = Op::SetContext {
            task: at("Inbox.md", 1),
            add: Vec::new(),
            add_text: vec![raw.clone()],
            remove: Vec::new(),
            assign: None,
        };
        let written = s.apply_ops(&[op], &APP);
        let after = s.read_note(&vp("Inbox.md")).unwrap().text;
        match crate::session::context_text_check(&raw) {
            C::Text { text } => {
                prop_assert!(written.is_ok());
                prop_assert_eq!(after, format!("{before}  Context:\n    - {text}\n"));
            }
            C::Empty => {
                prop_assert_eq!(written.unwrap().changes.len(), 0);
                prop_assert_eq!(after, before);
            }
            C::Link | C::Markdown | C::LineBreak => {
                prop_assert_eq!(written.unwrap_err().code, "invalid");
                prop_assert_eq!(after, before);
            }
        }
    }
}

#[test]
fn r_3_10_34_context_reasons_are_the_app_s() {
    // Every `ContextReason` as it crosses to the app is in types.ts's `ContextReason`, and no
    // more (review finding vault-core-session#1). The match makes a new variant fail to compile
    // until it is listed here.
    let project = || "Website".to_owned();
    let all = [
        ContextReason::Task,
        ContextReason::Attached { by: None },
        ContextReason::Blocker,
        ContextReason::BlockerNote,
        ContextReason::Linked,
        ContextReason::LinksHere,
        ContextReason::ProjectOverview { project: project() },
        ContextReason::ProjectDecision { project: project() },
        ContextReason::ProjectOutcome { project: project() },
        ContextReason::Parent,
        ContextReason::Sibling,
        ContextReason::Waiting,
        ContextReason::ReadBySimilar { tasks: 2 },
        ContextReason::Matches { words: Vec::new() },
        ContextReason::Changed,
        ContextReason::Rules,
    ];
    for r in &all {
        match r {
            ContextReason::Task
            | ContextReason::Attached { .. }
            | ContextReason::Blocker
            | ContextReason::BlockerNote
            | ContextReason::Linked
            | ContextReason::LinksHere
            | ContextReason::ProjectOverview { .. }
            | ContextReason::ProjectDecision { .. }
            | ContextReason::ProjectOutcome { .. }
            | ContextReason::Parent
            | ContextReason::Sibling
            | ContextReason::Waiting
            | ContextReason::ReadBySimilar { .. }
            | ContextReason::Matches { .. }
            | ContextReason::Changed
            | ContextReason::Rules => {}
        }
    }
    let mut kinds: Vec<String> = all
        .iter()
        .map(|r| {
            serde_json::to_value(r).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    kinds.sort();
    assert_eq!(kinds, app_union_kinds("ContextReason"));
    // The count crosses as a number, under the name the app reads.
    assert_eq!(
        serde_json::to_value(ContextReason::ReadBySimilar { tasks: 2 }).unwrap(),
        serde_json::json!({ "kind": "readBySimilar", "tasks": 2 })
    );
}
