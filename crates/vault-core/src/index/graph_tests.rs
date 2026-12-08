// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests of the link graph and the task counters (R-3.2.36 to R-3.2.38): incremental counters
//! equal a full recount after any sequence of edits, the graph's answers stay within their
//! bounds and name only nodes they hold, and a scale benchmark at the insights decision's sizes.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use super::*;
use crate::model::{LinkKind, TaskStatus};
use crate::query::TaskView;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;
use std::time::{Duration, Instant};

fn vp(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn config() -> IndexConfig {
    IndexConfig {
        vault: "Personal".into(),
        bookmarks: Some(vp("Bookmarks.md")),
        ..IndexConfig::default()
    }
}

/// An index of `files`, built as a vault is opened.
fn index(files: &[(&str, &str)]) -> Index {
    let mut ix = Index::new(config());
    ix.bulk(|ix| {
        for (p, c) in files {
            ix.upsert(vp(p), *c);
        }
    });
    ix
}

/// What the graph's counters must be, recounted from every note's resolved links.
#[derive(Debug, Default, PartialEq, Eq)]
struct Recount {
    inbound: BTreeMap<VaultPath, u32>,
    outbound: BTreeMap<VaultPath, u32>,
    broken: BTreeSet<(VaultPath, usize)>,
    orphans: BTreeSet<VaultPath>,
    edges: usize,
}

/// Templates are no part of the graph (R-3.2.36): no node, their links no edges, a link to one
/// neither an edge nor broken.
fn recount(ix: &Index) -> Recount {
    let bookmarks = ix.config().bookmarks.as_ref().map(VaultPath::case_key);
    let mut r = Recount::default();
    for p in ix.paths().filter(|p| !ix.is_template(p)) {
        if bookmarks.as_deref() == Some(p.case_key().as_str()) {
            continue;
        }
        for (i, l) in ix.links_from(p).into_iter().enumerate() {
            if l.kind == LinkKind::External {
                continue;
            }
            match l.resolved {
                None => {
                    r.broken.insert((p.clone(), i));
                }
                Some(LinkTarget::Note(q) | LinkTarget::Task(q, _) | LinkTarget::File(q)) => {
                    if &q != p && !ix.is_template(&q) {
                        *r.inbound.entry(q).or_default() += 1;
                        *r.outbound.entry(p.clone()).or_default() += 1;
                        r.edges += 1;
                    }
                }
            }
        }
    }
    for p in ix.paths().filter(|p| !ix.is_template(p)) {
        let linked = r.inbound.contains_key(p) || r.outbound.contains_key(p);
        if !linked && bookmarks.as_deref() != Some(p.case_key().as_str()) {
            r.orphans.insert(p.clone());
        }
    }
    r
}

/// The graph's counters as the index answers them.
fn counted(ix: &Index) -> Recount {
    let mut r = Recount::default();
    for p in ix.paths() {
        let (i, o) = ix.link_degree(p);
        if i > 0 {
            r.inbound.insert(p.clone(), i);
        }
        if o > 0 {
            r.outbound.insert(p.clone(), o);
        }
    }
    r.broken = ix.broken_after(None).map(|b| (b.source, b.link)).collect();
    r.orphans = ix.orphans_after(None).cloned().collect();
    r.edges = ix.graph_counts().links;
    // The graph's notes are exactly the notes that are no template.
    let notes: Vec<&VaultPath> = ix.graph_notes().collect();
    let expected: Vec<&VaultPath> = ix.paths().filter(|p| !ix.is_template(p)).collect();
    assert_eq!(notes, expected, "the graph's notes");
    assert_eq!(ix.graph_counts().notes, expected.len());
    r
}

/// The task counters recounted from every task of the vault.
fn task_recount(ix: &Index, today: Date, zone: &TimeZone) -> (TaskTotals, Vec<(Date, u32)>) {
    let mut t = TaskTotals::default();
    let from = date(2026, 11, 1);
    let mut days: BTreeMap<Date, u32> = BTreeMap::new();
    let mut d = from;
    while d <= today {
        days.insert(d, 0);
        d = d.tomorrow().unwrap();
    }
    for task in ix.tasks().map(|x| x.in_zone(zone)) {
        match task.status() {
            TaskStatus::Open => {
                t.open += 1;
                if task.due_local().is_some_and(|(d, _)| d < today) {
                    t.overdue += 1;
                }
            }
            TaskStatus::Done => {
                t.done += 1;
                if let Some(slot) = task.done_local().and_then(|(d, _)| days.get_mut(&d)) {
                    *slot += 1;
                }
            }
            TaskStatus::Cancelled => t.cancelled += 1,
        }
    }
    (t, days.into_iter().collect())
}

const PATHS: &[&str] = &[
    "Plan.md",
    "plan.md",
    "notes/Spec.md",
    "notes/A.md",
    "notes/b.MD",
    "projects/web/index.md",
    "templates/Meeting.md",
    "Templates/x/Daily.md",
    "Bookmarks.md",
    "daily/2026-11-25.md",
];

const LINES: &[&str] = &[
    "- [ ] Draft [[Spec]] @due(2026-11-20) @id(t-aaaa)\n",
    "- [x] Shipped [[Plan]] @done(2026-11-24T23:30Z) @id(t-bbbb)\n",
    "- [x] Old @done(2026-11-03)\n",
    "- [-] Dropped @id(t-cccc)\n",
    "- [ ] Waits @blocked-by(t-aaaa) @due(2026-11-25T23:30+02:00)\n",
    "- [x] Far east @done(2026-11-25T00:30+14:00)\n",
    "- [ ] Far east @due(2026-11-25T00:30+14:00)\n",
    "- [x] Far west @done(2026-11-23T23:30-11:00)\n",
    "- [ ] Points at [[@t-aaaa]] and [[@t-bbbb]] and [[@t-gone]]\n",
    "See [a](../notes/A.md), [b](notes/b), [[notes/b.md]] and [[Nowhere]].\n",
    "Title link [[Landing page]] and self [[#Section]], out <https://example.com>.\n",
    "[[Meeting]] [[Daily]] [[plan]] [[Bookmarks]]\n",
    "## Section\n",
];

fn arb_content() -> impl Strategy<Value = String> {
    let front = prop::sample::select(vec![
        "",
        "---\ntype: procedure\n---\n",
        "---\ntype: project\nkey: web\n---\n",
        "---\ntags: [work]\n---\n",
    ]);
    let title = prop::sample::select(vec!["", "# Landing page\n", "# Spec\n", "# Plan\n"]);
    let body = prop::collection::vec(prop::sample::select(LINES.to_vec()), 0..6);
    (front, title, body).prop_map(|(front, title, body)| [front, title, &body.concat()].concat())
}

#[derive(Debug, Clone)]
enum Edit {
    Write(usize, String),
    Remove(usize),
    Rename(usize, usize),
    Templates(&'static str),
    Bookmarks(Option<&'static str>),
}

fn arb_edit() -> impl Strategy<Value = Edit> {
    let n = PATHS.len();
    prop_oneof![
        4 => (0..n, arb_content()).prop_map(|(p, c)| Edit::Write(p, c)),
        1 => (0..n).prop_map(Edit::Remove),
        1 => (0..n, 0..n).prop_map(|(a, b)| Edit::Rename(a, b)),
        1 => prop::sample::select(vec!["templates", "notes", "nothing-here"]).prop_map(Edit::Templates),
        1 => prop::sample::select(vec![Some("Bookmarks.md"), Some("plan.md"), None]).prop_map(Edit::Bookmarks),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// R-3.2.36, R-3.2.38, R-3.2.19: after any sequence of creates, edits, renames, removes,
    /// template and procedure flag changes and bookmarks moves, the incrementally kept link
    /// counters and task counters equal a fresh build's and a recount from every resolved link
    /// and every task.
    #[test]
    fn r_3_2_36_incremental_counters_equal_a_full_recount(
        edits in prop::collection::vec(arb_edit(), 0..24),
    ) {
        let mut ix = Index::new(config());
        let mut files: BTreeMap<VaultPath, String> = BTreeMap::new();
        for e in edits {
            match e {
                Edit::Write(p, c) => {
                    ix.upsert(vp(PATHS[p]), c.clone());
                    files.insert(vp(PATHS[p]), c);
                }
                Edit::Remove(p) => {
                    ix.remove(&vp(PATHS[p]));
                    files.remove(&vp(PATHS[p]));
                }
                Edit::Rename(a, b) => {
                    let (from, to) = (vp(PATHS[a]), vp(PATHS[b]));
                    if from != to && files.contains_key(&from) && !files.contains_key(&to) {
                        ix.rename(&from, to.clone());
                        let c = files.remove(&from).unwrap();
                        files.insert(to, c);
                    }
                }
                Edit::Templates(dir) => {
                    ix.set_config(IndexConfig { templates_dir: dir.into(), ..ix.config().clone() });
                }
                Edit::Bookmarks(b) => {
                    ix.set_config(IndexConfig { bookmarks: b.map(vp), ..ix.config().clone() });
                }
            }
            prop_assert_eq!(counted(&ix), recount(&ix));
        }
        let fresh = Index::build(ix.config().clone(), files.clone());
        prop_assert_eq!(&ix, &fresh);
        for zone in ["Europe/Paris", "Pacific/Pago_Pago", "Pacific/Kiritimati"] {
            let zone = TimeZone::get(zone).unwrap();
            for today in [date(2026, 11, 24), date(2026, 11, 25)] {
                let (totals, days) = task_recount(&ix, today, &zone);
                prop_assert_eq!(ix.task_totals(today, &zone), totals);
                prop_assert_eq!(ix.done_per_day(date(2026, 11, 1), today, &zone), days);
            }
        }
        // From the cache too.
        let cached = Index::from_cache(&ix.to_cache().unwrap(), ix.config().clone()).unwrap();
        prop_assert_eq!(counted(&cached), recount(&ix));
    }

    /// R-3.2.37: a neighbourhood holds the centre first, at most `max_nodes` nodes, none deeper
    /// than asked, counts its whole reach as matched whatever the bound, every edge between two of its nodes, and every link between two of its notes
    /// as an edge; an overview's edges name its nodes, and its notes and clusters stand for
    /// exactly the notes its filter covers.
    #[test]
    fn r_3_2_37_graph_answers_stay_within_their_bounds(
        files in prop::collection::btree_map(prop::sample::select(PATHS.to_vec()), arb_content(), 1..PATHS.len()),
        depth in 1u8..=3,
        max_nodes in 1usize..8,
        tasks in any::<bool>(),
        folder in prop::sample::select(vec![None, Some("notes"), Some("NOTES/"), Some("templates")]),
    ) {
        let ix = Index::build(config(), files.iter().map(|(p, c)| (vp(p), c.clone())));
        for centre in ix.paths() {
            let g = ix.neighbourhood(centre, depth, max_nodes, tasks).unwrap();
            prop_assert!(g.nodes.len() <= max_nodes);
            prop_assert_eq!(&g.nodes[0].path, centre);
            // R-3.2.36: no template but a template centre is a node, and a template centre is
            // the only one, with no edges.
            if ix.is_template(centre) {
                prop_assert_eq!(g.nodes.len(), 1);
                prop_assert!(g.edges.is_empty());
                prop_assert_eq!(g.matched, 1);
            }
            prop_assert!(g.nodes.iter().skip(1).all(|n| !ix.is_template(&n.path)));
            prop_assert!(g.nodes.iter().all(|n| n.depth <= depth));
            // `matched` is the reach before any bound: the same with no bound at all.
            let whole = ix.neighbourhood(centre, depth, usize::MAX, false).unwrap();
            prop_assert_eq!(g.matched, whole.matched);
            // A ring's next ring is the same by scan or by lookup.
            let all: Vec<&VaultPath> = ix.paths().collect();
            for ring in [vec![centre], all.clone(), all.iter().copied().step_by(2).collect()] {
                let [by_scan, by_lookup] = [true, false].map(|scan| {
                    let mut reached: HashSet<&VaultPath> = ring.iter().copied().collect();
                    let mut next = ix.next_ring(&ring, &mut reached, scan);
                    next.sort();
                    (next, reached.into_iter().collect::<BTreeSet<_>>())
                });
                prop_assert_eq!(by_scan, by_lookup);
            }
            for e in &g.edges {
                prop_assert!(e.from < g.nodes.len() && e.to < g.nodes.len() && e.from != e.to);
            }
            // Backlinks mirror links: every link between two of its notes is an edge.
            let notes: BTreeMap<&VaultPath, usize> = g.nodes.iter().enumerate()
                .filter(|(_, n)| n.kind == GraphNodeKind::Note)
                .map(|(i, n)| (&n.path, i))
                .collect();
            for (p, &from) in &notes {
                for l in ix.links_from(p) {
                    let Some(LinkTarget::Note(q) | LinkTarget::Task(q, _)) = l.resolved else { continue };
                    if ix.config().bookmarks.as_ref().is_some_and(|b| b.case_key() == p.case_key())
                        || ix.is_template(p)
                    {
                        continue;
                    }
                    if let Some(&to) = notes.get(&q).filter(|_| &q != *p) {
                        let linked = g.edges.iter().any(|e| {
                            let ends = |i: usize| if g.nodes[i].kind == GraphNodeKind::Task { notes[&g.nodes[i].path] } else { i };
                            e.kind == GraphEdgeKind::Link && ends(e.from) == from && ends(e.to) == to
                        });
                        prop_assert!(linked, "{} -> {} missing", p, q);
                    }
                }
            }
        }
        let filter = GraphFilter { folder: folder.map(str::to_owned), tag: None };
        let o = ix.graph_overview(&filter, max_nodes);
        for e in &o.edges {
            prop_assert!(e.from < o.nodes.len() && e.to < o.nodes.len() && e.from != e.to);
        }
        // Clusters count against the bound too (review question vault-core-query-index#3).
        prop_assert!(o.nodes.len() <= max_nodes.max(1), "{} nodes for {}", o.nodes.len(), max_nodes);
        let covered: usize = o.nodes.iter().map(|n| n.notes as usize).sum();
        if o.truncated {
            prop_assert!(covered < o.matched);
        } else {
            prop_assert_eq!(covered, o.matched);
        }
        prop_assert!(o.nodes.iter().all(|n| n.kind == GraphNodeKind::Cluster || !ix.is_template(&n.path)));
        let expected = ix
            .paths()
            .filter(|p| !ix.is_template(p) && folder.is_none_or(|f| is_template_in(f, p)))
            .count();
        prop_assert_eq!(o.matched, expected);
    }
}

#[test]
fn r_3_2_36_a_new_note_mends_the_links_to_it_and_a_removed_one_breaks_them() {
    // R-3.2.36: `[[Plan]]` is broken until `Plan.md` exists; the link then counts for both
    // notes, and neither is an orphan; removing it breaks the link again.
    let mut ix = index(&[("A.md", "# A\n\nSee [[Plan]].\n"), ("B.md", "# B\n")]);
    assert_eq!(ix.graph_counts().broken, 1);
    assert_eq!(
        ix.orphans_after(None).cloned().collect::<Vec<_>>(),
        [vp("A.md"), vp("B.md")]
    );
    ix.upsert(vp("Plan.md"), "# Plan\n");
    assert_eq!(ix.graph_counts().broken, 0);
    assert_eq!(ix.graph_counts().links, 1);
    assert_eq!(ix.link_degree(&vp("Plan.md")), (1, 0));
    assert_eq!(ix.link_degree(&vp("A.md")), (0, 1));
    assert_eq!(
        ix.orphans_after(None).cloned().collect::<Vec<_>>(),
        [vp("B.md")]
    );
    // Renamed, it is still found by its title; retitled too, the link breaks.
    ix.rename(&vp("Plan.md"), vp("Roadmap.md"));
    assert_eq!(ix.graph_counts().broken, 0);
    assert_eq!(ix.link_degree(&vp("Roadmap.md")), (1, 0));
    ix.upsert(vp("Roadmap.md"), "# Roadmap\n");
    assert_eq!(ix.graph_counts().broken, 1);
    assert_eq!(ix.link_degree(&vp("Roadmap.md")), (0, 0));
    ix.upsert(vp("Roadmap.md"), "# Plan\n");
    assert_eq!(ix.link_degree(&vp("Roadmap.md")), (1, 0));
    ix.remove(&vp("Roadmap.md"));
    assert_eq!(ix.graph_counts().broken, 1);
    assert_eq!(ix.graph_counts().links, 0);
}

#[test]
fn r_3_2_36_self_links_external_links_and_the_bookmarks_note_count_for_nothing() {
    // R-3.2.36, R-3.3.99: a link to the note itself, an external link and the bookmarks note's
    // links are no edges and never broken; the bookmarks note is never an orphan.
    let ix = index(&[
        ("A.md", "# A\n\n[[#Top]] [[A]] <https://example.com>\n"),
        ("Bookmarks.md", "# Bookmarks\n\n[[A]] [[Nowhere]]\n"),
    ]);
    assert_eq!(
        ix.graph_counts(),
        GraphCounts {
            notes: 2,
            links: 0,
            broken: 0,
            orphans: 1
        }
    );
    assert_eq!(ix.link_degree(&vp("A.md")), (0, 0));
}

#[test]
fn r_3_2_36_templates_are_no_part_of_the_graph() {
    // R-3.2.36 (product owner, 2026-12-04; the details assumed 2026-12-04, not confirmed): a
    // template is no node, its links are no edges and never broken, a link to one is neither an
    // edge nor broken, and it is no orphan, hub or note of the counts.
    let ix = index(&[
        ("A.md", "# A\n\n[[Meeting notes]] [[B]]\n"),
        ("B.md", "# B\n"),
        ("C.md", "# C\n\n[[Daily note]]\n"),
        (
            "templates/Meeting notes.md",
            "# Meeting notes\n\n[[A]] [[B]] [[Nowhere]] [[{{date}}]]\n",
        ),
        ("templates/deep/Daily note.md", "# Daily note\n"),
        ("templates/Lonely.md", "# Lonely\n"),
    ]);
    assert_eq!(
        ix.graph_counts(),
        GraphCounts {
            notes: 3,
            links: 1,
            broken: 0,
            orphans: 1
        }
    );
    assert_eq!(ix.link_degree(&vp("A.md")), (0, 1));
    assert_eq!(ix.link_degree(&vp("B.md")), (1, 0));
    assert_eq!(ix.link_degree(&vp("templates/Meeting notes.md")), (0, 0));
    // C links only to a template: an orphan of the graph.
    assert_eq!(
        ix.orphans_after(None).cloned().collect::<Vec<_>>(),
        [vp("C.md")]
    );
    let hubs: Vec<&VaultPath> = ix.hubs_after(None).map(|(p, _)| p).collect();
    assert_eq!(hubs, [&vp("B.md")]);
    assert_eq!(ix.broken_after(None).count(), 0);
    assert_eq!(
        ix.graph_notes().cloned().collect::<Vec<_>>(),
        [vp("A.md"), vp("B.md"), vp("C.md")]
    );
    // The overview leaves them out, with or without a filter naming their folder.
    let all = ix.graph_overview(&GraphFilter::default(), 10);
    let paths: Vec<&str> = all.nodes.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(paths, ["A.md", "B.md", "C.md"]);
    assert_eq!(all.matched, 3);
    assert_eq!(all.edges.len(), 1);
    let only = ix.graph_overview(
        &GraphFilter {
            folder: Some("templates".into()),
            tag: None,
        },
        10,
    );
    assert!(only.nodes.is_empty() && only.edges.is_empty());
    assert_eq!(only.matched, 0);
    // A's neighbourhood reaches B, not the template it links to, nor (at depth 2) the notes
    // the template links to.
    let g = ix.neighbourhood(&vp("A.md"), 3, 10, false).unwrap();
    let names: Vec<&str> = g.nodes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(names, ["A", "B"]);
    assert_eq!(g.matched, 2);
    // Centred on a template: the template alone, with no edges.
    let t = ix
        .neighbourhood(&vp("templates/Meeting notes.md"), 3, 10, true)
        .unwrap();
    assert_eq!(t.nodes.len(), 1);
    assert_eq!(t.nodes[0].path, vp("templates/Meeting notes.md"));
    assert_eq!(t.nodes[0].backlinks, 0);
    assert_eq!(t.edges, Vec::<GraphEdge>::new());
    assert_eq!(t.matched, 1);
    assert!(!t.truncated);
}

#[test]
fn r_3_2_36_the_graph_follows_notes_moved_into_and_out_of_the_templates_folder() {
    // R-3.2.36, R-3.1.75: moving a note into the templates folder takes it and its links out
    // of the graph; moving it back puts them in again; a changed `templates` setting does the
    // same. Each step equals a fresh build.
    let mut ix = index(&[
        ("A.md", "# A\n\n[[Meeting]]\n"),
        ("Meeting.md", "# Meeting\n\n[[B]] [[Nowhere]]\n"),
        ("B.md", "# B\n"),
    ]);
    let fresh = |ix: &Index| {
        let files: Vec<(VaultPath, String)> = ix
            .paths()
            .map(|p| (p.clone(), ix.files[p].source.clone()))
            .collect();
        Index::build(ix.config().clone(), files)
    };
    assert_eq!(
        ix.graph_counts(),
        GraphCounts {
            notes: 3,
            links: 2,
            broken: 1,
            orphans: 0
        }
    );
    ix.rename(&vp("Meeting.md"), vp("templates/Meeting.md"));
    assert_eq!(
        ix.graph_counts(),
        GraphCounts {
            notes: 2,
            links: 0,
            broken: 0,
            orphans: 2
        }
    );
    assert_eq!(ix, fresh(&ix));
    ix.rename(&vp("templates/Meeting.md"), vp("Meeting.md"));
    assert_eq!(ix.graph_counts().links, 2);
    assert_eq!(ix.graph_counts().broken, 1);
    assert_eq!(ix, fresh(&ix));
    // The setting: move it under `meetings/`, then make that folder the templates folder.
    ix.rename(&vp("Meeting.md"), vp("meetings/Meeting.md"));
    assert_eq!(ix.graph_counts().notes, 3);
    ix.set_config(IndexConfig {
        templates_dir: "Meetings".into(),
        ..ix.config().clone()
    });
    assert_eq!(ix.graph_counts().notes, 2);
    assert_eq!(ix.graph_counts().links, 0);
    assert_eq!(ix.graph_counts().broken, 0);
    assert_eq!(ix, fresh(&ix));
    ix.set_config(IndexConfig {
        templates_dir: "templates".into(),
        ..ix.config().clone()
    });
    assert_eq!(ix.graph_counts().notes, 3);
    assert_eq!(ix.graph_counts().links, 2);
    assert_eq!(ix, fresh(&ix));
}

#[test]
fn r_3_2_36_hubs_page_most_linked_first() {
    // R-3.2.36: hubs come most linked first, then in path order, and a page continues after
    // the entry the previous one ended at.
    let ix = index(&[
        ("A.md", "[[C]] [[B]]\n"),
        ("B.md", "[[C]]\n"),
        ("C.md", "[[A]]\n"),
        ("D.md", "[[C]] [[B]]\n"),
    ]);
    let all: Vec<(VaultPath, u32)> = ix.hubs_after(None).map(|(p, n)| (p.clone(), n)).collect();
    assert_eq!(all, [(vp("C.md"), 3), (vp("B.md"), 2), (vp("A.md"), 1)]);
    let rest: Vec<&VaultPath> = ix
        .hubs_after(Some((3, &vp("C.md"))))
        .map(|(p, _)| p)
        .collect();
    assert_eq!(rest, [&vp("B.md"), &vp("A.md")]);
}

#[test]
fn r_3_2_37_a_neighbourhood_ranks_by_backlinks_and_shows_the_centres_tasks() {
    // R-3.2.37: depth 1 holds the centre's links and backlinks, the most linked first; with
    // tasks, the centre's tasks hang off it, a link written in a task starts at the task, and
    // a blocker in a neighbour points at that neighbour.
    let ix = index(&[
        (
            "Plan.md",
            "# Plan\n\n- [ ] Book [[Venue]] @blocked-by(t-pick) @id(t-book)\n\nSee [[Budget]].\n",
        ),
        ("Venue.md", "# Venue\n\n- [ ] Pick one @id(t-pick)\n"),
        ("Budget.md", "# Budget\n"),
        ("Notes.md", "[[Venue]] [[Plan]]\n"),
        ("Far.md", "[[Notes]]\n"),
    ]);
    let g = ix.neighbourhood(&vp("Plan.md"), 1, 10, true).unwrap();
    let names: Vec<&str> = g.nodes.iter().map(|n| n.title.as_str()).collect();
    // Venue has two backlinks; Budget and Notes one each, in path order.
    assert_eq!(
        names,
        ["Plan", "Venue", "Budget", "Notes", "Book [[Venue]]"]
    );
    assert_eq!(g.matched, 4);
    assert!(!g.truncated);
    let edge = |from: &str, to: &str, kind: GraphEdgeKind| {
        g.edges
            .iter()
            .any(|e| g.nodes[e.from].title == from && g.nodes[e.to].title == to && e.kind == kind)
    };
    let book = "Book [[Venue]]";
    assert!(edge("Plan", book, GraphEdgeKind::Task));
    assert!(edge(book, "Venue", GraphEdgeKind::Link));
    assert!(edge(book, "Venue", GraphEdgeKind::BlockedBy));
    assert!(edge("Plan", "Budget", GraphEdgeKind::Link));
    assert!(edge("Notes", "Venue", GraphEdgeKind::Link));
    assert!(edge("Notes", "Plan", GraphEdgeKind::Link));
    // Depth 2 reaches Far; a bound of 2 keeps the centre and the most linked neighbour.
    let deep = ix.neighbourhood(&vp("Plan.md"), 2, 10, false).unwrap();
    assert!(deep.nodes.iter().any(|n| n.title == "Far" && n.depth == 2));
    let small = ix.neighbourhood(&vp("Plan.md"), 2, 2, false).unwrap();
    assert_eq!(small.nodes.len(), 2);
    assert!(small.truncated);
    assert_eq!(small.nodes[1].title, "Venue");
    assert!(ix.neighbourhood(&vp("Gone.md"), 1, 10, false).is_none());
}

#[test]
fn r_3_2_37_a_cut_neighbourhood_still_counts_its_whole_reach() {
    // R-3.2.37 (regression): `matched` is the centre's reach within the depth before any
    // bound, so F, reached only through the dropped B, still counts.
    let ix = index(&[
        ("C.md", "[[A]] [[B]]\n"),
        ("A.md", "# A\n"),
        ("X.md", "[[A]]\n"),
        ("B.md", "[[F]]\n"),
        ("F.md", "# F\n"),
    ]);
    let g = ix.neighbourhood(&vp("C.md"), 2, 2, false).unwrap();
    let names: Vec<&str> = g.nodes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(names, ["C", "A"]);
    assert!(g.truncated);
    // C, A, B at depth 1; X (through A) and F (through B) at depth 2.
    assert_eq!(g.matched, 5);
    assert_eq!(
        ix.neighbourhood(&vp("C.md"), 2, 10, false).unwrap().matched,
        5
    );
}

#[test]
fn r_3_2_37_an_overview_clusters_by_folder_above_its_bound() {
    // R-3.2.37: above the bound, one cluster per folder under the filter's (letter case
    // ignored), sized by its notes, with the links between clusters counted, and the most
    // linked notes directly in the folder as far as the bound allows.
    let ix = index(&[
        ("Work/a/One.md", "[[Two]] [[Three]]\n"),
        ("work/a/Two.md", "[[Three]]\n"),
        ("Work/b/Three.md", "\n"),
        ("Work/Top.md", "[[Three]]\n"),
        ("Work/Low.md", "\n"),
        ("Home/Else.md", "[[Two]] [[Top]]\n"),
    ]);
    let filter = GraphFilter {
        folder: Some("work".into()),
        tag: None,
    };
    let all = ix.graph_overview(&filter, 10);
    assert!(!all.clustered);
    assert_eq!(all.nodes.len(), 5);
    let o = ix.graph_overview(&filter, 3);
    assert!(o.clustered && o.truncated);
    assert_eq!(o.matched, 5);
    let shown: Vec<(&str, GraphNodeKind, u32)> = o
        .nodes
        .iter()
        .map(|n| (n.path.as_str(), n.kind, n.notes))
        .collect();
    assert_eq!(
        shown,
        [
            ("Work/a", GraphNodeKind::Cluster, 2),
            ("Work/b", GraphNodeKind::Cluster, 1),
            ("Work/Top.md", GraphNodeKind::Note, 1),
        ]
    );
    // a -> b twice (One -> Three, Two -> Three), Top -> b once; Else (outside) links into a
    // and to Top.
    let counts: Vec<(usize, usize, u32)> =
        o.edges.iter().map(|e| (e.from, e.to, e.count)).collect();
    assert_eq!(counts, [(0, 1, 2), (2, 1, 1)]);
    assert_eq!(o.nodes[0].backlinks, 1);
    assert_eq!(o.nodes[1].backlinks, 3);
    assert_eq!(o.nodes[2].backlinks, 1);
}

#[test]
fn r_3_2_38_task_counters_place_dates_on_the_viewers_day() {
    // R-3.2.38, R-3.2.5: `@done(2026-11-24T23:30Z)` is the 25th in Paris, and an open task due
    // `2026-11-24T23:30Z` is not overdue there on the 25th; template tasks count for nothing.
    let ix = index(&[
        (
            "A.md",
            "- [x] Late @done(2026-11-24T23:30Z)\n- [ ] Due @due(2026-11-24T23:30Z)\n- [ ] Old @due(2026-11-20)\n- [-] No\n",
        ),
        ("templates/T.md", "- [ ] Template @due(2026-11-01)\n"),
    ]);
    let paris = TimeZone::get("Europe/Paris").unwrap();
    let today = date(2026, 11, 25);
    assert_eq!(
        ix.task_totals(today, &paris),
        TaskTotals {
            open: 2,
            done: 1,
            cancelled: 1,
            overdue: 1
        }
    );
    assert_eq!(
        ix.task_totals(today, &TimeZone::UTC).overdue,
        2,
        "in UTC the 24th is yesterday"
    );
    assert_eq!(
        ix.done_per_day(date(2026, 11, 24), today, &paris),
        [(date(2026, 11, 24), 0), (date(2026, 11, 25), 1)]
    );
}

#[test]
fn r_3_2_38_task_counters_reach_a_day_two_days_from_the_written_date() {
    // R-3.2.38, R-3.2.5 (regression): `2026-11-25T00:30+14:00` is 10:30Z on the 24th, which is
    // 23:30 on the 23rd in Pago Pago (-11:00), two days before the written date.
    let ix = index(&[(
        "A.md",
        "- [x] Kiribati @done(2026-11-25T00:30+14:00)\n- [ ] Due @due(2026-11-25T00:30+14:00)\n",
    )]);
    let pago = TimeZone::get("Pacific/Pago_Pago").unwrap();
    assert_eq!(
        ix.done_per_day(date(2026, 11, 23), date(2026, 11, 23), &pago),
        [(date(2026, 11, 23), 1)]
    );
    assert_eq!(ix.task_totals(date(2026, 11, 24), &pago).overdue, 1);
    assert_eq!(ix.task_totals(date(2026, 11, 23), &pago).overdue, 0);
    // And the other way: `2026-11-23T23:30-11:00` is the 25th in Kiribati.
    let ix = index(&[("A.md", "- [x] Samoa @done(2026-11-23T23:30-11:00)\n")]);
    let kiribati = TimeZone::get("Pacific/Kiritimati").unwrap();
    assert_eq!(
        ix.done_per_day(date(2026, 11, 25), date(2026, 11, 25), &kiribati),
        [(date(2026, 11, 25), 1)]
    );
}

// ---------------------------------------------------------------------------------------------
// Scale (decision 2026-11-28-insights-are-built-for-100-000-note-vaults-local-graph-first)

/// A generated vault of `notes` notes, five tasks each, ten links each (a few hubs, some
/// broken, some to tasks), in 100 folders under 10 areas.
fn generated(notes: usize) -> Vec<(VaultPath, String)> {
    (0..notes)
        .map(|i| {
            let mut text = format!("# Note {i}\n\n");
            for k in 0..10usize {
                let target = match k {
                    0 => i % 50,          // hubs
                    1 => (i + 1) % notes, // a chain
                    _ => (i.wrapping_mul(31) + k * 7919) % notes,
                };
                if k == 9 && i % 10 == 0 {
                    let _ = write!(text, "[[Missing {i}]] ");
                } else if k == 8 {
                    let _ = write!(text, "[[@t-{target:06x}]] ");
                } else {
                    let _ = write!(text, "[[Note {target}]] ");
                }
            }
            text.push_str("\n\n## Tasks\n");
            for k in 0..5usize {
                let done = k % 2 == 0;
                let id = if k == 0 {
                    format!(" @id(t-{i:06x})")
                } else {
                    String::new()
                };
                let _ = writeln!(
                    text,
                    "- [{}] Task {i}-{k} @due(2026-{:02}-{:02}){}{id}",
                    if done { "x" } else { " " },
                    1 + (i + k) % 12,
                    1 + (i * 3 + k) % 28,
                    if done {
                        format!(" @done(2026-11-{:02})", 1 + (i + k) % 25)
                    } else {
                        String::new()
                    },
                );
            }
            let path = format!("area{}/folder{}/note{i}.md", i % 10, i % 100);
            (vp(&path), text)
        })
        .collect()
}

/// R-3.2.40: 100,000 notes, 500,000 tasks and 1,000,000 links. In a release build the stats
/// answer in under 100 ms, a neighbourhood opens in under 200 ms and an overview in under 1 s,
/// an edit keeps the counters up to date in under 50 ms, and resolving every link again (part
/// of opening the vault) takes under 3 s. Too slow for a debug build, it runs
/// in the gate's release run (`make scale`).
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_40_insights_at_one_hundred_thousand_notes() {
    let files = generated(100_000);
    let hub_text = files[0].1.clone();
    let start = Instant::now();
    let mut ix = Index::build(config(), files);
    let build = start.elapsed();
    eprintln!("perf: build 100k notes {build:?}");
    assert_eq!(ix.len(), (100_000, 500_000));
    let counts = ix.graph_counts();
    eprintln!("perf: {counts:?}");
    assert!(counts.links > 800_000, "{counts:?}");
    assert_eq!(counts.broken, 10_000);
    // Each bound is on the warm run (`test_support::bench`): a first run can wait on the
    // machine, not the code (the binary's pages read back from disk), and answers the same.
    let budget = |what: &str, t: test_support::bench::Timings, ms: u64| {
        test_support::bench::within(what, t.warm, Duration::from_millis(ms));
    };
    let zone = TimeZone::get("Europe/Paris").unwrap();
    let today = date(2026, 11, 25);

    let mut seen = None;
    let t = test_support::bench::first_and_warm_of("stats", &[()], |()| {
        let totals = ix.task_totals(today, &zone);
        let days = ix.done_per_day(date(2026, 10, 29), today, &zone);
        let hubs: Vec<_> = ix.hubs_after(None).take(50).collect();
        let orphans = ix.orphans_after(None).take(50).count();
        let broken = ix.broken_after(None).take(50).count();
        let answer = (
            totals.open + totals.done,
            days.len(),
            hubs.len(),
            orphans,
            broken,
        );
        seen = Some(answer);
        answer
    });
    budget("stats", t, 100);
    assert_eq!(seen, Some((500_000, 28, 50, 0, 50)));

    let hub = vp("area0/folder0/note0.md");
    let far = vp("area7/folder57/note12357.md");
    // The deepest neighbourhood of a hub counts its whole reach, shown or not.
    let centres = [(&hub, 1), (&far, 2), (&hub, GRAPH_MAX_DEPTH)];
    // The best of 3 warm runs (test_support::bench::first_and_best_of): the bound is on the work.
    let t = test_support::bench::first_and_best_of("neighbourhood", &centres, 3, |(c, depth)| {
        let sub = ix.neighbourhood(c, *depth, GRAPH_MAX_NODES, true).unwrap();
        (sub.truncated, sub.nodes.len(), sub.matched)
    });
    budget("neighbourhood", t, 200);
    let local: Vec<_> = centres
        .iter()
        .map(|(c, depth)| ix.neighbourhood(c, *depth, GRAPH_MAX_NODES, true).unwrap())
        .collect();
    assert!(local[0].truncated && local[0].nodes.len() == GRAPH_MAX_NODES);
    assert!(local[1].nodes.len() > 10);
    assert!(local[2].truncated && local[2].matched > GRAPH_MAX_NODES);
    drop(local);

    let filters = [
        GraphFilter::default(),
        GraphFilter {
            folder: Some("AREA3".into()),
            tag: None,
        },
    ];
    let t = test_support::bench::first_and_warm_of("overview", &filters, |f| {
        let o = ix.graph_overview(f, GRAPH_MAX_NODES);
        (o.clustered, o.nodes.len())
    });
    budget("overview", t, 1_000);
    let overview = ix.graph_overview(&filters[0], GRAPH_MAX_NODES);
    assert!(overview.clustered);
    assert_eq!(overview.nodes.len(), 10);
    assert_eq!(
        ix.graph_overview(&filters[1], GRAPH_MAX_NODES).nodes.len(),
        10
    );

    // An edit to a hub's title re-resolves the links filed under its names. The hub's title
    // alternates, so both runs re-resolve its 2,000 inbound `[[Note 0]]` links: the first
    // renames it away (they break), the warm run gives it its first text back (they resolve
    // again). Regression (delta1#1): the warm run renamed it to a title nothing links to, so the
    // bound measured an edit that re-resolved no links. Each run also adds a note of its own.
    assert!(hub_text.starts_with("# Note 0\n"), "{hub_text}");
    let broken_before = ix.graph_counts().broken;
    let mut n = 0;
    let t = test_support::bench::first_and_warm_of("edits", &["hub", "new"], |what| {
        n += 1;
        if *what == "hub" {
            let text = if n == 1 {
                hub_text.replacen("# Note 0\n", "# Renamed hub\n", 1)
            } else {
                hub_text.clone()
            };
            ix.upsert(hub.clone(), text)
        } else {
            ix.upsert(
                vp(&format!("area1/folder1/new{n}.md")),
                "# New\n\n[[Note 5]]\n".to_owned(),
            )
        }
    });
    budget("an edit", t, 50);
    // The warm run gave the hub its first text back, so every link it broke resolves again.
    assert_eq!(ix.graph_counts().broken, broken_before);

    // Resolving every link again (a cache load's or a bulk build's share of the opening). It
    // comes last: freeing the old graph's million entries leaves the allocator work that the
    // next edit pays once (about 60 ms on 2026-12-01).
    let t = test_support::bench::first_and_warm_of("resolving every link", &[()], |()| {
        ix.rebuild_graph();
    });
    budget("resolving every link", t, 3_000);
}

#[test]
fn r_3_2_37_an_overview_keeps_the_most_linked_folders_within_its_bound() {
    // R-3.2.37 (review question vault-core-query-index#4, recommended answer): with more
    // folders than the bound, the most linked are kept, in folder order, and the answer says it
    // was cut. Regression: every folder became a cluster, past the bound, and it said nothing.
    let mut files: Vec<(String, String)> = (0..20)
        .map(|i| (format!("day{i:02}/Note.md"), "\n".to_owned()))
        .collect();
    files.push((
        "Hub.md".to_owned(),
        "[[day05/Note]] [[day05/Note]] [[day12/Note]]\n".to_owned(),
    ));
    files.push((
        "Other.md".to_owned(),
        "[[day12/Note]] [[day17/Note]]\n".to_owned(),
    ));
    let o = overview_of(&files, 3);
    assert!(o.clustered && o.truncated);
    let shown: Vec<&str> = o.nodes.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(shown, ["day05", "day12", "day17"]);
}

#[test]
fn r_3_2_37_an_overview_ranks_folders_by_their_links_from_outside_and_keeps_folder_order() {
    // R-3.2.37: a cluster's links are its links in from outside it, and the most linked folders
    // are kept in folder order. Regression (vault-core-query-index#1): a folder linking heavily
    // to itself outranked folders linked from elsewhere. Regression (#2): the kept folders came
    // back in rank order would go unnoticed when rank and folder order agree.
    let mut files: Vec<(String, String)> = (0..30)
        .map(|i| {
            let prev = if i == 0 {
                String::new()
            } else {
                format!("[[aa/Day{:02}]]", i - 1)
            };
            (format!("aa/Day{i:02}.md"), format!("{prev}\n"))
        })
        .collect();
    files.push(("bb/Note.md".to_owned(), "\n".to_owned()));
    files.push(("cc/Note.md".to_owned(), "\n".to_owned()));
    files.push(("dd/Note.md".to_owned(), "\n".to_owned()));
    files.push((
        "Hub.md".to_owned(),
        "[[dd/Note]] [[dd/Note]] [[dd/Note]] [[bb/Note]] [[bb/Note]] [[cc/Note]]\n".to_owned(),
    ));
    let o = overview_of(&files, 2);
    assert!(o.clustered && o.truncated);
    let shown: Vec<(&str, u32)> = o
        .nodes
        .iter()
        .map(|n| (n.path.as_str(), n.backlinks))
        .collect();
    assert_eq!(shown, [("bb", 2), ("dd", 3)]);
}

/// The whole vault's overview over `files`, at most `max_nodes` nodes.
fn overview_of(files: &[(String, String)], max_nodes: usize) -> Subgraph {
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    index(&refs).graph_overview(&GraphFilter::default(), max_nodes)
}
