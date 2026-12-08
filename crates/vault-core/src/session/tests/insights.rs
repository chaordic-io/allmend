// SPDX-License-Identifier: AGPL-3.0-or-later
//! Insights through the session (R-3.10.47): the graph, note health and stats as every client
//! asks for them, each answer scoped to its vault and bounded.

use super::write_text_as;
use super::*;
use crate::history::{BUCKETS_PATH, DayCounts, Retention};
use crate::index::{GraphFilter, GraphNodeKind};

const DAY: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

/// A session whose clock the test moves, at 2026-11-25 10:00 UTC, holding `files`.
fn clocked(files: &[(&str, &str)]) -> (Session, Arc<ManualClock>, Arc<MemoryFs>) {
    let (mut s, clock, fs) = super::versions::clocked();
    for (p, text) in files {
        write_text_as(&mut s, p, text, &APP);
    }
    (s, clock, fs)
}

fn stats(s: &Session, kind: StatsKind) -> Stats {
    s.stats(&StatsRequest {
        kind,
        days: None,
        project: None,
        actor: None,
        tag: None,
        same_work: None,
        by: None,
        model: None,
    })
    .unwrap()
}

fn health(s: &Session, kind: HealthKind, limit: usize, cursor: Option<String>) -> HealthPage {
    s.note_health(&HealthRequest {
        kind,
        limit: Some(limit),
        cursor,
        months: None,
    })
    .unwrap()
}

/// The page's notes, without the notes a new vault starts with (`AGENTS.md`, `Inbox.md`, the
/// views), which are notes like any other.
fn paths(page: &HealthPage) -> Vec<&str> {
    page.items
        .iter()
        .map(|i| i.path.as_str())
        .filter(|p| !STARTER.contains(p))
        .collect()
}

const STARTER: &[&str] = &[
    "AGENTS.md",
    "Inbox.md",
    "views/By project.md",
    "views/Today.md",
    "views/Upcoming.md",
];

/// The notes stats of a vault with only the starter notes.
fn starter() -> crate::index::GraphCounts {
    let (s, _) = session(&[]);
    let Stats::Notes { counts } = stats(&s, StatsKind::Notes) else {
        panic!()
    };
    assert_eq!(counts.notes, STARTER.len());
    counts
}

#[test]
fn r_3_10_47_graph_requests_are_bounded_and_checked() {
    let (s, _) = session(&[
        ("Plan.md", "# Plan\n\n[[Venue]]\n"),
        ("Venue.md", "# Venue\n"),
    ]);
    let g = s
        .graph(&GraphRequest {
            centre: Some(vp("Plan.md")),
            ..GraphRequest::default()
        })
        .unwrap();
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.edges.len(), 1);
    for (depth, max_nodes, field) in [
        (Some(0), None, "depth"),
        (Some(4), None, "depth"),
        (None, Some(0), "max_nodes"),
        (None, Some(2_001), "max_nodes"),
    ] {
        let e = s
            .graph(&GraphRequest {
                centre: Some(vp("Plan.md")),
                depth,
                max_nodes,
                ..GraphRequest::default()
            })
            .unwrap_err();
        assert_eq!(e.code, "invalid");
        assert_eq!(e.field, Some(field));
    }
    // An overview may ask for more nodes than a neighbourhood; a centre that is no note is
    // not found.
    assert!(
        s.graph(&GraphRequest {
            max_nodes: Some(10_000),
            ..GraphRequest::default()
        })
        .is_ok()
    );
    let e = s
        .graph(&GraphRequest {
            centre: Some(vp("Gone.md")),
            ..GraphRequest::default()
        })
        .unwrap_err();
    assert_eq!(e.code, "notFound");
}

