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
    // R-3.10.5, R-3.2.11: the sidebar's counts are what `project:<key>` lists.
    let ix = vault();
    let mut keys: Vec<String> = ix.projects().into_iter().map(|p| p.key).collect();
    keys.push("Website relaunch".into());
    keys.push("nope".into());
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let counts = ix.open_task_counts(&refs);
    for (k, n) in keys.iter().zip(&counts) {
        let q = format!("project:\"{k}\"");
        assert_eq!(titles(&ix, &q).len(), *n, "{k}");
    }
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

/// 10,000 notes and 50,000 tasks: build under 10 s and a query under 50 ms in a release build.
/// Debug and coverage builds run the same work with bounds 20 times looser, so the gate (which
/// runs the tests under coverage) still catches an order-of-magnitude regression.
#[test]
fn ten_thousand_notes_fifty_thousand_tasks() {
    // R-3.2.28
    let slack: u64 = if cfg!(debug_assertions) { 20 } else { 1 };
    let files: Vec<(VaultPath, String)> = (0..10_000)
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
        .collect();
    let start = Instant::now();
    let ix = Index::build(config(), files);
    let build = start.elapsed();
    assert_eq!(ix.len(), (10_000, 50_000));
    assert_eq!(ix.projects().len(), 20);
    assert!(
        build < Duration::from_secs(10 * slack),
        "build took {build:?}"
    );

    let today = rq("(due:<=2026-12-03 or start:today) is:open #tag1\nsort: p, due\ngroup: project");
    let start = Instant::now();
    let hits = ix.query(&today, "sam", &UTC);
    let query = start.elapsed();
    assert_ne!(hits.len(), 0);
    assert!(
        query < Duration::from_millis(50 * slack),
        "query took {query:?}"
    );

    // Unfiltered views sorted by keys that need folding or a project lookup: each row's keys
    // are computed once, not in every comparison.
    for text in [
        "is:open\nsort: title",
        "is:open\nsort: project, title\ngroup: project",
    ] {
        let q = rq(text);
        let start = Instant::now();
        let hits = ix.query(&q, "sam", &UTC);
        let took = start.elapsed();
        // The archived project's 500 notes hold 2,500 open tasks (R-3.2.31).
        assert_eq!(hits.len(), 47_500);
        assert!(
            took < Duration::from_millis(50 * slack),
            "`{text:?}` took {took:?}"
        );
        eprintln!("perf: `{text:?}` {took:?}");
    }

    let start = Instant::now();
    let found = ix.search("topic4", SearchKind::Notes);
    let search = start.elapsed();
    assert!(found.len() >= 100);
    assert!(
        search < Duration::from_millis(50 * slack),
        "search took {search:?}"
    );
    eprintln!(
        "perf: build {build:?}, query {query:?} ({} hits), search {search:?}",
        hits.len()
    );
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
];

const LINES: &[&str] = &[
    "- [ ] Draft [[Landing page]] #work @due(2026-11-28) @p(high) @id(t-aaaa)\n",
    "  - [x] Sub done @done(2026-11-20)\n",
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
            for (k, task) in parsed.tasks.iter().enumerate() {
                let t = ix.task(&vp(path), k).expect("every parsed task is indexed");
                prop_assert_eq!(t.status(), task.status);
                prop_assert_eq!(TaskView::title(&t), task.title.as_str());
                prop_assert_eq!(t.due(), task.due().map(|d| d.date()));
                prop_assert_eq!(t.start(), task.start().map(|d| d.date()));
                prop_assert_eq!(t.done(), task.done().map(|d| d.date()));
                prop_assert_eq!(t.priority(), task.priority());
                let statuses = crate::vault::default_statuses();
                prop_assert_eq!(t.status_name(), task.shown_status(&statuses));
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
