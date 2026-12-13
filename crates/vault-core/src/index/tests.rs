// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests for the index. Each test names the `docs/SPEC.md` rule it pins.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::time::{Duration, Instant};

use jiff::civil::{Date, Weekday, date};
use proptest::prelude::*;

use super::*;
use jiff::tz::TimeZone;

const UTC: TimeZone = TimeZone::UTC;
use crate::ids::TaskId;
use crate::model::TaskStatus;
use crate::query::{ResolvedQuery, TaskView, parse};
use crate::vault::ContentHash;

const TODAY: Date = date(2026, 11, 25);

fn vp(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

fn config() -> IndexConfig {
    IndexConfig {
        vault: "Personal".into(),
        views_dir: "views".into(),
        statuses: crate::vault::default_statuses(),
        ..IndexConfig::default()
    }
}

fn index(files: &[(&str, &str)]) -> Index {
    Index::build(
        config(),
        files.iter().map(|(p, c)| (vp(p), (*c).to_owned())),
    )
}

fn rq(text: &str) -> ResolvedQuery {
    parse(text).unwrap().resolve_dates(TODAY, Weekday::Monday)
}

/// The titles of the tasks a query returns, in order.
fn titles(ix: &Index, text: &str) -> Vec<String> {
    ix.query(&rq(text), "sam", &UTC)
        .into_iter()
        .map(|h| h.title)
        .collect()
}

fn tid(s: &str) -> TaskId {
    TaskId::parse(s).unwrap()
}

// ---------------------------------------------------------------------------------------------
// A small vault used by several tests

const WEB_INDEX: &str = "---\ntype: project\nkey: web\ntitle: Website relaunch\n---\n# Website relaunch\n\n## Tasks\n- [ ] Pick a CMS @p(medium) @id(t-cms1)\n";
const WEB_SPEC: &str = "# Spec\n\n- [ ] Write spec #writing @due(2026-11-28) @est(2h)\n  Budget is tight, see [[Landing page]].\n  - [ ] Review @assign(sam)\n";
const SUB_INDEX: &str = "---\ntype: project\ntitle: Landing page\n---\n# Landing page\n\n- [ ] Hero image @due(2026-11-24) @p(high)\n";
const SOLO: &str =
    "---\ntype: project\nkey: solo\n---\n# Solo\n\n- [ ] Solo task @start(2026-12-10)\n";
const DAILY: &str = "# Daily\n\n- [ ] Call Bob #work/client @due(2026-11-25)\n- [ ] Plan web @project(web) [[@t-cms1]]\n- [ ] Lost @project(nope)\n- [x] Done thing @done(2026-11-24)\n- [ ] Later @start(2026-12-01)\n\nSee [the spec](../projects/web/Spec.md) and [[Spec#Goals]] and [[#Top]].\n";
const VIEW: &str = "# Today\n\n```query\n(due:<=today or start:today) is:open\nsort: p, due\ngroup: project\n```\n\n```query\nbogus:1\n```\n";

fn vault_files() -> Vec<(VaultPath, String)> {
    VAULT
        .iter()
        .map(|(p, c)| (vp(p), (*c).to_owned()))
        .collect()
}

fn vault() -> Index {
    Index::build(config(), vault_files())
}

const VAULT: &[(&str, &str)] = &[
    ("projects/web/index.md", WEB_INDEX),
    ("projects/web/Spec.md", WEB_SPEC),
    ("projects/web/landing/index.md", SUB_INDEX),
    ("projects/Solo/index.md", SOLO),
    ("daily/2026-11-25.md", DAILY),
    ("views/Today.md", VIEW),
    ("notes/readme.txt", "not markdown"),
];

// ---------------------------------------------------------------------------------------------
// R-3.2.19 incremental updates

#[test]
fn upsert_skips_unchanged_content_and_ignores_other_files() {
    // R-3.2.19
    let mut ix = Index::new(config());
    assert!(ix.is_empty());
    assert_eq!(ix.upsert(vp("a.md"), "# A\n- [ ] one\n"), Upsert::Added);
    assert_eq!(ix.upsert(vp("a.md"), "# A\n- [ ] one\n"), Upsert::Unchanged);
    assert_eq!(ix.upsert(vp("a.md"), "# A\n- [ ] two\n"), Upsert::Updated);
    assert_eq!(ix.upsert(vp("b.png"), "x"), Upsert::Unchanged);
    assert_eq!(ix.len(), (1, 1));
    assert_eq!(
        ix.hash(&vp("a.md")),
        Some(&ContentHash::of(b"# A\n- [ ] two\n"))
    );
    assert_eq!(
        ContentHash::of(b"").to_hex(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert!(ix.remove(&vp("a.md")));
    assert!(!ix.remove(&vp("a.md")));
    assert_eq!(ix, Index::new(config()));
}

#[test]
fn rename_reparses_under_the_new_path() {
    // R-3.2.19
    let mut ix = index(&[("old.md", "- [ ] t\n"), ("other.md", "[[old]] [[new]]\n")]);
    assert!(ix.rename(&vp("old.md"), vp("dir/new.md")));
    assert!(!ix.rename(&vp("missing.md"), vp("x.md")));
    assert_eq!(
        ix.paths().map(VaultPath::as_str).collect::<Vec<_>>(),
        ["dir/new.md", "other.md"]
    );
    assert_eq!(ix.note(&vp("dir/new.md")).unwrap().title, "new");
    assert_eq!(
        ix.tasks_in_note(&vp("dir/new.md"))[0].path,
        vp("dir/new.md")
    );
    assert_eq!(
        ix,
        index(&[
            ("dir/new.md", "- [ ] t\n"),
            ("other.md", "[[old]] [[new]]\n")
        ])
    );
    let back = ix.backlinks(&BacklinkTarget::Note(vp("dir/new.md")));
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].link, 1);
}

#[test]
fn upsert_parsed_accepts_a_parsed_note() {
    // R-3.2.19
    let mut ix = Index::new(config());
    let parsed = crate::format::ParsedNote::parse(vp("a.md"), "- [ ] x\n");
    assert_eq!(ix.upsert_parsed(&parsed), Upsert::Added);
    // R-3.2.19: replacing a file with the same content hash does nothing (this used to report
    // a replacement; the rule says it is unchanged).
    assert_eq!(ix.upsert_parsed(&parsed), Upsert::Unchanged);
    let changed = crate::format::ParsedNote::parse(vp("a.md"), "- [ ] y\n");
    assert_eq!(ix.upsert_parsed(&changed), Upsert::Updated);
    assert_eq!(ix.upsert_parsed(&parsed), Upsert::Updated);
    assert_eq!(ix, index(&[("a.md", "- [ ] x\n")]));
    // R-3.2.19: other files are ignored.
    let text = crate::format::ParsedNote::parse(vp("notes/a.txt"), "- [ ] z\n");
    assert_eq!(ix.upsert_parsed(&text), Upsert::Unchanged);
    assert_eq!(ix, index(&[("a.md", "- [ ] x\n")]));
}

// ---------------------------------------------------------------------------------------------
// R-3.2.20 task records through TaskView

#[test]
fn tasks_expose_their_fields_to_queries() {
    // R-3.2.20
    let ix = vault();
    let spec = ix.task(&vp("projects/web/Spec.md"), 0).unwrap();
    assert_eq!(TaskView::title(&spec), "Write spec #writing");
    assert_eq!(spec.description(), "Budget is tight, see [[Landing page]].");
    assert_eq!(spec.due(), Some(date(2026, 11, 28)));
    assert_eq!(spec.tags().collect::<Vec<_>>(), ["writing"]);
    assert_eq!(spec.field_values("EST").collect::<Vec<_>>(), ["2h"]);
    assert_eq!(spec.note_title(), "Spec");
    assert_eq!(spec.vault(), "Personal");
    assert_eq!(spec.line(), 3);
    assert_eq!(spec.heading_path(), ["Spec"]);
    assert!(spec.links().any(|l| l == "Landing page"));
    assert!(spec.links().any(|l| l == "projects/web/landing/index"));
    let cms = ix.task_by_id(&tid("t-cms1")).unwrap();
    assert_eq!(cms.heading_path(), ["Website relaunch", "Tasks"]);
    assert_eq!(cms.priority(), Some(crate::model::Priority::Medium));
    assert_eq!(cms.id(), Some(&tid("t-cms1")));
    assert_eq!(cms.status(), TaskStatus::Open);
    assert!(ix.task_by_id(&tid("t-none")).is_none());
    assert!(ix.task(&vp("projects/web/Spec.md"), 9).is_none());

    assert_eq!(titles(&ix, "field:est>1h"), ["Write spec #writing"]);
    assert_eq!(titles(&ix, "#work"), ["Call Bob #work/client"]);
    assert_eq!(titles(&ix, "budget"), ["Write spec #writing"]);
    assert_eq!(titles(&ix, "assign:me"), ["Review"]);
    assert_eq!(
        titles(&ix, "links:[[Landing page]]"),
        ["Write spec #writing"]
    );
    assert_eq!(titles(&ix, "is:done"), ["Done thing"]);
    assert_eq!(titles(&ix, "vault:personal note:Solo"), ["Solo task"]);
    assert_eq!(titles(&ix, "in:projects/web/landing"), ["Hero image"]);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.21 projects

#[test]
fn project_membership_follows_token_then_location() {
    // R-3.2.21
    let ix = vault();
    let project_of = |p: &str, i: usize| ix.task(&vp(p), i).unwrap().project().cloned();
    let web = Some(vp("projects/web/index.md"));
    assert_eq!(project_of("projects/web/index.md", 0), web);
    // A note inside a folder project belongs to it.
    assert_eq!(project_of("projects/web/Spec.md", 0), web);
    // Subtasks inherit.
    assert_eq!(project_of("projects/web/Spec.md", 1), web);
    // The nearest folder project wins.
    assert_eq!(
        project_of("projects/web/landing/index.md", 0),
        Some(vp("projects/web/landing/index.md"))
    );
    assert_eq!(
        project_of("projects/Solo/index.md", 0),
        Some(vp("projects/Solo/index.md"))
    );
    // An explicit token wins over the location; an unknown key gives no project.
    assert_eq!(project_of("daily/2026-11-25.md", 1), web);
    assert_eq!(project_of("daily/2026-11-25.md", 2), None);
    assert_eq!(project_of("daily/2026-11-25.md", 0), None);

    // Sub-projects roll up into their parents for project: terms.
    assert_eq!(
        titles(&ix, "project:web"),
        [
            "Plan web [[@t-cms1]]",
            "Write spec #writing",
            "Review",
            "Pick a CMS",
            "Hero image"
        ]
    );
    assert_eq!(titles(&ix, "project:\"landing page\""), ["Hero image"]);
    // Keys come from folder names (R-3.1.38, docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md).
    assert_eq!(titles(&ix, "project:landing"), ["Hero image"]);
    assert_eq!(
        titles(&ix, "project:none"),
        ["Call Bob #work/client", "Lost", "Later"]
    );

    let projects = ix.projects();
    let summary: Vec<_> = projects
        .iter()
        .map(|p| {
            (
                p.path.as_str(),
                p.key.as_str(),
                p.folder.as_str(),
                p.parent.as_ref().map(VaultPath::as_str),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("projects/Solo/index.md", "solo", "projects/Solo", None),
            ("projects/web/index.md", "web", "projects/web", None),
            (
                "projects/web/landing/index.md",
                "landing",
                "projects/web/landing",
                Some("projects/web/index.md")
            ),
        ]
    );
}

#[test]
fn project_membership_agrees_with_the_project_resolver() {
    // R-3.2.21, R-3.1.39: the index and `Projects::project_of` share one walk, so the first
    // non-empty `@project` counts and a blank one falls back to the location in both.
    let text = "- [ ] a @project() @project(solo)\n- [ ] b @project( )\n  - [ ] c\n- [ ] d @project(nope)\n";
    let mut files = VAULT.to_vec();
    files.push(("projects/web/x.md", text));
    let ix = index(&files);
    let parsed = crate::format::ParsedNote::parse(vp("projects/web/x.md"), text);
    let project_of = |i: usize| {
        ix.task(&vp("projects/web/x.md"), i)
            .unwrap()
            .project()
            .cloned()
    };
    assert_eq!(project_of(0), Some(vp("projects/Solo/index.md")));
    assert_eq!(project_of(1), Some(vp("projects/web/index.md")));
    assert_eq!(project_of(2), Some(vp("projects/web/index.md")));
    assert_eq!(project_of(3), None);
    assert_eq!(parsed.tasks[0].project(), Some("solo"));
    assert_eq!(parsed.tasks[1].project(), None);
}

#[test]
fn open_task_counts_equal_the_project_query() {
    // R-3.10.5, R-3.2.11: the sidebar's counts are what `project:<key>` lists, less each listed
    // subtask whose parent task is listed too: that subtask is part of its parent's work, while
    // one filed into another project by its own @project counts there (product owner 2026-12-04,
    // R-3.6.60).
    let ix = index(&[
        (
            "projects/web/index.md",
            "---\ntype: project\nkey: web\n---\n# Website relaunch\n\n- [ ] Pick a CMS\n  - [ ] Compare three\n    - [ ] Read reviews\n- [ ] Draft copy\n- [x] Old task\n  - [ ] Under a done task\n",
        ),
        (
            "projects/web/Plan.md",
            "- [ ] Sitemap\n  - [ ] Pages\n  - [ ] Ask legal @project(legal)\n  - [ ] Sub page @project(sub)\n",
        ),
        (
            "projects/legal/index.md",
            "---\ntype: project\nkey: legal\n---\n# Legal\n",
        ),
        (
            "Inbox.md",
            "- [ ] Plan the party\n  - [ ] Book the hall @project(legal)\n",
        ),
        (
            "projects/web/sub/index.md",
            "---\ntype: project\nkey: sub\n---\n- [ ] In the sub-project\n",
        ),
    ]);
    let mut keys: Vec<String> = ix.projects().into_iter().map(|p| p.key).collect();
    keys.push("Website relaunch".into());
    keys.push("nope".into());
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let counts = ix.open_task_counts(&refs);
    for (k, n) in keys.iter().zip(&counts) {
        let q = format!("project:\"{k}\" is:open");
        // A listed task whose parent task is listed too is part of the parent's work.
        let listed = ix.query(&rq(&q), "sam", &UTC);
        let top = listed
            .iter()
            .filter(|h| {
                ix.task(&h.path, h.task)
                    .and_then(|t| t.parent_task())
                    .is_none_or(|p| !listed.iter().any(|o| o.path == h.path && o.line == p.line))
            })
            .count();
        assert_eq!(top, *n, "{k}");
    }
    // Website relaunch: Pick a CMS, Draft copy, Sitemap and the sub-project's task; none of its
    // four subtasks, nor "Ask legal", filed into Legal by its own @project.
    let web = keys.iter().position(|k| k == "web").unwrap();
    assert_eq!(counts[web], 4);
    // Legal: the two subtasks filed into it from other projects' notes and the Inbox, whose
    // parents are not Legal's work (review questions vault-core-session#1,
    // vault-core-query-index#1).
    let legal = keys.iter().position(|k| k == "legal").unwrap();
    assert_eq!(counts[legal], 2);
    // Sub: its own task and "Sub page", filed into it under Sitemap. Its chain is [sub, web] and
    // its parent's [web], so it counts for sub but not again for web (R-3.6.60).
    let sub = keys.iter().position(|k| k == "sub").unwrap();
    assert_eq!(counts[sub], 2);
    assert!(counts.iter().any(|n| *n > 1));
}

#[test]
fn a_marked_folder_inside_a_project_folder_rolls_up() {
    // R-3.2.21, R-3.1.36 (docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md): a folder whose index.md
    // has `type: project` is a sub-project; a note with `type: project` that is not an index.md,
    // and a vault-root index.md, are no projects (they used to be single-file projects).
    let ix = index(&[
        ("top/index.md", "---\ntype: project\nkey: all\n---\n# All\n"),
        (
            "top/a/index.md",
            "---\ntype: project\nkey: b\n---\n- [ ] in b\n",
        ),
        ("top/a/c.md", "- [ ] in c\n"),
        ("top/d.md", "---\ntype: project\nkey: d\n---\n- [ ] in d\n"),
        (
            "index.md",
            "---\ntype: project\nkey: root\n---\n- [ ] in root\n",
        ),
        ("loose.md", "- [ ] loose\n"),
    ]);
    assert_eq!(ix.projects().len(), 2);
    assert_eq!(ix.projects()[1].path, vp("top/a/index.md"));
    assert_eq!(ix.projects()[1].parent, Some(vp("top/index.md")));
    assert_eq!(titles(&ix, "project:all"), ["in c", "in b", "in d"]);
    assert_eq!(titles(&ix, "project:b"), ["in c", "in b"]);
    assert_eq!(titles(&ix, "project:root"), Vec::<String>::new());
    assert_eq!(titles(&ix, "project:none"), ["in root", "loose"]);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.22 link resolution, R-3.2.23 backlinks

#[test]
fn links_resolve_by_path_then_file_name_then_title() {
    // R-3.2.22
    let ix = index(&[
        ("a/Target.md", "# Shared title\n"),
        ("b/Target.md", "# Other\n"),
        ("c/Titled.md", "# Shared title\n"),
        ("d/note.md", "# Note D\n"),
        (
            "src.md",
            "[[a/Target]] [[b/Target.md]] [[target]] [[Shared Title]] [[Note D]] [[c/titled]] \
             [m](d/note.md) [up](../x.md) [[#Top]] [[Nowhere]] [[@t-zzzz]] <https://x.org> \
             [[d/note#H]] ![[Note D]]\n",
        ),
    ]);
    let resolved: Vec<_> = ix
        .links_from(&vp("src.md"))
        .into_iter()
        .map(|l| match l.resolved {
            Some(LinkTarget::Note(p) | LinkTarget::File(p)) => p.as_str().to_owned(),
            Some(LinkTarget::Task(p, i)) => format!("{p}#{i}"),
            None => "-".to_owned(),
        })
        .collect();
    assert_eq!(
        resolved,
        [
            "a/Target.md",
            "b/Target.md",
            // File name, case-insensitively, first in path order.
            "a/Target.md",
            // Title, first in path order.
            "a/Target.md",
            "d/note.md",
            // A path match ignores letter case (changed from an exact match by
            // docs/decisions/2026-11-27-one-link-resolver-matching-paths-ignoring-case.md).
            "c/Titled.md",
            "d/note.md",
            "-",
            "src.md",
            "-",
            "-",
            "-",
            "d/note.md",
            "d/note.md",
        ]
    );
    assert_eq!(ix.links_from(&vp("missing.md")).len(), 0);
}

#[test]
fn backlinks_cover_notes_tasks_and_task_links() {
    // R-3.2.23
    let ix = vault();
    let to_spec = ix.backlinks(&BacklinkTarget::Note(vp("projects/web/Spec.md")));
    let from: Vec<_> = to_spec
        .iter()
        .map(|b| (b.source.as_str(), b.task))
        .collect();
    assert_eq!(
        from,
        [("daily/2026-11-25.md", None), ("daily/2026-11-25.md", None)]
    );
    // A link in a task's description is that task's link.
    let to_landing = ix.backlinks(&BacklinkTarget::Note(vp("projects/web/landing/index.md")));
    assert_eq!(to_landing.len(), 1);
    assert_eq!(
        (to_landing[0].source.as_str(), to_landing[0].task),
        ("projects/web/Spec.md", Some(0))
    );
    let to_task = ix.backlinks(&BacklinkTarget::Task(tid("t-cms1")));
    assert_eq!(to_task.len(), 1);
    assert_eq!(
        (to_task[0].source.as_str(), to_task[0].task),
        ("daily/2026-11-25.md", Some(1))
    );
    assert_eq!(
        ix.links_from(&vp("daily/2026-11-25.md"))[0].resolved,
        Some(LinkTarget::Task(vp("projects/web/index.md"), 0))
    );
    assert_eq!(ix.backlinks(&BacklinkTarget::Note(vp("nope.md"))).len(), 0);
    // Self link.
    assert_eq!(
        ix.backlinks(&BacklinkTarget::Note(vp("daily/2026-11-25.md")))
            .len(),
        1
    );
}

#[test]
fn backlinks_find_extensionless_links_to_an_upper_case_extension() {
    // R-3.2.23, R-3.2.22 (docs/decisions/2026-11-27-one-link-resolver-matching-paths-ignoring-case.md):
    // `[x](Plan)` and `[[dir/Plan]]` resolve to `dir/Plan.MD`, so they are its backlinks.
    let ix = build(&BTreeMap::from([
        ("dir/Plan.MD".to_owned(), "# Plan\n".to_owned()),
        ("dir/a.md".to_owned(), "[x](Plan) [[dir/Plan]]\n".to_owned()),
    ]));
    for l in ix.links_from(&vp("dir/a.md")) {
        assert_eq!(l.resolved, Some(LinkTarget::Note(vp("dir/Plan.MD"))));
    }
    let back: Vec<(String, usize)> = ix
        .backlinks(&BacklinkTarget::Note(vp("dir/Plan.MD")))
        .into_iter()
        .map(|b| (b.source.as_str().to_owned(), b.link))
        .collect();
    assert_eq!(
        back,
        [("dir/a.md".to_owned(), 0), ("dir/a.md".to_owned(), 1)]
    );
}

// ---------------------------------------------------------------------------------------------
// R-3.2.24 search

#[test]
fn search_matches_word_prefixes_case_insensitively() {
    // R-3.2.24
    let ix = index(&[
        (
            "a.md",
            "# Café notes\nThe ÉLAN of mornings.\n- [ ] Draft copy\n  with details\n",
        ),
        ("b.md", "# Other\nDrafting words.\n"),
    ]);
    let hits = |q: &str, k| {
        ix.search(q, k)
            .into_iter()
            .map(|h| format!("{}{:?}", h.path, h.task))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        hits("draft", SearchKind::All),
        ["a.mdNone", "a.mdSome(0)", "b.mdNone"]
    );
    assert_eq!(hits("draft", SearchKind::Tasks), ["a.mdSome(0)"]);
    assert_eq!(hits("draft", SearchKind::Notes), ["a.mdNone", "b.mdNone"]);
    assert_eq!(hits("élan morn", SearchKind::All), ["a.mdNone"]);
    assert_eq!(hits("CAF", SearchKind::Notes), ["a.mdNone"]);
    assert_eq!(hits("details", SearchKind::Tasks), ["a.mdSome(0)"]);
    assert_eq!(hits("rafting", SearchKind::All), Vec::<String>::new());
    assert_eq!(hits("draft zebra", SearchKind::All), Vec::<String>::new());
    assert_eq!(hits("  ", SearchKind::All), Vec::<String>::new());
    assert_eq!(ix.search("café", SearchKind::Notes)[0].title, "Café notes");
    assert_eq!(ix.search("copy", SearchKind::Tasks)[0].title, "Draft copy");
}

// ---------------------------------------------------------------------------------------------
// R-3.2.25 query, sort and group

/// R-3.2.25: `sort: completed` puts the most recently completed first, reading `@cancelled`
/// when there is no `@done`, and tasks without a completion date last; `group: done` groups
/// by that date in the same order, serialised as `{"done": "YYYY-MM-DD"}`.
#[test]
fn query_sorts_and_groups_by_completion() {
    // R-3.2.25
    let ix = index(&[(
        "n.md",
        "- [x] a @done(2026-11-20)\n- [-] b @cancelled(2026-11-22)\n- [x] c\n- [ ] open\n",
    )]);
    assert_eq!(
        titles(&ix, "is:done or is:cancelled\nsort: completed"),
        ["b", "a", "c"]
    );
    let grouped = ix.query(&rq("is:done or is:cancelled\ngroup: done"), "", &UTC);
    let groups: Vec<_> = grouped
        .iter()
        .map(|h| (h.title.as_str(), h.group.clone()))
        .collect();
    assert_eq!(
        groups,
        [
            ("b", Some(GroupKey::Done(Some(date(2026, 11, 22))))),
            ("a", Some(GroupKey::Done(Some(date(2026, 11, 20))))),
            ("c", Some(GroupKey::Done(None))),
        ]
    );
    assert_eq!(
        serde_json::to_value(GroupKey::Done(Some(date(2026, 11, 22)))).unwrap(),
        serde_json::json!({"done": "2026-11-22"})
    );
}

/// R-3.1.3, R-3.1.36: `Index.md` is the folder's index note in any letter case, so a project
/// declared there is a project in the index, and editing its title refreshes the projects; the
/// index agrees with resolving every note.
#[test]
fn index_note_in_any_letter_case_is_a_project() {
    // R-3.1.3, R-3.1.36
    let home = "---\ntype: project\nkey: home\n---\n- [ ] Fix the tap\n";
    let web = "---\ntype: project\ntitle: Web\n---\n";
    let mut ix = index(&[
        ("areas/home/Index.md", home),
        ("areas/home/Chores.md", "- [ ] Mow\n"),
        ("projects/web/Index.md", web),
    ]);
    assert_eq!(titles(&ix, "project:home"), ["Mow", "Fix the tap"]);
    ix.upsert(
        vp("projects/web/Index.md"),
        "---\ntype: project\ntitle: Web site\n---\n",
    );
    let notes: Vec<crate::model::Note> = [
        ("areas/home/Index.md", home),
        ("areas/home/Chores.md", "- [ ] Mow\n"),
        (
            "projects/web/Index.md",
            "---\ntype: project\ntitle: Web site\n---\n",
        ),
    ]
    .iter()
    .map(|(p, c)| crate::format::ParsedNote::parse(vp(p), (*c).to_owned()).note())
    .collect();
    let (expected, _) = Projects::resolve(&notes);
    assert_eq!(ix.projects_resolved(), &expected);
    assert!(expected.list.iter().any(|p| p.title == "Web site"));
}

#[test]
fn r_3_2_25_sort_p_puts_high_first_and_none_last() {
    // R-3.2.25: high, medium, low, then no priority (the names' order, not their text's).
    let ix = index(&[(
        "a.md",
        "- [ ] none\n- [ ] low @p(low)\n- [ ] high @p(high)\n- [ ] odd @p(1)\n- [ ] medium @p(medium)\n",
    )]);
    assert_eq!(
        titles(&ix, "sort: p"),
        ["high", "medium", "low", "none", "odd"]
    );
}

#[test]
fn query_sorts_and_groups() {
    // R-3.2.25
    let ix = index(&[
        (
            "projects/p/index.md",
            "---\ntype: project\nkey: p\ntitle: Zeta\n---\n- [ ] z1 @p(medium)\n",
        ),
        (
            "projects/q/index.md",
            "---\ntype: project\nkey: q\ntitle: Alpha\n---\n- [ ] a1 @due(2026-11-30)\n- [ ] a2 @p(high) @due(2026-11-29)\n",
        ),
        (
            "r.md",
            "- [ ] loose @p(high) @due(2026-11-29)\n- [ ] none\n",
        ),
    ]);
    assert_eq!(titles(&ix, ""), ["z1", "a1", "a2", "loose", "none"]);
    assert_eq!(
        titles(&ix, "sort: p, due"),
        ["a2", "loose", "z1", "a1", "none"]
    );
    assert_eq!(
        titles(&ix, "sort: due"),
        ["a2", "loose", "a1", "z1", "none"]
    );
    assert_eq!(
        titles(&ix, "sort: title"),
        ["a1", "a2", "loose", "none", "z1"]
    );
    assert_eq!(
        titles(&ix, "sort: project, p"),
        ["a2", "a1", "z1", "loose", "none"]
    );
    let grouped = ix.query(&rq("sort: p\ngroup: project"), "", &UTC);
    let groups: Vec<_> = grouped
        .iter()
        .map(|h| (h.title.as_str(), h.group.clone()))
        .collect();
    assert_eq!(
        groups,
        [
            (
                "a2",
                Some(GroupKey::Project(Some(vp("projects/q/index.md"))))
            ),
            (
                "a1",
                Some(GroupKey::Project(Some(vp("projects/q/index.md"))))
            ),
            (
                "z1",
                Some(GroupKey::Project(Some(vp("projects/p/index.md"))))
            ),
            ("loose", Some(GroupKey::Project(None))),
            ("none", Some(GroupKey::Project(None))),
        ]
    );
    let by_due: Vec<_> = ix
        .query(&rq("group: due"), "", &UTC)
        .into_iter()
        .map(|h| (h.title, h.group))
        .collect();
    assert_eq!(
        by_due[0],
        ("a2".into(), Some(GroupKey::Due(Some(date(2026, 11, 29)))))
    );
    assert_eq!(by_due[1].0, "loose");
    assert_eq!(by_due[2].0, "a1");
    assert_eq!(by_due[4].1, Some(GroupKey::Due(None)));
    assert!(
        ix.query(&rq("group: none"), "", &UTC)
            .iter()
            .all(|h| h.group.is_none())
    );
    let hit = &ix.query(&rq("a2"), "", &UTC)[0];
    assert_eq!(
        (hit.line, hit.priority, hit.due, hit.project.clone()),
        (
            7,
            Some(crate::model::Priority::High),
            Some(date(2026, 11, 29)),
            Some(vp("projects/q/index.md"))
        )
    );
    let json = serde_json::to_string(&ix.query(&rq("a2\ngroup: due"), "", &UTC)).unwrap();
    assert!(json.contains("\"due\":\"2026-11-29\""), "{json}");
}

// ---------------------------------------------------------------------------------------------
// R-3.2.26 built-in lists

#[test]
fn inbox_agenda_views_and_notes() {
    // R-3.2.26
    let ix = vault();
    let inbox: Vec<_> = ix
        .inbox(TODAY, "", &UTC)
        .into_iter()
        .map(|h| h.title)
        .collect();
    // No project, open, no @start after today ("Later" starts 2026-12-01).
    assert_eq!(inbox, ["Call Bob #work/client", "Lost"]);
    let later: Vec<_> = ix
        .inbox(date(2026, 12, 1), "", &UTC)
        .into_iter()
        .map(|h| h.title)
        .collect();
    assert_eq!(later, ["Call Bob #work/client", "Lost", "Later"]);

    let agenda: Vec<_> = ix
        .agenda(date(2026, 11, 24), date(2026, 11, 28), "", &UTC)
        .into_iter()
        .map(|h| h.title)
        .collect();
    assert_eq!(
        agenda,
        ["Hero image", "Call Bob #work/client", "Write spec #writing"]
    );
    assert_eq!(
        ix.agenda(date(2026, 11, 26), date(2026, 11, 27), "", &UTC)
            .len(),
        0
    );

    let views = ix.views();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].title, "Today");
    assert_eq!(views[0].queries.len(), 2);
    assert_eq!(views[0].queries[0].line, 3);
    let q = views[0].queries[0].parsed.as_ref().unwrap();
    assert_eq!(q.group, Some(crate::query::Group::Project));
    assert_eq!(
        views[0].queries[1].parsed.as_ref().unwrap_err().key(),
        "query.unknown_key"
    );
    let other = Index::build(
        IndexConfig {
            views_dir: "projects/".into(),
            ..config()
        },
        vault_files(),
    );
    assert_eq!(other.views().len(), 4);

    let all: Vec<_> = ix
        .tasks_in_note(&vp("daily/2026-11-25.md"))
        .into_iter()
        .map(|h| h.status)
        .collect();
    assert_eq!(all.len(), 5);
    assert_eq!(all[3], TaskStatus::Done);
    assert_eq!(ix.tasks_in_note(&vp("nope.md")).len(), 0);

    let note = ix.note(&vp("projects/web/index.md")).unwrap();
    assert_eq!(
        (note.title.as_str(), note.note_type.as_deref(), note.tasks),
        ("Website relaunch", Some("project"), 1)
    );
    assert!(ix.note(&vp("nope.md")).is_none());
    let tagged = index(&[
        ("a.md", "---\ntags: [Work]\n---\nx\n"),
        ("b.md", "#work/client\n"),
        ("c.md", "#workshop\n"),
    ]);
    assert_eq!(tagged.notes_tagged("work"), [vp("a.md"), vp("b.md")]);
    assert_eq!(tagged.note(&vp("a.md")).unwrap().tags, ["Work"]);
}

// ---------------------------------------------------------------------------------------------
// R-3.2.27 cache

#[test]
fn cache_round_trips_and_rejects_anything_else() {
    // R-3.2.27
    let ix = vault();
    let bytes = ix.to_cache().unwrap();
    assert_eq!(Index::from_cache(&bytes, config()).unwrap(), ix);
    let text = String::from_utf8(bytes.clone()).unwrap();
    let bump = text.replacen(
        &format!("\"cache_version\":{CACHE_VERSION}"),
        "\"cache_version\":999",
        1,
    );
    assert_eq!(
        Index::from_cache(bump.as_bytes(), config()),
        Err(CacheError::Version)
    );
    let build = text.replacen(env!("CARGO_PKG_VERSION"), "0.0.0-other", 1);
    assert_eq!(
        Index::from_cache(build.as_bytes(), config()),
        Err(CacheError::Version)
    );
    assert_eq!(
        Index::from_cache(b"not json", config()),
        Err(CacheError::Corrupt)
    );
    assert_eq!(
        Index::from_cache(&bytes[..bytes.len() / 2], config()),
        Err(CacheError::Corrupt)
    );
    let tampered = text.replacen("Pick a CMS @p(medium)", "Pick a CMS @p(low)", 1);
    assert_ne!(tampered, text);
    assert_eq!(
        Index::from_cache(tampered.as_bytes(), config()),
        Err(CacheError::Corrupt)
    );
    assert_eq!(
        Index::from_cache(&Index::new(config()).to_cache().unwrap(), config()).unwrap(),
        Index::new(config())
    );
}

// ---------------------------------------------------------------------------------------------
// R-3.2.28 performance

/// R-3.2.28's vault: 10,000 notes and 50,000 tasks, most in project folders, one project archived.
fn ten_thousand_notes() -> Vec<(VaultPath, String)> {
    (0..10_000)
        .map(|i| {
            let area = i % 20;
            // Most notes sit in project folders under `projects/`, as R-3.1.36 lays work out,
            // so a build that recomputes the projects per note would show here.
            let folder = if area < 15 {
                format!("projects/area{area}")
            } else {
                format!("area{area}")
            };
            let path = if i < 20 {
                format!("{folder}/index.md")
            } else {
                format!("{folder}/note{i}.md")
            };
            let mut text = if i < 20 {
                // One project archived, so the lists' check for closed projects (R-3.2.31)
                // runs on every task.
                let status = if area == 14 { "status: archived\n" } else { "" };
                format!("---\ntype: project\nkey: area{area}\n{status}---\n# Area {area}\n")
            } else {
                format!(
                    "# Note {i}\n\nSome text about topic{} and [[Note {}]].\n\n## Tasks\n",
                    i % 100,
                    (i * 7) % 10_000
                )
            };
            for k in 0..5 {
                let _ = writeln!(
                    text,
                    "- [ ] Task {i}-{k} #tag{k} @due(2026-12-{:02}) @p({}) @est({}m)",
                    1 + (i + k) % 28,
                    ["high", "medium", "low"][k % 3],
                    15 * (k + 1)
                );
            }
            (vp(&path), text)
        })
        .collect()
}

/// R-3.2.28's queries: a filtered list, and lists of every open task sorted by keys that need
/// folding, a project lookup or many ties (a due date's).
const TEN_THOUSAND_QUERIES: &[&str] = &[
    "(due:<=2026-12-03 or start:today) is:open #tag1\nsort: p, due\ngroup: project",
    "is:open\nsort: title",
    "is:open\nsort: due",
    "is:open\nsort: project, title\ngroup: project",
];

/// The index of [`ten_thousand_notes`] and how long building it took.
fn ten_thousand_index() -> (Index, Duration) {
    let files = ten_thousand_notes();
    let start = Instant::now();
    let ix = Index::build(config(), files);
    let build = start.elapsed();
    assert_eq!(ix.len(), (10_000, 50_000));
    assert_eq!(ix.projects().len(), 20);
    (ix, build)
}

/// What R-3.2.28's query `text` finds in the index of [`ten_thousand_notes`]: how many tasks,
/// and the first one's title.
fn ten_thousand_query(ix: &Index, text: &str) -> (usize, Option<String>) {
    let hits = ix.query(&rq(text), "sam", &UTC);
    if text.starts_with("is:open") {
        // The archived project's 500 notes hold 2,500 open tasks (R-3.2.31).
        assert_eq!(hits.len(), 47_500, "{text:?}");
    } else {
        assert_ne!(hits.len(), 0, "{text:?}");
    }
    (hits.len(), hits.into_iter().next().map(|h| h.title))
}

/// R-3.2.28's vault indexed, queried and searched, its counts checked; timed in a release build
/// by the benchmark below. Its time bounds (20 times the budgets here, under coverage) moved there:
/// the coverage run shares the machine with the gate's other checks, so a time taken in it
/// measures them (1.4 s against its 1 s, 2026-12-13; decision
/// 2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone).
#[test]
fn ten_thousand_notes_fifty_thousand_tasks() {
    // R-3.2.28
    let (ix, _) = ten_thousand_index();
    for text in TEN_THOUSAND_QUERIES {
        ten_thousand_query(&ix, text);
    }
    assert!(ix.search("topic4", SearchKind::Notes).len() >= 100);
}

/// R-3.2.28's speed-ups keep a list's answer: the sort is stable on rows in path and line order,
/// so ties still go by path, then line; and each row's project, looked up once per note for the
/// tasks without a `@project` of their own or from a parent, is the one the task alone gives,
/// in notes inside and outside projects, with tokens on the task, on its parent, and none.
#[test]
fn r_3_2_28_a_list_keeps_its_ties_and_projects_when_read_fast() {
    let ix = index(&[
        ("projects/web/index.md", WEB_INDEX),
        ("projects/web/Spec.md", WEB_SPEC),
        ("projects/web/landing/index.md", SUB_INDEX),
        ("projects/solo/index.md", SOLO),
        (
            "projects/web/Mixed.md",
            "# Mixed\n\n- [ ] A one @due(2026-11-28)\n- [ ] B solo @project(solo) @due(2026-11-28)\n  - [ ] C under solo @due(2026-11-28)\n- [ ] D none @project(nope) @due(2026-11-28)\n- [ ] E web @due(2026-11-28)\n",
        ),
        ("Daily.md", DAILY),
        (
            "a/Plain.md",
            "# Plain\n\n- [ ] F loose @due(2026-11-28)\n- [ ] G web @project(web) @due(2026-11-28)\n",
        ),
    ]);
    for text in [
        "is:open",
        "is:open\nsort: due",
        "is:open\nsort: p",
        "is:open\nsort: title",
        "is:open\nsort: project, title\ngroup: project",
        "is:open\nsort: due\ngroup: due",
    ] {
        let hits = ix.query(&rq(text), "sam", &UTC);
        assert!(hits.len() > 10, "{text:?}");
        for h in &hits {
            let alone = ix.task_project(&h.path, h.task).map(|p| p.note.clone());
            assert_eq!(h.project, alone, "{text:?}: {} in {}", h.title, h.path);
        }
        // Equal keys keep path, then line, order: within each run of tasks the query cannot
        // tell apart (one group, one due date and priority), path and line only rise.
        if text == "is:open\nsort: due" || text == "is:open\nsort: due\ngroup: due" {
            for w in hits.windows(2) {
                if (w[0].due, &w[0].group) == (w[1].due, &w[1].group) {
                    assert!(
                        (&w[0].path, w[0].line) < (&w[1].path, w[1].line),
                        "{text:?}: {} before {}",
                        w[0].title,
                        w[1].title
                    );
                }
            }
        }
    }
    let project_of = |title: &str| {
        let hits = ix.query(&rq("is:open"), "sam", &UTC);
        hits.into_iter()
            .find(|h| h.title == title)
            .and_then(|h| h.project)
    };
    assert_eq!(project_of("A one"), Some(vp("projects/web/index.md")));
    assert_eq!(project_of("B solo"), Some(vp("projects/solo/index.md")));
    assert_eq!(
        project_of("C under solo"),
        Some(vp("projects/solo/index.md"))
    );
    assert_eq!(project_of("D none"), None);
    assert_eq!(project_of("F loose"), None);
    assert_eq!(project_of("G web"), Some(vp("projects/web/index.md")));
}

/// R-3.2.28: 10,000 notes and 50,000 tasks build under 10 s and answer each query and a search
/// under 50 ms in a release build, alone on the machine (`make scale`). A query or search is timed
/// warm (a query the fastest of five warm runs), its first run reported (product owner 2026-12-13, "time it warm like search, first run
/// reported"; decision 2026-12-13-a-query-s-bound-is-checked-on-its-warm-run-as-search-s): a
/// first run after the build also pays for the allocator's fresh memory.
#[test]
#[ignore = "release-build benchmark: `make scale`"]
fn scale_r_3_2_28_ten_thousand_notes_fifty_thousand_tasks() {
    let (ix, build) = ten_thousand_index();
    test_support::bench::within("index build", build, Duration::from_secs(10));
    // The fastest of five warm runs: the second run still paid for the allocator's growing
    // (about 55 ms; 41 ms from the third on, 2026-12-13), and interference only adds time
    // (decision 2026-12-04-timing-claims-take-the-best-run-and-run-alone).
    let queries =
        test_support::bench::first_and_best_of("query", TEN_THOUSAND_QUERIES, 5, |text| {
            ten_thousand_query(&ix, text)
        });
    test_support::bench::within("query (warm)", queries.warm, Duration::from_millis(50));
    let search = test_support::bench::first_and_warm("search", &["topic4"], |text| {
        ix.search(text, SearchKind::Notes).len()
    });
    test_support::bench::within("search (warm)", search.warm, Duration::from_millis(50));
    eprintln!("perf: build {build:?}, worst query {queries:?}, search {search:?}");
}

// ---------------------------------------------------------------------------------------------
// Properties

const PATHS: &[&str] = &[
    "Inbox.md",
    "projects/web/Index.md",
    "areas/x/Index.md",
    "areas/x/y.md",
    "notes/A.md",
    "projects/web/index.md",
    "projects/web/Spec.md",
    "projects/web/sub/index.md",
    "projects/web/sub/x.md",
    "projects/Solo/index.md",
    "views/Today.md",
    "daily/2026-11-25.md",
    "notes/B.MD",
    // R-3.1.75: notes in the templates folder (any depth, letter case ignored) keep their tasks
    // out of the derived tables, so their adds and removes are under the property too.
    "templates/Meeting.md",
    "Templates/sub/Daily.md",
];

const LINES: &[&str] = &[
    "- [ ] Draft [[Landing page]] #work @due(2026-11-28) @p(high) @id(t-aaaa)\n",
    "  - [x] Sub done @done(2026-11-20)\n",
    // R-3.2.41: an open nested line, so histories put open subtasks under closed tasks and the
    // counters that count them as closed with their tree are under the property.
    "  - [ ] Sub open @due(2026-11-24)\n",
    "- [ ] Link [[@t-aaaa]] @project(web)\n",
    "- [ ] Follow [[@t-bbbb]] @assign(sam) @est(2h)\n",
    "See [a](../notes/A.md) and [[Spec]] and [[A]].\n",
    "## Section\n",
    "- [-] Gone @est(30m) @id(t-bbbb)\n",
    "- [ ] Other @project(nope) @assign(alex) #work/client\n",
    "  Description with [[Web]] words\n",
    "- [ ] Later @start(2026-12-01) @p(low)\n",
    "- [ ] Waiting on it @status(Waiting) @p(medium)\n",
    "- [x] Ticked by hand @status(blocked)\n",
    "- [ ] Odd @status(Someday)\n",
    "- [ ] Waits @blocked-by(t-aaaa) @blocked-by(t-bbbb) @blocked-by(t-gone) @id(t-cccc)\n",
    "- [ ] Loops @blocked-by(t-cccc) @blocked-by(bad)\n",
    "```query\nis:open\nsort: due\n```\n",
    "[[#Section]] [[projects/web/Spec]] ![[Solo]]\n",
    "Plain café text\n",
    "Case [b](../NOTES/a) [[Projects/Web/spec]] [c](B) [[notes/b]] [[b.md]]\n",
];

fn arb_content() -> impl Strategy<Value = String> {
    let front = prop::sample::select(vec![
        "",
        "---\ntype: project\nkey: web\n---\n",
        "---\ntype: project\n---\n",
        "---\ntags: [work]\nid: n-abcd\n---\n",
        "---\ntype: project\ntitle: Web site\n---\n",
        "---\ntype: project\ntitle: Web site\nstatus: active\n---\n",
        "---\ntype: project\nstatus: archived\n---\n",
        "---\ntype: project\nkey: web\nstatus: Done\n---\n",
        // R-3.1.77: a procedure's tasks leave the derived tables by its content, not its path,
        // so an upsert that marks or unmarks one is under the property too.
        "---\ntype: procedure\n---\n",
        "---\ntype: procedure\ntags: [work]\n---\n",
    ]);
    let title = prop::sample::select(vec!["", "# Landing page\n", "# Spec\n", "# Web\n", "# A\n"]);
    (
        front,
        title,
        prop::collection::vec(prop::sample::select(LINES.to_vec()), 0..6),
    )
        .prop_map(|(f, t, lines)| format!("{f}{t}{}", lines.concat()))
}

fn arb_vault() -> impl Strategy<Value = BTreeMap<String, String>> {
    prop::collection::btree_map(
        prop::sample::select(PATHS.to_vec()).prop_map(str::to_owned),
        arb_content(),
        0..PATHS.len(),
    )
}

/// Queries over the generated vault's vocabulary.
fn arb_vault_query() -> impl Strategy<Value = String> {
    let term = prop::sample::select(vec![
        "is:open",
        "is:done",
        "is:cancelled",
        "#work",
        "project:web",
        "project:none",
        "project:solo",
        "links:[[Landing page]]",
        "links:Spec",
        "p:>=medium",
        "p:low",
        "status:waiting",
        "status:none",
        "status:Someday",
        "is:blocked",
        "due:<=today",
        "due:none",
        "start:>today",
        "assign:me",
        "assign:none",
        "has:est",
        "field:est>1h",
        "draft",
        "\"description with\"",
        "vault:Personal",
        "note:Spec",
        "in:projects",
        "done:last7d",
        "due:this-week",
    ]);
    let neg = prop::bool::ANY;
    prop::collection::vec((neg, term), 1..4).prop_flat_map(|terms| {
        let joined: Vec<String> = terms
            .into_iter()
            .map(|(n, t)| format!("{}{t}", if n { "-" } else { "" }))
            .collect();
        (Just(joined), prop::bool::ANY).prop_map(|(j, or)| j.join(if or { " or " } else { " " }))
    })
}

fn build(v: &BTreeMap<String, String>) -> Index {
    Index::build(config(), v.iter().map(|(p, c)| (vp(p), c.clone())))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// R-3.2.19: upserts and removes in any order, with older versions in between, end in the
    /// same index as a fresh build of the final files.
    #[test]
    fn incremental_updates_equal_a_rebuild(
        history in prop::collection::vec((prop::sample::select(PATHS.to_vec()), prop::option::of(arb_content())), 0..12),
        target in arb_vault(),
        order in Just(()).prop_perturb(|(), mut rng| { let mut v: Vec<usize> = (0..PATHS.len()).collect(); for i in (1..v.len()).rev() { v.swap(i, (rng.next_u32() as usize) % (i + 1)); } v }),
    ) {
        let mut ix = Index::new(config());
        for (path, content) in &history {
            match content {
                Some(c) => { ix.upsert(vp(path), c.clone()); }
                None => { ix.remove(&vp(path)); }
            }
        }
        for i in order {
            let path = PATHS[i];
            match target.get(path) {
                Some(c) => { ix.upsert(vp(path), c.clone()); }
                None => { ix.remove(&vp(path)); }
            }
        }
        prop_assert_eq!(ix, build(&target));
    }

    /// R-3.1.36, R-3.2.21: after any history of upserts and removes, the index's projects are
    /// the projects resolved over every note in the vault, so the index's refresh triggers miss
    /// no change (an `Index.md` in any letter case, a title edit, a folder's first or last note).
    #[test]
    fn incremental_projects_equal_resolving_every_note(
        history in prop::collection::vec((prop::sample::select(PATHS.to_vec()), prop::option::of(arb_content())), 0..16),
    ) {
        let mut ix = Index::new(config());
        let mut vault: BTreeMap<&str, String> = BTreeMap::new();
        for (path, content) in &history {
            if let Some(c) = content {
                ix.upsert(vp(path), c.clone());
                vault.insert(path, c.clone());
            } else {
                ix.remove(&vp(path));
                vault.remove(path);
            }
            let notes: Vec<crate::model::Note> = vault
                .iter()
                .map(|(p, c)| crate::format::ParsedNote::parse(vp(p), c.clone()).note())
                .collect();
            let (expected, _) = Projects::resolve(&notes);
            prop_assert_eq!(ix.projects_resolved(), &expected);
        }
    }

    /// R-3.2.19: removing a file and adding it back restores the index exactly.
    #[test]
    fn remove_then_upsert_restores(v in arb_vault(), pick in any::<prop::sample::Index>()) {
        let ix = build(&v);
        if let Some((path, content)) = v.iter().nth(pick.index(v.len().max(1))) {
            let mut changed = ix.clone();
            changed.remove(&vp(path));
            changed.upsert(vp(path), content.clone());
            prop_assert_eq!(changed, ix);
        }
    }

    /// R-3.2.23: every resolved link appears in its target's backlinks, and every backlink
    /// resolves to its target.
    #[test]
    fn backlinks_mirror_links(v in arb_vault()) {
        let ix = build(&v);
        let mut expected: BTreeSet<(BacklinkTarget, VaultPath, usize)> = BTreeSet::new();
        for path in ix.paths() {
            for (i, l) in ix.links_from(path).into_iter().enumerate() {
                if l.kind == crate::model::LinkKind::Task {
                    expected.insert((BacklinkTarget::Task(tid(&l.target)), path.clone(), i));
                } else if let Some(LinkTarget::Note(n)) = l.resolved {
                    expected.insert((BacklinkTarget::Note(n), path.clone(), i));
                }
            }
        }
        let mut actual = BTreeSet::new();
        let targets: Vec<BacklinkTarget> = ix.paths().cloned().map(BacklinkTarget::Note)
            .chain(["t-aaaa", "t-bbbb"].map(|t| BacklinkTarget::Task(tid(t))))
            .collect();
        for t in targets {
            for b in ix.backlinks(&t) {
                actual.insert((t.clone(), b.source, b.link));
            }
        }
        prop_assert_eq!(actual, expected);
    }

    /// R-3.2.25: sorting and grouping keep exactly the tasks the filter matches (the filter's
    /// own accessors are checked against the parsed notes in `task_views_agree_with_the_parsed_notes`).
    #[test]
    fn sorting_keeps_exactly_the_matched_set(v in arb_vault(), text in arb_vault_query(), today in crate::query::tests::arb_date()) {
        let ix = build(&v);
        let q = parse(&text).unwrap().resolve_dates(today, Weekday::Monday);
        let got: BTreeSet<(VaultPath, usize)> = ix.query(&q, "sam", &UTC).into_iter().map(|h| (h.path, h.task)).collect();
        // A list leaves out the open tasks of closed projects it does not name (R-3.2.31).
        let naive: BTreeSet<(VaultPath, usize)> = ix.tasks()
            .filter(|t| q.lists(t, "sam"))
            .map(|t| (t.note_path().clone(), t.position()))
            .collect();
        prop_assert_eq!(got.len(), ix.query(&q, "sam", &UTC).len());
        prop_assert_eq!(got, naive);
    }

    /// R-3.2.25: generated queries of every shape run over the index without panicking.
    #[test]
    fn any_query_runs(v in arb_vault(), q in crate::query::tests::arb_query()) {
        let ix = build(&v);
        let _ = ix.query(&q.resolve_dates(TODAY, Weekday::Sunday), "sam", &UTC);
    }

    /// R-3.2.25: what a query reads from an indexed task is what the note's own parse says,
    /// so the filter is evaluated on the right data, independently of `TaskRef`.
    #[test]
    fn task_views_agree_with_the_parsed_notes(v in arb_vault()) {
        let ix = build(&v);
        for (path, content) in &v {
            let parsed = crate::format::ParsedNote::parse(vp(path), content.clone());
            let hidden = !ix.tasks().any(|t| t.note_path() == &vp(path));
            for (k, task) in parsed.tasks.iter().enumerate() {
                let t = ix.task(&vp(path), k).expect("every parsed task is indexed");
                // R-3.2.41: an open task under a done or cancelled one counts with the nearest
                // such task above it (its status and completion, no in-between status); its
                // own checkbox is still the parse's. A template's or procedure's tasks are in no
                // list or count (R-3.1.75, R-3.1.77), so they keep their own.
                let mut settled = task;
                if task.status == TaskStatus::Open && !hidden {
                    let mut up = task.parent;
                    while let Some(p) = up {
                        let above = &parsed.tasks[p];
                        if above.status != TaskStatus::Open {
                            settled = above;
                            break;
                        }
                        up = above.parent;
                    }
                }
                prop_assert_eq!(t.checkbox(), task.status);
                prop_assert_eq!(t.closed_by_ancestor(), !std::ptr::eq(settled, task));
                prop_assert_eq!(t.status(), settled.status);
                prop_assert_eq!(TaskView::title(&t), task.title.as_str());
                prop_assert_eq!(t.due(), task.due().map(|d| d.date()));
                prop_assert_eq!(t.start(), task.start().map(|d| d.date()));
                prop_assert_eq!(t.done(), settled.done().map(|d| d.date()));
                prop_assert_eq!(t.priority(), task.priority());
                let statuses = crate::vault::default_statuses();
                let shown = if std::ptr::eq(settled, task) { task.shown_status(&statuses) } else { None };
                prop_assert_eq!(t.status_name(), shown);
                let tags: Vec<&str> = t.tags().collect();
                let parsed_tags: Vec<&str> = task.tags.iter().map(crate::model::Tag::as_str).collect();
                prop_assert_eq!(tags, parsed_tags);
                prop_assert_eq!(TaskView::path(&t), path.as_str());
                prop_assert_eq!(t.note_title(), parsed.title.as_str());
            }
            prop_assert!(ix.task(&vp(path), parsed.tasks.len()).is_none());
        }
    }

    /// R-3.2.27: the cache gives back an equal index.
    #[test]
    fn cache_round_trips(v in arb_vault()) {
        let ix = build(&v);
        prop_assert_eq!(Index::from_cache(&ix.to_cache().unwrap(), config()).unwrap(), ix);
    }
}

#[test]
fn headings_notes_and_project_briefs() {
    // R-3.2.24
    let ix = vault();
    let hits = ix.search_headings("tas");
    assert_eq!(hits.len(), 1);
    assert_eq!(
        (
            hits[0].path.as_str(),
            hits[0].line,
            hits[0].text.as_str(),
            hits[0].note_title.as_str()
        ),
        ("projects/web/index.md", 8, "Tasks", "Website relaunch")
    );
    assert_eq!(ix.search_headings("website re").len(), 1);
    assert_eq!(ix.search_headings(" ").len(), 0);
    assert_eq!(ix.notes().len(), 6);
    assert_eq!(ix.source(&vp("projects/Solo/index.md")), Some(SOLO));
    assert_eq!(ix.source(&vp("nope.md")), None);
    // R-3.2.21
    let spec = ix.task(&vp("projects/web/Spec.md"), 0).unwrap();
    assert_eq!(spec.project_brief(), Some(("web", "Website relaunch")));
    assert_eq!(
        ix.task(&vp("daily/2026-11-25.md"), 0)
            .unwrap()
            .project_brief(),
        None
    );
}

#[test]
fn r_3_2_12_links_match_every_name_the_note_resolves_by() {
    // R-3.2.12, R-3.2.22: a task linking by title matches `links:` by stem, file name or path.
    let ix = index(&[
        ("notes/alpha.md", "# Alpha Plan\n"),
        ("t.md", "- [ ] Read [[Alpha Plan]]\n"),
    ]);
    for q in [
        "links:[[Alpha Plan]]",
        "links:[[alpha]]",
        "links:[[alpha.md]]",
        "links:[[notes/alpha]]",
        "links:[[notes/alpha.md]]",
    ] {
        assert_eq!(titles(&ix, q), ["Read [[Alpha Plan]]"], "{q}");
    }
    assert_eq!(titles(&ix, "links:[[beta]]"), Vec::<String>::new());
}

#[test]
fn r_3_2_12_links_never_match_another_note_with_the_same_stem() {
    // R-3.2.12, R-3.2.22: `[[Plan]]` and `[[index]]` resolve to the first note in path order, so
    // a task linking the other one does not match them.
    let ix = index(&[
        ("a/Plan.md", "# Plan A\n"),
        ("b/Plan.md", "# Plan B\n"),
        ("projects/Mobile/index.md", "# Mobile\n"),
        ("projects/Web/index.md", "# Web\n"),
        (
            "t.md",
            "- [ ] Read [[b/Plan]]\n- [ ] Ship [[projects/Web/index]]\n- [ ] Plan [[a/Plan]]\n",
        ),
    ]);
    assert_eq!(titles(&ix, "links:[[Plan]]"), ["Plan [[a/Plan]]"]);
    assert_eq!(titles(&ix, "links:[[b/Plan]]"), ["Read [[b/Plan]]"]);
    assert_eq!(titles(&ix, "links:[[index]]"), Vec::<String>::new());
    assert_eq!(
        titles(&ix, "links:[[Web]]"),
        ["Ship [[projects/Web/index]]"]
    );
}

#[test]
fn nfd_tags_and_titles_match_nfc_query_text() {
    // R-3.2.8: one folding (NFC, then lower case) for queries and the index. Hangul decomposes
    // into letters, so its NFD form is still one tag.
    let nfd_tag = "\u{1112}\u{1161}\u{11ab}"; // 한, decomposed
    let nfd_title = "Cafe\u{301} notes";
    let ix = index(&[(
        "n.md",
        &format!("# {nfd_title}\n- [ ] Order #{nfd_tag}/beans\n"),
    )]);
    let order = [format!("Order #{nfd_tag}/beans")];
    assert_eq!(titles(&ix, "#\u{d55c}"), order);
    assert_eq!(titles(&ix, "note:\"CAFÉ notes\""), order);
}

#[test]
fn from_cache_uses_the_callers_config() {
    // R-3.2.19, R-3.2.27: a vault renamed in config.toml answers `vault:` by its new name.
    let ix = vault();
    let bytes = ix.to_cache().unwrap();
    let renamed = IndexConfig {
        vault: "Renamed".into(),
        views_dir: "views".into(),
        statuses: vec!["Doing".into()],
        ..IndexConfig::default()
    };
    let loaded = Index::from_cache(&bytes, renamed.clone()).unwrap();
    assert_eq!(loaded.config(), &renamed);
    assert_ne!(
        loaded
            .query(&rq("vault:renamed is:open"), "sam", &UTC)
            .len(),
        0
    );
    assert_eq!(loaded.query(&rq("vault:personal"), "sam", &UTC).len(), 0);
}

#[test]
fn set_config_takes_in_a_new_name_without_reindexing() {
    // R-3.3.88: a vault renamed in config.toml answers `vault:` by its new name at once.
    let mut ix = vault();
    assert!(
        !ix.set_config(ix.config().clone()),
        "the same settings change nothing"
    );
    let renamed = IndexConfig {
        vault: "Renamed".into(),
        ..ix.config().clone()
    };
    assert!(ix.set_config(renamed.clone()));
    assert_eq!(ix.config(), &renamed);
    assert_ne!(ix.query(&rq("vault:renamed is:open"), "sam", &UTC).len(), 0);
    assert_eq!(ix.query(&rq("vault:personal"), "sam", &UTC).len(), 0);
}

/// An edit to a cache's JSON.
type CacheEdit = Box<dyn Fn(&mut serde_json::Value)>;

#[test]
fn from_cache_rejects_records_that_disagree_with_themselves() {
    // R-3.2.27: each consistency check refuses the cache on its own.
    let ix = vault();
    let good: serde_json::Value = serde_json::from_slice(&ix.to_cache().unwrap()).unwrap();
    let with_tasks = good["files"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f["tasks"].as_array().is_some_and(|t| !t.is_empty()))
        .unwrap();
    let with_links = good["files"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| {
            f["links"]
                .as_array()
                .is_some_and(|l| l.iter().any(|l| !l["task"].is_null()))
        })
        .unwrap();
    let edits: Vec<(&str, CacheEdit)> = vec![
        (
            "a task whose parent is not before it",
            Box::new(move |v| v["files"][with_tasks]["tasks"][0]["parent"] = 0.into()),
        ),
        (
            "a link whose task is out of range",
            Box::new(move |v| {
                let n = v["files"][with_links]["tasks"].as_array().unwrap().len();
                let links = v["files"][with_links]["links"].as_array_mut().unwrap();
                let l = links.iter_mut().find(|l| !l["task"].is_null()).unwrap();
                l["task"] = n.into();
            }),
        ),
        (
            "a path that is not markdown",
            Box::new(|v| v["files"][0]["path"] = "x.txt".into()),
        ),
        (
            "a duplicate path",
            Box::new(|v| {
                let first = v["files"][0].clone();
                v["files"].as_array_mut().unwrap().push(first);
            }),
        ),
        (
            "a body past the end of the text",
            Box::new(|v| {
                let len = v["files"][0]["source"].as_str().unwrap().len();
                v["files"][0]["body_start"] = (len + 1).into();
            }),
        ),
    ];
    for (what, edit) in edits {
        let mut v = good.clone();
        edit(&mut v);
        assert_ne!(v, good, "{what}: the edit changed nothing");
        let bytes = serde_json::to_vec(&v).unwrap();
        assert_eq!(
            Index::from_cache(&bytes, config()),
            Err(CacheError::Corrupt),
            "{what}"
        );
    }
}

#[test]
fn a_table_row_that_looks_like_a_task_is_not_indexed() {
    // R-3.1.69: the index reads tasks from the same parse, so a table holds none; a task after
    // the table (a list item starts a list there) is one.
    let ix = index(&[(
        "a.md",
        "| a | b |\n|---|---|\n| - [ ] x | y |\n| [ ] z | - [x] w |\n- [ ] real\n",
    )]);
    assert!(
        ix.task(&vp("a.md"), 0)
            .is_some_and(|t| TaskView::title(&t) == "real")
    );
    assert!(ix.task(&vp("a.md"), 1).is_none());
}

// ---------------------------------------------------------------------------------------------
// R-3.2.32 the task tree in query results

#[test]
fn r_3_2_32_hits_carry_parent_subtasks_depth_and_progress() {
    // R-3.2.32
    let ix = index(&[(
        "a.md",
        "# A\n- [ ] Parent @id(t-1111)\n  - [x] One @done(2026-11-20)\n  - [ ] Two\n    - [ ] Deep\n  - [-] Three\n- [ ] Alone\n",
    )]);
    let hits = ix.query(&rq("is:open or is:done or is:cancelled"), "", &UTC);
    let by = |title: &str| hits.iter().find(|h| h.title == title).unwrap();
    let parent = by("Parent");
    assert_eq!(parent.parent, None);
    assert_eq!(parent.depth, 0);
    assert_eq!(parent.progress, Some(Progress { done: 2, total: 3 }));
    assert_eq!(
        parent
            .subtasks
            .iter()
            .map(|s| (s.line, s.title.as_str(), s.status))
            .collect::<Vec<_>>(),
        [
            (3, "One", TaskStatus::Done),
            (4, "Two", TaskStatus::Open),
            (6, "Three", TaskStatus::Cancelled)
        ]
    );
    let deep = by("Deep");
    assert_eq!(deep.depth, 2);
    assert_eq!(
        deep.parent.as_ref().map(|p| (p.line, p.title.as_str())),
        Some((4, "Two"))
    );
    assert_eq!(by("Two").progress, Some(Progress { done: 0, total: 1 }));
    assert_eq!(
        by("Two").parent.as_ref().and_then(|p| p.id.clone()),
        Some(tid("t-1111"))
    );
    assert_eq!(by("Alone").progress, None);
    assert_eq!(by("Alone").subtasks, []);
}

#[test]
fn r_3_2_33_hits_carry_assignees_people_and_agents_alike() {
    // R-3.2.33: an agent is an assignee like a person, `agent:<name>`; `assign:` finds either.
    let ix = index(&[(
        "a.md",
        "- [ ] Review @assign(sam) @assign(agent:claude)\n- [ ] Draft @assign(agent:claude)\n- [ ] Free\n",
    )]);
    let hits = ix.query(&rq("assign:agent:claude"), "", &UTC);
    assert_eq!(
        hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(),
        ["Review", "Draft"]
    );
    assert_eq!(hits[0].assignees, ["sam", "agent:claude"]);
    assert_eq!(titles(&ix, "assign:none"), ["Free"]);
    assert_eq!(titles(&ix, "-assign:agent:claude"), ["Free"]);
    // The canonical text reads back the same (R-3.2.18).
    let q = parse("assign:agent:claude -status:blocked").unwrap();
    assert_eq!(parse(&q.to_string()).unwrap(), q);
}

proptest! {
    /// R-3.2.32: whatever the nesting, each hit's parent, depth, subtasks and progress are the
    /// parser's tree (R-3.1.19), and its progress counts its direct subtasks' states.
    #[test]
    fn r_3_2_32_the_tree_is_the_parsers(
        shape in prop::collection::vec((0usize..5, 0u8..3), 1..30),
    ) {
        let mut text = String::from("# N\n");
        let mut depth = 0usize;
        for (i, (d, state)) in shape.iter().enumerate() {
            depth = if i == 0 { 0 } else { (*d).min(depth + 1) };
            let mark = ["[ ]", "[x]", "[-]"][usize::from(*state)];
            let _ = writeln!(text, "{}- {mark} T{i}", "  ".repeat(depth));
        }
        let parsed = crate::format::ParsedNote::parse(vp("n.md"), text.clone());
        let ix = index(&[("n.md", &text)]);
        let hits = ix.query(&rq("is:open or is:done or is:cancelled"), "", &UTC);
        prop_assert_eq!(hits.len(), parsed.tasks.len());
        for h in &hits {
            let t = &parsed.tasks[h.task];
            prop_assert_eq!(h.parent.as_ref().map(|p| p.line), t.parent.map(|p| parsed.tasks[p].location.line));
            let mut d = 0u32;
            let mut at = t.parent;
            while let Some(p) = at { d += 1; at = parsed.tasks[p].parent; }
            prop_assert_eq!(h.depth, d);
            let lines: Vec<u32> = t.subtasks.iter().map(|&s| parsed.tasks[s].location.line).collect();
            prop_assert_eq!(h.subtasks.iter().map(|s| s.line).collect::<Vec<_>>(), lines);
            let closed = t.subtasks.iter().filter(|&&s| parsed.tasks[s].status != TaskStatus::Open).count();
            let expected = (!t.subtasks.is_empty()).then(|| Progress {
                done: u32::try_from(closed).unwrap(),
                total: u32::try_from(t.subtasks.len()).unwrap(),
            });
            prop_assert_eq!(h.progress, expected);
        }
    }
}

#[test]
fn r_3_2_32_deep_nesting_costs_no_quadratic_work() {
    // R-3.2.32: 40 chains of 250 nested tasks (10,000 tasks, nesting 250 deep): a query that
    // lists them all, each with its depth and progress, stays within the R-3.2.28 budget.
    let slack: u64 = if cfg!(debug_assertions) { 20 } else { 1 };
    let files: Vec<(VaultPath, String)> = (0..40)
        .map(|n| {
            let mut text = format!("# Chain {n}\n");
            for d in 0..250 {
                let _ = writeln!(text, "{}- [ ] T{n}-{d}", "  ".repeat(d));
            }
            (vp(&format!("c{n}.md")), text)
        })
        .collect();
    let ix = Index::build(config(), files);
    let q = rq("is:open");
    let start = Instant::now();
    let hits = ix.query(&q, "", &UTC);
    let took = start.elapsed();
    assert_eq!(hits.len(), 10_000);
    assert_eq!(hits.iter().map(|h| h.depth).max(), Some(249));
    assert!(
        took < Duration::from_millis(50 * slack),
        "query took {took:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// R-3.2.34 blockers

/// A task of the blocker model: note, line, checkbox (0 open), own id, blocker ids.
type BlockerRow = (String, u32, u8, Option<u8>, Vec<u8>);

proptest! {
    /// R-3.2.34, R-3.1.70: for any graph of blockers (missing ids, duplicate ids, closed
    /// blockers, cycles and self-loops included), a task is blocked exactly when it is open and
    /// one of its `@blocked-by` ids names, as the first task in path order with that id, an open
    /// task; `blocks` is the reverse of the resolved edges.
    #[test]
    fn r_3_2_34_blocked_is_having_an_open_resolvable_blocker(
        tasks in prop::collection::vec(
            (0usize..3, 0u8..3, prop::option::of(0u8..8), prop::collection::vec(0u8..10, 0..4)),
            1..16,
        ),
    ) {
        let id = |n: u8| format!("t-{n:04}");
        let mut notes: BTreeMap<String, String> = BTreeMap::new();
        for (note, state, own, blockers) in &tasks {
            let mark = ["[ ]", "[x]", "[-]"][usize::from(*state)];
            let mut line = format!("- {mark} T");
            for b in blockers {
                let _ = write!(line, " @blocked-by({})", id(*b));
            }
            if let Some(o) = own {
                let _ = write!(line, " @id({})", id(*o));
            }
            let text = notes.entry(format!("n{note}.md")).or_default();
            let _ = writeln!(text, "{line}");
        }
        let ix = build(&notes);
        // The model: tasks in path then document order, as (note, line, state, own id, ids).
        let mut model: Vec<BlockerRow> = Vec::new();
        for path in notes.keys() {
            let mut line = 0;
            for (note, state, own, blockers) in &tasks {
                if format!("n{note}.md") == *path {
                    line += 1;
                    model.push((path.clone(), line, *state, *own, blockers.clone()));
                }
            }
        }
        let resolve = |b: u8| model.iter().position(|m| m.3 == Some(b));
        for t in ix.tasks() {
            let at = model
                .iter()
                .position(|m| m.0 == t.note_path().as_str() && m.1 == t.line())
                .unwrap();
            let m = &model[at];
            let expected = m.2 == 0 && m.4.iter().any(|&b| resolve(b).is_some_and(|r| model[r].2 == 0));
            prop_assert_eq!(t.is_blocked(), expected, "task {:?}", m);
            let blockers: Vec<Option<(String, u32)>> = t
                .blockers()
                .into_iter()
                .map(|b| b.task.map(|x| (x.path.as_str().to_owned(), x.line)))
                .collect();
            let mut seen = Vec::new();
            let expected_blockers: Vec<Option<(String, u32)>> = m
                .4
                .iter()
                .filter(|b| { let new = !seen.contains(*b); seen.push(**b); new })
                .map(|&b| resolve(b).map(|r| (model[r].0.clone(), model[r].1)))
                .collect();
            prop_assert_eq!(blockers, expected_blockers);
            let blocks: Vec<(String, u32)> = t
                .blocks()
                .into_iter()
                .map(|x| (x.path.as_str().to_owned(), x.line))
                .collect();
            let expected_blocks: Vec<(String, u32)> = model
                .iter()
                .filter(|o| o.4.iter().any(|&b| resolve(b) == Some(at)))
                .map(|o| (o.0.clone(), o.1))
                .collect();
            prop_assert_eq!(blocks, expected_blocks);
            // Blocking: an open task waits on it through an id that resolves to it.
            let blocking = model.iter().any(|o| o.2 == 0 && o.4.iter().any(|&b| resolve(b) == Some(at)));
            prop_assert_eq!(t.is_blocking(), blocking, "task {:?}", m);
        }
        let listed: Vec<(String, u32)> = ix
            .query(&rq("is:blocked"), "", &UTC)
            .into_iter()
            .map(|h| (h.path.as_str().to_owned(), h.line))
            .collect();
        let expected: Vec<(String, u32)> = ix
            .tasks()
            .filter(TaskRef::is_blocked)
            .map(|t| (t.note_path().as_str().to_owned(), t.line()))
            .collect();
        prop_assert_eq!(listed, expected);
    }
}

#[test]
fn r_3_2_34_thousands_of_blockers_cost_a_lookup_per_edge() {
    // R-3.2.34, R-3.2.28: 10,000 tasks with three blockers each (30,000 edges), one ring
    // through all of them and a hub that blocks every task: `is:blocked`, every row's
    // blockers and the hub's `blocks` stay within the R-3.2.28 query budget.
    let slack: u64 = if cfg!(debug_assertions) { 20 } else { 1 };
    let n: usize = 10_000;
    let files: Vec<(VaultPath, String)> = (0..100)
        .map(|f| {
            let mut text = format!("# N{f}\n");
            for k in 0..100 {
                let i = f * 100 + k;
                let done = if i % 3 == 0 { "x" } else { " " };
                let _ = writeln!(
                    text,
                    "- [{done}] T{i} @blocked-by(t-{:05}) @blocked-by(t-{:05}) @blocked-by(t-hub0) @id(t-{i:05})",
                    (i + 1) % n,
                    (i * 7 + 3) % n,
                );
            }
            (vp(&format!("n{f:03}.md")), text)
        })
        .chain(std::iter::once((vp("hub.md"), "- [ ] Hub @id(t-hub0)\n".to_owned())))
        .collect();
    let ix = Index::build(config(), files);
    let start = Instant::now();
    let hits = ix.query(&rq("is:blocked"), "", &UTC);
    let took = start.elapsed();
    // Every open task is blocked (the hub is open), the hub itself is not.
    assert_eq!(hits.len(), n - n.div_ceil(3));
    // Three ids each, two when the ring's and the stride's coincide (a set, R-3.1.70).
    assert!(
        hits.iter()
            .all(|h| h.blocked && (2..=3).contains(&h.blocked_by.len()))
    );
    assert!(
        took < Duration::from_millis(50 * slack),
        "query took {took:?}"
    );
    let hub = ix.task_by_id(&tid("t-hub0")).unwrap();
    let start = Instant::now();
    let blocks = hub.blocks();
    let took = start.elapsed();
    assert_eq!(blocks.len(), n);
    assert!(
        took < Duration::from_millis(50 * slack),
        "blocks took {took:?}"
    );
}

#[test]
fn r_3_1_75_a_templates_tasks_leave_every_list_and_come_back_when_the_folder_changes() {
    // R-3.1.75: tasks in the templates folder (any depth, letter case ignored) are in no list,
    // tree, id lookup or task search; links still backlink. A new `templates` setting rebuilds
    // the derived tables, which then equal a fresh build's.
    let files = [
        (
            "Templates/a/Meeting.md",
            "# Meeting\n\n- [ ] Send notes @id(t-tmpl) [[Room]]\n",
        ),
        ("Room.md", "# Room\n\n- [ ] Book it\n"),
    ];
    let mut ix = index(&files);
    let all: Vec<String> = ix.tasks().map(|t| t.title().to_owned()).collect();
    assert_eq!(all, ["Book it"]);
    assert!(ix.task_by_id(&tid("t-tmpl")).is_none());
    assert_eq!(ix.tasks_in_note(&vp("Templates/a/Meeting.md")), []);
    assert_eq!(ix.backlinks(&BacklinkTarget::Note(vp("Room.md"))).len(), 1);
    assert!(ix.is_template(&vp("templates/x.md")));
    assert!(!ix.is_template(&vp("templates.md")));
    assert!(!ix.is_template(&vp("my templates/x.md")));
    let moved = IndexConfig {
        templates_dir: "blueprints".into(),
        ..config()
    };
    assert!(ix.set_config(moved.clone()));
    assert_eq!(ix.tasks().count(), 2);
    assert!(ix.task_by_id(&tid("t-tmpl")).is_some());
    let fresh = Index::build(moved, files.iter().map(|(p, c)| (vp(p), (*c).to_owned())));
    assert_eq!(ix, fresh);
    // From the cache, under the caller's setting.
    let bytes = ix.to_cache().unwrap();
    let cached = Index::from_cache(&bytes, config()).unwrap();
    assert_eq!(cached.tasks().count(), 1);
}

#[test]
fn r_3_1_75_a_template_removed_or_renamed_across_the_folder_leaves_the_derived_tables_right() {
    // R-3.1.75: removing a template note, and renaming a note into and out of the templates
    // folder, keeps the id lookup and the blockers equal to a fresh build's.
    let room = "# Room\n\n- [ ] Book it @blocked-by(t-tmpl)\n";
    let meeting = "# Meeting\n\n- [ ] Send notes @id(t-tmpl)\n";
    let mut ix = index(&[("templates/Meeting.md", meeting), ("Room.md", room)]);
    let book = |ix: &Index| {
        ix.tasks()
            .find(|t| t.title() == "Book it")
            .unwrap()
            .blockers()
    };
    assert!(ix.task_by_id(&tid("t-tmpl")).is_none());
    assert!(ix.rename(&vp("templates/Meeting.md"), vp("Meeting.md")));
    assert!(ix.task_by_id(&tid("t-tmpl")).is_some());
    assert_eq!(book(&ix).len(), 1);
    assert_eq!(ix, index(&[("Meeting.md", meeting), ("Room.md", room)]));
    assert!(ix.rename(&vp("Meeting.md"), vp("Templates/x/Meeting.md")));
    assert!(ix.task_by_id(&tid("t-tmpl")).is_none());
    assert_eq!(
        ix,
        index(&[("Templates/x/Meeting.md", meeting), ("Room.md", room)])
    );
    assert!(ix.remove(&vp("Templates/x/Meeting.md")));
    assert!(ix.task_by_id(&tid("t-tmpl")).is_none());
    assert_eq!(ix, index(&[("Room.md", room)]));
    // Upserted again under the folder, then out of it by a new version elsewhere.
    ix.upsert(vp("templates/Meeting.md"), meeting);
    assert!(ix.task_by_id(&tid("t-tmpl")).is_none());
    assert_eq!(
        ix,
        index(&[("templates/Meeting.md", meeting), ("Room.md", room)])
    );
}

#[test]
fn r_3_1_77_marking_and_unmarking_a_procedure_by_upsert_leaves_the_derived_tables_right() {
    // R-3.1.77 (docs/decisions/2026-12-01-a-procedure-s-steps-are-hidden-by-the-template-flag-in-the-i):
    // a note that becomes a procedure leaves the id lookup and the blockers with the same
    // upsert, and comes back when unmarked; each time equal to a fresh build's.
    let room = "# Room\n\n- [ ] Book it @blocked-by(t-aaaa)\n";
    let plain = "# Steps\n\n- [ ] Send notes @id(t-aaaa)\n";
    let marked = format!("---\ntype: procedure\n---\n{plain}");
    let mut ix = index(&[("Steps.md", plain), ("Room.md", room)]);
    let blockers = |ix: &Index| {
        ix.tasks()
            .find(|t| t.title() == "Book it")
            .unwrap()
            .blockers()
            .len()
    };
    assert!(ix.task_by_id(&tid("t-aaaa")).is_some());
    assert_eq!(blockers(&ix), 1);
    ix.upsert(vp("Steps.md"), marked.clone());
    assert!(ix.task_by_id(&tid("t-aaaa")).is_none());
    assert_eq!(ix.tasks_in_note(&vp("Steps.md")), []);
    assert_eq!(
        ix,
        index(&[("Steps.md", marked.as_str()), ("Room.md", room)])
    );
    ix.upsert(vp("Steps.md"), plain);
    assert!(ix.task_by_id(&tid("t-aaaa")).is_some());
    assert_eq!(blockers(&ix), 1);
    assert_eq!(ix, index(&[("Steps.md", plain), ("Room.md", room)]));
}

// ---------------------------------------------------------------------------------------------
// R-3.2.41 a task closes with its tree

/// A parent done, with an open, a done and a cancelled subtask; an open parent with a ticked
/// subtask; a mid-level task done under an open one, with an open task under it.
const TREES: &str = "# T\n- [x] Closed parent @done(2026-11-24T09:30Z) @id(t-c1os)\n  - [ ] Open under closed @status(In progress) @blocked-by(t-b10c)\n    - [ ] Deeper under closed\n  - [x] Done under closed @done(2026-11-20)\n- [-] Cancelled parent @cancelled(2026-11-23)\n  - [ ] Open under cancelled\n- [ ] Open parent\n  - [x] Ticked under open @done(2026-11-22)\n  - [ ] Open under open\n    - [x] Mid done @done(2026-11-21)\n      - [ ] Under mid\n- [ ] Blocker @id(t-b10c)\n- [ ] Waits @blocked-by(t-xxxx)\n";

fn tree_rows(ix: &Index, text: &str, rule: TreeRule<'_>) -> Vec<String> {
    ix.query_list(&rq(text), rule, "", &UTC)
        .into_iter()
        .map(|h| h.title)
        .collect()
}

#[test]
fn r_3_2_41_an_open_task_under_a_closed_one_counts_as_closed_with_it() {
    // R-3.2.41: the nearest closed task above an open one gives it its status and completion
    // in every query; its own checkbox is what hits give.
    let ix = index(&[("t.md", TREES)]);
    assert_eq!(
        titles(&ix, ""),
        ["Open parent", "Open under open", "Blocker", "Waits"]
    );
    assert_eq!(
        titles(&ix, "is:done"),
        [
            "Closed parent",
            "Open under closed",
            "Deeper under closed",
            "Done under closed",
            "Ticked under open",
            "Mid done",
            "Under mid"
        ]
    );
    assert_eq!(
        titles(&ix, "is:cancelled"),
        ["Cancelled parent", "Open under cancelled"]
    );
    // `done:` and `field:done` read the closing task's completion, not a lack of one.
    assert_eq!(
        titles(&ix, "is:done done:2026-11-24"),
        ["Closed parent", "Open under closed", "Deeper under closed"]
    );
    assert_eq!(
        titles(&ix, "is:cancelled field:cancelled=2026-11-23"),
        ["Cancelled parent", "Open under cancelled"]
    );
    // No in-between status, never blocked, and as a blocker it is closed.
    assert_eq!(titles(&ix, "status:\"In progress\""), [] as [&str; 0]);
    assert_eq!(titles(&ix, "is:blocked"), [] as [&str; 0]);
    let open = ix.task(&vp("t.md"), 1).unwrap();
    assert!(open.closed_by_ancestor());
    assert_eq!(open.checkbox(), TaskStatus::Open);
    assert_eq!(open.status(), TaskStatus::Done);
    assert_eq!(open.shown_status(), None);
    assert!(!open.is_blocked());
    // Hits give the line's own checkbox.
    let hit = ix
        .query(&rq("is:done"), "", &UTC)
        .into_iter()
        .find(|h| h.title == "Open under closed")
        .unwrap();
    assert_eq!(hit.status, TaskStatus::Open);
    assert!(!ix.task(&vp("t.md"), 8).unwrap().closed_by_ancestor());
}

#[test]
fn r_3_2_41_a_task_closed_with_its_tree_is_never_an_open_blocker() {
    // R-3.2.41, R-3.2.34: a blocker closed with a task above it blocks nothing, and is not an
    // open blocker as the waiter's `blocked_by` carries it; unticking the task above brings both
    // back.
    let closed =
        "# T\n- [x] P @done(2026-11-24)\n  - [ ] B @id(t-b0b0)\n- [ ] W @blocked-by(t-b0b0)\n";
    let ix = index(&[("t.md", closed)]);
    let w = ix.task(&vp("t.md"), 2).unwrap();
    assert!(!w.is_blocked());
    assert_eq!(titles(&ix, "is:blocked"), [] as [&str; 0]);
    let b = ix.task(&vp("t.md"), 1).unwrap().linked();
    assert_eq!(b.status, TaskStatus::Open, "its own checkbox");
    assert!(!b.open, "never an open blocker");
    let open = ix_open(closed);
    let w = open.task(&vp("t.md"), 2).unwrap();
    assert!(w.is_blocked());
    assert_eq!(titles(&open, "is:blocked"), ["W"]);
    assert!(open.task(&vp("t.md"), 1).unwrap().linked().open);
    // A waiter closed with its tree waits on nothing: its blocker blocks no open task.
    let waiter =
        "# T\n- [ ] B @id(t-b0b0)\n- [x] P @done(2026-11-24)\n  - [ ] W @blocked-by(t-b0b0)\n";
    let ix = index(&[("t.md", waiter)]);
    let b = ix.task(&vp("t.md"), 0).unwrap();
    assert_eq!(b.blocks().len(), 1);
    assert!(!b.is_blocking());
    assert!(ix_open(waiter).task(&vp("t.md"), 0).unwrap().is_blocking());
}

/// The note with its closed parent reopened (`- [x] P @done(..)` back to `- [ ] P`).
fn ix_open(text: &str) -> Index {
    index(&[(
        "t.md",
        &text.replace("- [x] P @done(2026-11-24)", "- [ ] P"),
    )])
}

#[test]
fn r_3_2_41_a_closed_task_s_subtree_counts_as_closed() {
    // R-3.2.41: the counters (R-3.2.38) and a project's open count take a closed task's open
    // subtasks as closed, with its completion day.
    let project = format!("---\ntype: project\nkey: trees\ntitle: Trees\n---\n{TREES}");
    let ix = index(&[("projects/trees/index.md", &project)]);
    let totals = ix.task_totals(TODAY, &UTC);
    assert_eq!((totals.open, totals.done, totals.cancelled), (4, 7, 2));
    // A project's count is its top-level open tasks (Open parent, Blocker, Waits), not "Open
    // under open" (product owner 2026-12-04, R-3.6.60).
    assert_eq!(ix.open_task_counts(&["trees"]), [3]);
    let per_day: BTreeMap<Date, u32> = ix
        .done_per_day(date(2026, 11, 20), date(2026, 11, 24), &UTC)
        .into_iter()
        .collect();
    assert_eq!(per_day[&date(2026, 11, 24)], 3);
    assert_eq!(per_day[&date(2026, 11, 21)], 2);
    // An edit that reopens the parent counts them open again, as a fresh build does.
    let mut edited = Index::build(config(), [(vp("projects/trees/index.md"), project.clone())]);
    edited.upsert(
        vp("projects/trees/index.md"),
        project.replacen(
            "- [x] Closed parent @done(2026-11-24T09:30Z)",
            "- [ ] Closed parent",
            1,
        ),
    );
    let rebuilt = Index::build(
        config(),
        [(
            vp("projects/trees/index.md"),
            project.replacen(
                "- [x] Closed parent @done(2026-11-24T09:30Z)",
                "- [ ] Closed parent",
                1,
            ),
        )],
    );
    assert_eq!(edited, rebuilt);
    assert_eq!(edited.task_totals(TODAY, &UTC).open, 7);
}

#[test]
fn r_3_2_41_to_do_keeps_a_ticked_subtask_under_its_open_parent_and_done_leaves_it() {
    // R-3.2.41, R-3.10.18: the status choice goes by tree, the top-level task's. The whole
    // tree of an open top-level task stays in To do: 'Under mid', closed with the ticked 'Mid
    // done', shows under it there, and Done leaves it out (R-3.2.41, assumed 2026-12-01, not
    // confirmed; it used to land in Done on its own).
    let ix = index(&[("t.md", TREES)]);
    let ticked = rq("is:done or is:cancelled");
    let todo = tree_rows(&ix, "is:open", TreeRule::ToDo { ticked: &ticked });
    assert_eq!(
        todo,
        [
            "Open parent",
            "Ticked under open",
            "Open under open",
            "Mid done",
            "Under mid",
            "Blocker",
            "Waits"
        ]
    );
    let done = tree_rows(&ix, "is:done or is:cancelled", TreeRule::Done);
    assert_eq!(
        done,
        [
            "Closed parent",
            "Open under closed",
            "Deeper under closed",
            "Done under closed",
            "Cancelled parent",
            "Open under cancelled"
        ]
    );
    // 'Under mid' counts as done with 'Mid done' in To do too: its hit gives its own checkbox.
    let under = ix.task(&vp("t.md"), 10).unwrap();
    assert!(under.closed_in_open_tree());
    assert_eq!(under.status(), TaskStatus::Done);
    assert_eq!(under.checkbox(), TaskStatus::Open);
    // The query as written lists exactly what it matches.
    assert_eq!(
        tree_rows(&ix, "is:open", TreeRule::AsWritten),
        titles(&ix, "is:open")
    );
}

#[test]
fn r_3_2_41_a_ticked_subtask_shows_only_under_its_parent_in_the_same_group() {
    // R-3.2.41: in To do a ticked subtask never shows on its own: not when its parent is
    // filtered out, nor when its parent is in another group; the rest of the query must match it.
    let ix = index(&[(
        "g.md",
        "- [ ] Parent #work @due(2026-11-25)\n  - [x] Same day #work @due(2026-11-25) @done(2026-11-24)\n  - [x] Other day #work @due(2026-11-27) @done(2026-11-24)\n  - [x] Untagged @due(2026-11-25) @done(2026-11-24)\n- [ ] Other parent\n  - [x] Tagged alone #work @done(2026-11-24)\n",
    )]);
    let todo = |group: &str| {
        let q = rq(&format!("is:open #work\n{group}"));
        let ticked = rq(&format!("#work (is:done or is:cancelled)\n{group}"));
        ix.query_list(&q, TreeRule::ToDo { ticked: &ticked }, "", &UTC)
            .into_iter()
            .map(|h| h.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        todo(""),
        ["Parent #work", "Same day #work", "Other day #work"]
    );
    assert_eq!(todo("group: due"), ["Parent #work", "Same day #work"]);
}

/// The titles To do lists for `query` with the ticked tasks `ticked`, both under `options`.
fn todo_titles(ix: &Index, query: &str, ticked: &str, options: &str) -> Vec<String> {
    let q = rq(&format!("{query}\n{options}"));
    let ticked = rq(&format!("{ticked}\n{options}"));
    ix.query_list(&q, TreeRule::ToDo { ticked: &ticked }, "", &UTC)
        .into_iter()
        .map(|h| h.title)
        .collect()
}

#[test]
fn r_3_2_41_a_dropped_ticked_subtask_takes_its_own_subtasks_with_it() {
    // R-3.2.41: a task To do adds never shows on its own, nor under a ticked subtask that is
    // itself dropped: when the open parent is filtered out, or lands in another group, neither
    // the ticked subtask nor the task closed with it is listed.
    let ix = index(&[(
        "c.md",
        "- [ ] Parent @due(2026-11-25)\n  - [x] Ticked #work @due(2026-11-27) @done(2026-11-24)\n    - [ ] Under #work @due(2026-11-27)\n- [ ] Work parent #work @due(2026-11-25)\n  - [x] Ticked later #work @due(2026-11-27) @done(2026-11-24)\n    - [ ] Under later #work @due(2026-11-27)\n",
    )]);
    let ticked = "#work (is:done or is:cancelled)";
    assert_eq!(
        todo_titles(&ix, "is:open #work", ticked, ""),
        [
            "Work parent #work",
            "Ticked later #work",
            "Under later #work"
        ]
    );
    assert_eq!(
        todo_titles(&ix, "is:open #work", ticked, "group: due"),
        ["Work parent #work"]
    );
}

#[test]
fn r_3_2_41_a_task_closed_with_a_ticked_subtask_shows_under_it_whatever_the_sort() {
    // R-3.2.41: the list's sort puts 'Under' first, before its ticked parent; it still shows,
    // since its parent is settled first.
    let ix = index(&[(
        "s.md",
        "- [ ] Parent @due(2026-11-25)\n  - [x] Ticked @due(2026-11-27) @done(2026-11-24)\n    - [ ] Under @due(2026-11-20)\n",
    )]);
    assert_eq!(
        todo_titles(&ix, "is:open", "is:done or is:cancelled", "sort: due"),
        ["Under", "Parent", "Ticked"]
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// R-3.2.41: no task under a closed task is ever open; To do and Done split the tasks
    /// between them by their top-level task: To do holds every tree whose top-level task is open,
    /// whole (assumed 2026-12-01, not confirmed), Done every other.
    #[test]
    fn r_3_2_41_to_do_and_done_split_every_tree_by_its_closed_tasks(
        tasks in prop::collection::vec((0usize..4, 0u8..3), 1..24),
    ) {
        let ix = index(&[("n.md", &tree::nested_note(&tasks, false))]);
        let all: Vec<TaskRef<'_>> = ix.tasks().collect();
        // A task's closed ancestors, walked the slow way.
        let records = &ix.files[&vp("n.md")].tasks;
        let closed_above = |mut i: usize| {
            while let Some(p) = records[i].parent {
                if records[p].status != TaskStatus::Open { return true; }
                i = p;
            }
            false
        };
        let ticked = rq("is:done or is:cancelled");
        let todo: BTreeSet<usize> = ix
            .query_list(&rq("is:open"), TreeRule::ToDo { ticked: &ticked }, "", &UTC)
            .iter().map(|h| h.task).collect();
        let done: BTreeSet<usize> = ix
            .query_list(&ticked, TreeRule::Done, "", &UTC)
            .iter().map(|h| h.task).collect();
        let open: BTreeSet<usize> = ix.query(&rq("is:open"), "", &UTC).iter().map(|h| h.task).collect();
        for t in &all {
            let i = t.position();
            prop_assert_eq!(t.closed_by_ancestor(), t.checkbox() == TaskStatus::Open && closed_above(i));
            prop_assert_eq!(open.contains(&i), t.checkbox() == TaskStatus::Open && !closed_above(i));
            let root = |mut i: usize| {
                while let Some(p) = records[i].parent { i = p; }
                i
            };
            let in_todo = records[root(i)].status == TaskStatus::Open;
            prop_assert_eq!(todo.contains(&i), in_todo, "task {}", i);
            prop_assert_eq!(done.contains(&i), !in_todo, "task {}", i);
        }
    }
}