#[test]
fn r_3_10_47_stats_and_graphs_are_scoped_to_their_vault_and_fold_folder_case() {
    // Two vaults: each one's stats count only its own notes and links, and an overview's
    // folder matches in any letter case (R-3.2.37).
    let (a, _) = session(&[
        ("Work/One.md", "# One\n\n[[Two]]\n"),
        ("work/Two.md", "# Two\n\n- [ ] Task @due(2026-11-01)\n"),
    ]);
    let (b, _) = session(&[("Solo.md", "# Solo\n\n[[Nowhere]]\n")]);
    let base = starter();
    let Stats::Notes { counts } = stats(&a, StatsKind::Notes) else {
        panic!()
    };
    assert_eq!(
        (counts.notes, counts.links, counts.broken, counts.orphans),
        (base.notes + 2, base.links + 1, base.broken, base.orphans)
    );
    let Stats::Notes { counts } = stats(&b, StatsKind::Notes) else {
        panic!()
    };
    assert_eq!(
        (counts.notes, counts.links, counts.broken, counts.orphans),
        (
            base.notes + 1,
            base.links,
            base.broken + 1,
            base.orphans + 1
        )
    );
    let Stats::Tasks { totals, .. } = stats(&a, StatsKind::Tasks) else {
        panic!()
    };
    assert_eq!((totals.open, totals.overdue), (1, 1));
    let Stats::Tasks { totals, .. } = stats(&b, StatsKind::Tasks) else {
        panic!()
    };
    assert_eq!(totals.open, 0);
    for folder in ["WORK", "work/", "Work"] {
        let g = a
            .graph(&GraphRequest {
                filter: GraphFilter {
                    folder: Some(folder.into()),
                    tag: None,
                },
                ..GraphRequest::default()
            })
            .unwrap();
        assert_eq!(g.matched, 2, "{folder}");
        assert!(g.nodes.iter().all(|n| n.kind == GraphNodeKind::Note));
    }
    assert!(
        b.graph(&GraphRequest {
            centre: Some(vp("Work/One.md")),
            ..GraphRequest::default()
        })
        .is_err()
    );
}

#[test]
fn r_3_2_36_health_lists_page_and_leave_out_links_to_attachments() {
    // R-3.2.36, R-3.1.59: a link to a file that is not a note is no broken link; lists page
    // with the cursor the previous page gave.
    let (mut s, fs) = session(&[
        ("A.md", "# A\n\n![[scan.pdf]] [[Missing]] [[Gone too]]\n"),
        ("B.md", "# B\n"),
        ("C.md", "# C\n"),
        ("D.md", "# D\n"),
    ]);
    fs.write_atomic(&vp("scan.pdf"), b"%PDF").unwrap();
    s.reload().unwrap();
    let Stats::Notes { counts } = stats(&s, StatsKind::Notes) else {
        panic!()
    };
    assert_eq!(counts.broken, starter().broken + 2);
    let first = health(&s, HealthKind::Broken, 1, None);
    assert_eq!(first.items[0].link.as_ref().unwrap().target, "Missing");
    assert_eq!(first.items[0].link.as_ref().unwrap().line, 3);
    let second = health(&s, HealthKind::Broken, 1, first.next.clone());
    assert_eq!(second.items[0].link.as_ref().unwrap().target, "Gone too");
    assert_eq!(second.next, None);
    // Orphans: A links out (to broken links only, so it is an orphan too); in path order,
    // page by page.
    let mut seen: Vec<String> = Vec::new();
    let mut cursor = None;
    loop {
        let page = health(&s, HealthKind::Orphans, 2, cursor);
        assert!(page.items.len() <= 2);
        seen.extend(page.items.iter().map(|i| i.path.as_str().to_owned()));
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let mine: Vec<&str> = seen
        .iter()
        .map(String::as_str)
        .filter(|p| !STARTER.contains(p))
        .collect();
    assert_eq!(mine, ["A.md", "B.md", "C.md", "D.md"]);
    let mut sorted = seen.clone();
    sorted.sort();
    assert_eq!(seen, sorted);
    let e = s
        .note_health(&HealthRequest {
            kind: HealthKind::Hubs,
            limit: Some(0),
            cursor: None,
            months: None,
        })
        .unwrap_err();
    assert_eq!(e.field, Some("limit"));
    let e = s
        .note_health(&HealthRequest {
            kind: HealthKind::Hubs,
            limit: None,
            cursor: Some("no tab".into()),
            months: None,
        })
        .unwrap_err();
    assert_eq!(e.field, Some("cursor"));
}

#[test]
fn r_3_2_36_untouched_notes_by_their_last_change_in_history() {
    // R-3.2.36: a note history has no change of for the given months is untouched, the
    // longest untouched first; an edit takes it off the list.
    let (mut s, clock, _) = clocked(&[("Old.md", "# Old\n"), ("Older.md", "# Older\n")]);
    clock.advance(DAY * 10);
    write_text_as(&mut s, "Old.md", "# Old\n\nEdited.\n", &APP);
    clock.advance(DAY * 200);
    write_text_as(&mut s, "New.md", "# New\n", &APP);
    let page = health(&s, HealthKind::Untouched, 10, None);
    assert_eq!(paths(&page), ["Older.md", "Old.md"]);
    let last = |p: &str| {
        page.items
            .iter()
            .find(|i| i.path.as_str() == p)
            .and_then(|i| i.last_change)
            .unwrap()
    };
    assert!(last("Older.md") < last("Old.md"));
    // The starter notes were written with Older.md; page past them.
    let first = health(&s, HealthKind::Untouched, 6, None);
    assert_eq!(paths(&first), ["Older.md"]);
    let rest = health(&s, HealthKind::Untouched, 6, first.next);
    assert_eq!(paths(&rest), ["Old.md"]);
    let none = s
        .note_health(&HealthRequest {
            kind: HealthKind::Untouched,
            limit: None,
            cursor: None,
            months: Some(12),
        })
        .unwrap();
    assert_eq!(paths(&none), [] as [&str; 0]);
}

#[test]
fn r_3_2_36_notes_without_a_change_in_history_come_first_and_page_on() {
    // R-3.2.36: a note history has no change of (here one put on disk outside the vault's write
    // path, which no watcher recorded) is listed before every dated one, and a page ending on
    // it continues with the dated notes without repeating it.
    let (mut s, clock, fs) = clocked(&[("Dated.md", "# Dated\n")]);
    fs.write_atomic(&vp("Bare.md"), b"# Bare\n").unwrap();
    s.file_changed(&[vp("Bare.md")]).unwrap();
    clock.advance(DAY * 200);
    let first = health(&s, HealthKind::Untouched, 1, None);
    assert_eq!(paths(&first), ["Bare.md"]);
    assert_eq!(first.items[0].last_change, None);
    assert_eq!(first.next.as_deref(), Some("-1\tBare.md"));
    let rest = health(&s, HealthKind::Untouched, 20, first.next);
    assert_eq!(paths(&rest), ["Dated.md"]);
    assert_eq!(rest.items.len(), STARTER.len() + 1);
    assert!(rest.items.iter().all(|i| i.last_change.is_some()));
    assert_eq!(rest.next, None);
}

#[test]
fn r_3_2_39_actor_stats_count_each_actors_task_events_and_undos_by_others() {
    // R-3.2.39: per actor and UTC day, the changes and what they did to tasks; an undo by
    // someone else counts against the actor whose change it undid; a template's task events
    // count for nothing (R-3.1.75); the buckets are kept on the device.
    let (mut s, clock, fs) = clocked(&[("Plan.md", "# Plan\n\n- [ ] Book @id(t-book)\n")]);
    let claude = Actor::Agent("claude".into());
    clock.advance(DAY);
    write_text_as(
        &mut s,
        "Plan.md",
        "# Plan\n\n- [x] Book @id(t-book)\n- [ ] Pay\n",
        &claude,
    );
    write_text_as(&mut s, "templates/Meeting.md", "- [ ] Agenda\n", &claude);
    let done = s.history(&HistoryFilter::default()).unwrap();
    let completion = done
        .iter()
        .find(|c| c.actor == claude && c.paths == [vp("Plan.md")])
        .unwrap()
        .id
        .clone();
    s.undo_change(&completion, &APP).unwrap();
    let Stats::Actors { from, to, actors } = stats(&s, StatsKind::Actors) else {
        panic!()
    };
    assert_eq!((from, to), (date(2026, 10, 30), date(2026, 11, 26)));
    let app_changes = s
        .history(&HistoryFilter::default())
        .unwrap()
        .iter()
        .filter(|c| c.actor == APP)
        .count();
    let by: Vec<(&str, DayCounts)> = actors
        .iter()
        .map(|a| (a.actor.as_str(), a.totals))
        .collect();
    assert_eq!(
        by,
        [
            (
                "agent:claude",
                DayCounts {
                    changes: 2,
                    created: 1,
                    completed: 1,
                    undone_by_others: 1,
                    ..DayCounts::default()
                }
            ),
            (
                "app",
                DayCounts {
                    changes: u32::try_from(app_changes).unwrap(),
                    created: 1,
                    reopened: 1,
                    removed: 1,
                    ..DayCounts::default()
                }
            ),
        ]
    );
    assert_eq!(actors[0].days.len(), 1);
    assert_eq!(actors[0].days[0].day, date(2026, 11, 26));
    assert!(fs.read(&vp(BUCKETS_PATH)).unwrap().is_some());
    // One actor only.
    let only = s
        .stats(&StatsRequest {
            kind: StatsKind::Actors,
            days: Some(1),
            project: None,
            actor: Some("app".into()),
            tag: None,
            same_work: None,
            by: None,
            model: None,
        })
        .unwrap();
    let Stats::Actors { actors, .. } = only else {
        panic!()
    };
    assert_eq!(actors.len(), 1);
    assert_eq!(actors[0].actor, "app");
    assert_eq!(actors[0].totals.changes, 1, "today's undo only");
}

#[test]
fn r_3_2_39_compaction_leaves_a_procedures_task_events_out() {
    // R-3.2.39, R-3.1.77 (regression): when compaction's catch-up absorbs the records, a
    // procedure's task events count for nothing, as they do when the stats absorb them.
    let procedure = "---\ntype: procedure\n---\n# Ship\n\n- [ ] Step\n";
    let (mut s, _, _) = clocked(&[("Ship.md", procedure), ("Plan.md", "# Plan\n")]);
    let actors = |s: &Session| {
        let Stats::Actors { actors, .. } = s
            .stats(&StatsRequest {
                kind: StatsKind::Actors,
                days: Some(1),
                project: None,
                actor: Some("agent:claude".into()),
                tag: None,
                same_work: None,
                by: None,
                model: None,
            })
            .unwrap()
        else {
            panic!()
        };
        actors
    };
    assert!(actors(&s).is_empty(), "the buckets are kept from here on");
    let claude = Actor::Agent("claude".into());
    write_text_as(
        &mut s,
        "Ship.md",
        "---\ntype: procedure\n---\n# Ship\n\n- [x] Step\n- [ ] Another\n",
        &claude,
    );
    let now = s.vault.clock().now();
    s.vault
        .history()
        .compact(now, &Retention::default())
        .unwrap();
    let claude_stats = actors(&s);
    assert_eq!(claude_stats.len(), 1);
    assert_eq!(claude_stats[0].totals.changes, 1);
    assert_eq!(claude_stats[0].totals.completed, 0);
    assert_eq!(claude_stats[0].totals.created, 0);
}

#[test]
fn r_3_2_39_compaction_never_changes_a_bucketed_number() {
    // R-3.2.39, R-3.3.12: compaction merges a day's records into one per file, but brings the
    // kept buckets up to date first, so the counts of a compacted day stay as they were.
    let (mut s, clock, _) = clocked(&[("Plan.md", "# Plan\n\n- [ ] Book\n")]);
    let claude = Actor::Agent("claude".into());
    write_text_as(&mut s, "Plan.md", "# Plan\n\n- [x] Book\n", &claude);
    write_text_as(&mut s, "Plan.md", "# Plan\n\n- [ ] Book\n", &claude);
    write_text_as(&mut s, "Plan.md", "# Plan\n\n- [x] Book\n", &claude);
    let window = |s: &Session| {
        s.stats(&StatsRequest {
            kind: StatsKind::Actors,
            days: Some(120),
            project: None,
            actor: None,
            tag: None,
            same_work: None,
            by: None,
            model: None,
        })
        .unwrap()
    };
    let before = window(&s);
    clock.advance(DAY * 40);
    write_text_as(&mut s, "Plan.md", "# Plan\n\n- [x] Book\n\nLater.\n", &APP);
    let now = s.vault.clock().now();
    let report = s
        .vault
        .history()
        .compact(now, &Retention::default())
        .unwrap();
    assert!(report.records_after < report.records_before);
    let Stats::Actors { actors, .. } = window(&s) else {
        panic!()
    };
    let Stats::Actors {
        actors: earlier, ..
    } = before
    else {
        panic!()
    };
    let claude_now = actors.iter().find(|a| a.actor == "agent:claude").unwrap();
    let claude_then = earlier.iter().find(|a| a.actor == "agent:claude").unwrap();
    assert_eq!(claude_now.totals, claude_then.totals);
    assert_eq!(claude_now.totals.completed, 2);
    assert_eq!(claude_now.totals.reopened, 1);
    // A session opened afresh reads the kept buckets and gets the same numbers.
    let reopened = Session::open(
        "v1",
        s.vault.fs().clone(),
        VaultEnv {
            clock: clock.clone(),
            id_gen: Box::new(SeededIdGen::new(8)),
        },
    )
    .unwrap()
    .with_now(now_in("UTC"));
    let Stats::Actors { actors, .. } = window(&reopened) else {
        panic!()
    };
    let claude_again = actors.iter().find(|a| a.actor == "agent:claude").unwrap();
    assert_eq!(claude_again.totals, claude_then.totals);
}

#[test]
fn r_3_2_38_project_task_stats_follow_project_membership() {
    // R-3.2.38, R-3.2.21: a project's stats count the tasks `project:<key>` finds; an
    // unknown key is not found; a window outside 1 to 3,660 days is refused.
    let (s, _) = session(&[
        (
            "projects/web/index.md",
            "---\ntype: project\nkey: web\n---\n# Web\n\n- [x] Launch @done(2026-11-24)\n- [ ] Polish @due(2026-11-20)\n",
        ),
        ("Inbox.md", "- [ ] Other @project(web)\n- [ ] Elsewhere\n"),
    ]);
    let Stats::Tasks {
        totals,
        done_per_day,
        project,
        ..
    } = s
        .stats(&StatsRequest {
            kind: StatsKind::Tasks,
            days: Some(2),
            project: Some("web".into()),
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
    assert_eq!(project.as_deref(), Some("web"));
    assert_eq!((totals.open, totals.done, totals.overdue), (2, 1, 1));
    assert_eq!(
        done_per_day,
        [
            DayCount {
                day: date(2026, 11, 24),
                count: 1
            },
            DayCount {
                day: date(2026, 11, 25),
                count: 0
            }
        ]
    );
    let e = s
        .stats(&StatsRequest {
            kind: StatsKind::Tasks,
            days: None,
            project: Some("nope".into()),
            actor: None,
            tag: None,
            same_work: None,
            by: None,
            model: None,
        })
        .unwrap_err();
    assert_eq!(e.code, "notFound");
    for days in [0, 3_661] {
        let e = s
            .stats(&StatsRequest {
                kind: StatsKind::Tasks,
                days: Some(days),
                project: None,
                actor: None,
                tag: None,
                same_work: None,
                by: None,
                model: None,
            })
            .unwrap_err();
        assert_eq!(e.field, Some("days"));
    }
}

#[test]
fn r_3_2_37_an_overview_by_tag_and_hubs_by_page() {
    // R-3.2.37: an overview by tag covers the notes carrying it or a tag nested under it;
    // R-3.2.36: hubs page most linked first, with the count of links in.
    let (s, _) = session(&[
        ("A.md", "# A\n\n#work/client [[C]] [[B]]\n"),
        ("B.md", "# B\n\n#work [[C]]\n"),
        ("C.md", "# C\n\n#home [[A]]\n"),
    ]);
    let g = s
        .graph(&GraphRequest {
            filter: GraphFilter {
                folder: None,
                tag: Some("Work".into()),
            },
            ..GraphRequest::default()
        })
        .unwrap();
    let titles: Vec<&str> = g.nodes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, ["A", "B"]);
    assert_eq!(g.edges.len(), 1);
    let first = health(&s, HealthKind::Hubs, 1, None);
    assert_eq!(paths(&first), ["C.md"]);
    assert_eq!(first.items[0].backlinks, Some(2));
    let second = health(&s, HealthKind::Hubs, 1, first.next);
    assert_eq!(second.items[0].backlinks, Some(1));
    let e = s
        .note_health(&HealthRequest {
            kind: HealthKind::Untouched,
            limit: None,
            cursor: None,
            months: Some(0),
        })
        .unwrap_err();
    assert_eq!(e.field, Some("months"));
    let e = s
        .note_health(&HealthRequest {
            kind: HealthKind::Broken,
            limit: None,
            cursor: Some("A.md\tnot a number".into()),
            months: None,
        })
        .unwrap_err();
    assert_eq!(e.field, Some("cursor"));
}

#[test]
fn r_3_2_36_the_starter_templates_are_in_no_graph_count_or_health_list() {
    // R-3.2.36, R-3.1.88 (product owner, 2026-12-04; the details assumed 2026-12-04, not
    // confirmed): a new vault's eight starter templates are no notes of the graph: not counted,
    // in no health list (orphans, broken, hubs, untouched), in no overview; a link to one is
    // neither an edge nor broken, and a template's own links count for nothing.
    let fs = Arc::new(MemoryFs::new());
    let mut s = Session::init_with_starters(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        "en-US",
        &APP,
        env(),
    )
    .unwrap()
    .with_now(now());
    let templates: Vec<VaultPath> = s.templates().into_iter().map(|t| t.path).collect();
    assert_eq!(templates.len(), crate::vault::starter::STARTER_COUNT);
    write_text_as(&mut s, "Plan.md", "# Plan\n\n[[Meeting notes]]\n", &APP);
    write_text_as(
        &mut s,
        "templates/Mine.md",
        "# Mine\n\n[[Plan]] [[Nowhere]]\n",
        &APP,
    );
    // One history has no change of, which would head the untouched list.
    fs.write_atomic(&vp("templates/Bare.md"), b"# Bare\n")
        .unwrap();
    s.file_changed(&[vp("templates/Bare.md")]).unwrap();
    let in_templates = |p: &VaultPath| p.as_str().starts_with("templates/");
    let Stats::Notes { counts } = stats(&s, StatsKind::Notes) else {
        panic!()
    };
    assert_eq!(
        counts,
        crate::index::GraphCounts {
            notes: STARTER.len() + 1,
            orphans: starter().orphans + 1,
            ..starter()
        }
    );
    for kind in [
        HealthKind::Orphans,
        HealthKind::Broken,
        HealthKind::Hubs,
        HealthKind::Untouched,
    ] {
        let page = health(&s, kind, 500, None);
        assert!(
            page.items.iter().all(|i| !in_templates(&i.path)),
            "{kind:?}: {:?}",
            paths(&page)
        );
    }
    assert!(paths(&health(&s, HealthKind::Orphans, 500, None)).contains(&"Plan.md"));
    let all = s.graph(&GraphRequest::default()).unwrap();
    assert!(all.nodes.iter().all(|n| !in_templates(&n.path)));
    assert_eq!(all.matched, STARTER.len() + 1);
    // A template's neighbourhood is the template alone.
    let one = s
        .graph(&GraphRequest {
            centre: Some(vp("templates/Mine.md")),
            depth: Some(3),
            tasks: true,
            ..GraphRequest::default()
        })
        .unwrap();
    assert_eq!(one.nodes.len(), 1);
    assert_eq!(one.edges, Vec::<crate::index::GraphEdge>::new());
}

#[test]
fn r_3_1_85_a_stats_blocks_request_is_answered_by_stats() {
    // R-3.1.85, R-3.2.38: a project's index.md shows its stats through a `stats` block; the
    // block's request, read by the format, is the session's request.
    let (s, _) = session(&[(
        "projects/web/index.md",
        "---\ntype: project\nkey: web\n---\n# Web\n\n```stats\nproject: web\ndays: 2\n```\n\n- [x] Launch @done(2026-11-24)\n- [ ] Polish\n",
    )]);
    let doc = s.read_note(&vp("projects/web/index.md")).unwrap();
    let spec = doc.parsed.stats_blocks[0].request.as_ref().unwrap();
    let request = StatsRequest::from(spec);
    assert_eq!(request.kind, StatsKind::Tasks);
    let Stats::Tasks {
        totals, project, ..
    } = s.stats(&request).unwrap()
    else {
        panic!()
    };
    assert_eq!(project.as_deref(), Some("web"));
    assert_eq!((totals.open, totals.done), (1, 1));
}

/// R-3.2.40 through the session: on 100,000 notes, 20,000 links to attachments, 10,000 broken
/// links and history for half the notes, the notes stats and a page of each health list
/// (broken links past the attachment links, untouched notes) answer in under 100 ms in a release
/// build. Too slow for a debug build, it runs in the gate's release run (`make scale`).
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_40_session_insights_with_attachments_and_history() {
    use std::fmt::Write as _;
    use std::time::Duration;

    const NOTES: usize = 100_000;
    let fs = Arc::new(MemoryFs::new());
    for k in 0..1_000 {
        fs.write_atomic(&vp(&format!("attachments/img{k}.png")), b"png")
            .unwrap();
    }
    let note = |i: usize| format!("area{}/folder{}/note{i}.md", i % 10, i % 100);
    for i in 0..NOTES {
        let mut text = format!("# Note {i}\n\n[[Note {}]]\n", (i + 1) % NOTES);
        if i % 5 == 0 {
            let _ = writeln!(text, "\n![[img{}.png]]", i % 1_000);
        }
        if i % 10 == 0 {
            let _ = writeln!(text, "\n[[Missing {i}]]");
        }
        fs.write_atomic(&vp(&note(i)), text.as_bytes()).unwrap();
    }
    // History has a change of every other note, ten months ago.
    let mut log = String::new();
    let old = NOW - DAY * 300;
    for (n, i) in (0..NOTES).step_by(2).enumerate() {
        let time = old + jiff::SignedDuration::from_secs(i64::try_from(n).unwrap());
        log.push_str(&super::modify_line(
            time,
            u64::try_from(n).unwrap(),
            APP,
            &note(i),
        ));
    }
    fs.append(&crate::history::log_path(), log.as_bytes())
        .unwrap();
    fs.write_atomic(&vp(crate::vault::CONFIG_PATH), b"name = \"Big\"\n")
        .unwrap();
    let s = Session::open("v1", fs, env()).unwrap().with_now(now());
    // Each bound is on the warm run (`test_support::bench`): a first run can wait on the
    // machine, not the code (the binary's pages read back from disk), and answers the same.
    let budget = |t: test_support::bench::Timings, what: &str| {
        test_support::bench::within(what, t.warm, Duration::from_millis(100));
    };
    let mut notes = None;
    let t = test_support::bench::first_and_warm_of("notes stats", &[()], |()| {
        let Stats::Notes { counts } = stats(&s, StatsKind::Notes) else {
            panic!()
        };
        notes = Some(counts);
        counts
    });
    budget(t, "notes stats");
    assert_eq!(notes.unwrap().broken, NOTES / 10);

    // The first broken link is past the attachment links of the notes before it in path order.
    let broken = health(&s, HealthKind::Broken, 50, None);
    // Past the last note history has no change of.
    let past = Some(format!("-1\t{}", note(NOTES - 1)));
    let pages = [
        (HealthKind::Broken, None),
        (HealthKind::Broken, broken.next.clone()),
        (HealthKind::Untouched, None),
        (HealthKind::Untouched, past),
    ];
    let mut got = Vec::new();
    let t = test_support::bench::first_and_warm_of("note health", &pages, |(kind, cursor)| {
        let page = health(&s, *kind, 50, cursor.clone());
        got.push(page.clone());
        (page.items.len(), page.next)
    });
    budget(t, "note health");
    let [broken, more, untouched, dated] = &got[..4] else {
        panic!("{got:?}")
    };
    assert_eq!(broken.items.len(), 50);
    assert_eq!(more.items.len(), 50);
    assert!(untouched.items.iter().all(|i| i.last_change.is_none()));
    assert_eq!(dated.items.len(), 50);
    assert!(dated.items.iter().all(|i| i.last_change.is_some()));
}
