// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests of the session over an in-memory vault. Each names the `docs/SPEC.md` rule it pins.

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests fail loudly by design
#![allow(clippy::too_many_lines)] // scenario tests read top to bottom

use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::{DateTime, date};

use super::api::*;
use super::{Now, Session};
use crate::capture::DateOrder;
use crate::capture::Field;
use crate::history::Actor;
use crate::ids::SeededIdGen;
use crate::model::{Priority, Span};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, Fs, ManualClock, MemoryFs, VaultConfig, VaultEnv};
use test_support::json_fields;

const APP: Actor = Actor::App;

fn vp(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

const NOW: Timestamp = Timestamp::constant(1_795_600_000, 0); // 2026-11-25 (a Wednesday)

fn env() -> VaultEnv {
    VaultEnv {
        clock: Arc::new(ManualClock::new(NOW)),
        id_gen: Box::new(SeededIdGen::new(7)),
    }
}

fn now() -> Now {
    now_in("UTC")
}

/// 2026-11-25 10:00 local time in `zone`.
fn now_in(zone: &'static str) -> Now {
    Box::new(move || {
        DateTime::constant(2026, 11, 25, 10, 0, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::get(zone).unwrap())
            .unwrap()
    })
}

fn session(files: &[(&str, &str)]) -> (Session, Arc<MemoryFs>) {
    session_on(Arc::new(MemoryFs::new()), files)
}

/// A history log line: `actor` modified `path` at `time`, the `n`th change of a log written
/// straight to storage (as an earlier session left it), for tests at scale.
fn modify_line(time: Timestamp, n: u64, actor: Actor, path: &str) -> String {
    crate::history::ChangeRecord {
        id: crate::history::ChangeId::new(time, n),
        time,
        actor,
        op: crate::history::ChangeOp::Modify,
        path: vp(path),
        from: None,
        before: None,
        after: Some(crate::vault::ContentHash::of(format!("v{n}").as_bytes())),
        undoes: None,
        restores: None,
        merged: 0,
        merge: None,
        claim: None,
        agent: None,
        extra: std::collections::BTreeMap::new(),
    }
    .to_line()
}

/// `files` as the session helpers take them.
fn borrowed(files: &[(String, String)]) -> Vec<(&str, &str)> {
    files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect()
}

/// A session over `fs` holding `files`.
fn session_on<F: Fs + 'static>(fs: Arc<F>, files: &[(&str, &str)]) -> (Session, Arc<F>) {
    session_configured(fs, VaultConfig::new("Personal", "UTC"), files)
}

/// A session over `fs` with `config`, holding `files`.
fn session_configured<F: Fs + 'static>(
    fs: Arc<F>,
    config: VaultConfig,
    files: &[(&str, &str)],
) -> (Session, Arc<F>) {
    let mut s = Session::init("v1", fs.clone(), config, &APP, env())
        .unwrap()
        .with_now(now());
    let mut ops = Vec::new();
    for (p, text) in files {
        let expected = s.read_note(&vp(p)).ok().map(|d| d.hash);
        ops.push(Op::WriteNote {
            vault: "v1".into(),
            path: vp(p),
            expected,
            text: (*text).to_owned(),
        });
    }
    s.apply_ops(&ops, &APP).unwrap();
    (s, fs)
}

#[test]
fn r_3_3_4_the_summary_carries_the_vault_week_start() {
    // R-3.3.4: the app's date picker starts its weeks on the vault's `week_start`
    // (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).
    let fs = Arc::new(MemoryFs::new());
    let mut config = VaultConfig::new("Personal", "UTC");
    config.week_start = jiff::civil::Weekday::Sunday;
    let s = Session::init("v1", fs, config, &APP, env()).unwrap();
    assert_eq!(s.summary().week_start, "sunday");
}

fn titles(r: &TaskQueryResult) -> Vec<&str> {
    r.tasks
        .as_ref()
        .unwrap()
        .iter()
        .map(|t| t.title.as_str())
        .collect()
}

fn at(path: &str, line: u32) -> TaskAddress {
    TaskAddress {
        vault: "v1".into(),
        path: vp(path),
        line,
        id: None,
    }
}

const WEB: &str = "---\ntype: project\ntitle: Website\nkey: web\n---\n# Website\n\n## Tasks\n- [ ] Pick a CMS @p(medium) @id(t-cms1)\n  - [ ] Ask Sam @assign(sam)\n";
const INBOX: &str = "# Inbox\n\n- [ ] Call Bob @due(2026-11-25T15:00) #work\n- [ ] Later @start(2026-12-10)\n- [ ] Weekly @every(monday) @due(2026-11-25)\n";
const NOTE: &str = "# Notes\n\nSee [[Website]] and [[@t-cms1]].\n\n## Ideas\n";

/// Retitles the task on `line` of `Inbox.md`, as the app.
fn set_inbox_title(s: &mut Session, line: u32, title: &str) -> ApplyResult {
    s.apply_ops(
        &[Op::SetTitle {
            task: at("Inbox.md", line),
            title: title.into(),
        }],
        &APP,
    )
    .unwrap()
}

/// An agent (`bot`) replaces `find` with `replace` in `n.md`, without a base.
fn bot_replaces_in_n(s: &mut Session, find: &str, replace: &str) {
    s.apply_ops(
        &[Op::EditNote {
            path: vp("n.md"),
            expected: None,
            edits: vec![FindReplace {
                find: find.into(),
                replace: replace.into(),
            }],
        }],
        &Actor::Agent("bot".into()),
    )
    .unwrap();
}

/// The app writes `text` to `n.md` over the version it read (`expected`).
fn write_n_from(s: &mut Session, expected: ContentHash, text: &str) -> ApplyResult {
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("n.md"),
            expected: Some(expected),
            text: text.into(),
        }],
        &APP,
    )
    .unwrap()
}

#[test]
fn init_writes_the_default_files_as_the_app() {
    // R-3.10.4
    let (s, fs) = session(&[]);
    assert_eq!(
        s.summary(),
        VaultSummary {
            id: "v1".into(),
            name: "Personal".into(),
            location: VaultLocation::Browser,
            week_start: "monday".into(),
            statuses: vec!["In progress".into(), "Blocked".into(), "Waiting".into()],
            history_days: 30,
            templates: "templates".into(),
        }
    );
    for p in [
        ".allmend/config.toml",
        "AGENTS.md",
        "Inbox.md",
        "views/Today.md",
        "views/Upcoming.md",
    ] {
        assert!(fs.read(&vp(p)).unwrap().is_some(), "{p}");
    }
    assert!(
        fs.read(&vp(".allmend/local/history/log.jsonl"))
            .unwrap()
            .is_some()
    );
    let h = s.history(&HistoryFilter::default()).unwrap();
    assert!(h.iter().all(|e| e.actor == Actor::App));
    // Opening the stored files again finds the vault.
    let reopened = Session::open("v1", fs.clone(), env())
        .unwrap()
        .with_now(now());
    assert_eq!(reopened.list_notes(None).len(), s.list_notes(None).len());
    let empty = Session::open("v1", Arc::new(MemoryFs::new()), env()).unwrap_err();
    assert_eq!(empty.code, "notFound");
    let again = Session::init("v1", fs, VaultConfig::new("x", "UTC"), &APP, env()).unwrap_err();
    assert_eq!(again.code, "invalid");
}

#[test]
fn lists_follow_the_built_in_views() {
    // R-3.10.5
    let (mut s, _) = session(&[
        ("Inbox.md", INBOX),
        ("projects/Web/index.md", WEB),
        ("notes/n.md", NOTE),
    ]);
    let q = |s: &Session, q: TaskQuery| s.query_tasks(&q).unwrap();
    let inbox = q(
        &s,
        TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        },
    );
    assert_eq!(titles(&inbox), ["Call Bob #work", "Weekly"]);
    let today = q(
        &s,
        TaskQuery::Builtin {
            view: BuiltinView::Today,
        },
    );
    assert_eq!(titles(&today), ["Call Bob #work", "Weekly"]);
    let upcoming = q(
        &s,
        TaskQuery::Builtin {
            view: BuiltinView::Upcoming,
        },
    );
    assert_eq!(titles(&upcoming), ["Call Bob #work", "Weekly"]);
    let project = q(&s, TaskQuery::Project { key: "web".into() });
    assert_eq!(titles(&project), ["Pick a CMS", "Ask Sam"]);
    let text = q(
        &s,
        TaskQuery::Query {
            limit: None,
            text: "p:medium".into(),
        },
    );
    assert_eq!(titles(&text), ["Pick a CMS"]);
    let bad = q(
        &s,
        TaskQuery::Query {
            limit: None,
            text: "bogus:1".into(),
        },
    );
    assert!(!bad.ok);
    assert_eq!(bad.error.unwrap().key(), "query.unknown_key");
    // A vault's own views/Today.md overrides the default Today.
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("views/Today.md"),
            expected: Some(ContentHash::of(crate::vault::TODAY_MD.as_bytes())),
            text: "# Today\n\n```query\np:medium\n```\n".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(
        titles(&q(
            &s,
            TaskQuery::Builtin {
                view: BuiltinView::Today
            }
        )),
        ["Pick a CMS"]
    );

    let row = &inbox.tasks.as_ref().unwrap()[0];
    assert_eq!(
        (row.due, row.due_time.as_deref(), row.recurring),
        (Some(date(2026, 11, 25)), Some("15:00"), false)
    );
    assert_eq!(row.tags, ["work"]);
    assert!(inbox.tasks.as_ref().unwrap()[1].recurring);
    let cms = &project.tasks.as_ref().unwrap()[0];
    assert_eq!(
        cms.project,
        Some(ProjectBrief {
            key: "web".into(),
            title: "Website".into()
        })
    );
    assert_eq!(cms.heading_path, ["Website", "Tasks"]);
    let json = serde_json::to_value(row).unwrap();
    assert_eq!(json["due"], "2026-11-25");
    assert_eq!(json["status"], "open");

    let projects = s.list_projects();
    // Pick a CMS; its subtask "Ask Sam" is part of its work, not counted (product owner
    // 2026-12-04, R-3.6.60).
    assert_eq!(
        (projects[0].key.as_str(), projects[0].open_tasks),
        ("web", 1)
    );
    assert_eq!(s.list_assignees(), ["sam"]);
    // Today, Upcoming and By project (decision 2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view).
    assert_eq!(s.list_views().len(), 3);
    assert!(s.list_notes(None).iter().any(|n| n.title == "Notes"));
    // R-3.6.54: quick open asks for the first few only, in path order.
    let every: Vec<_> = s.list_notes(None).into_iter().map(|n| n.path).collect();
    let mut sorted = every.clone();
    sorted.sort();
    assert_eq!(every, sorted);
    assert!(every.len() > 2);
    let first: Vec<_> = s.list_notes(Some(2)).into_iter().map(|n| n.path).collect();
    assert_eq!(first, every[..2]);
    assert_eq!(s.list_notes(Some(0)), []);
    assert_eq!(s.list_notes(Some(usize::MAX)).len(), every.len());
}

#[test]
fn upcoming_lists_every_dated_task_overdue_first_and_by_project_lists_every_task() {
    // R-3.3.3, R-3.6.30; docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md.
    // Today is 2026-11-25: "Late" is overdue and "Far" is weeks away, past the old seven days.
    let (s, _) = session(&[
        (
            "Inbox.md",
            "# Inbox\n\n- [ ] Far @due(2027-01-15)\n- [ ] Late @due(2026-11-20)\n- [ ] Now @due(2026-11-25)\n- [ ] Undated\n",
        ),
        ("projects/Web/index.md", WEB),
    ]);
    let upcoming = s
        .query_tasks(&TaskQuery::Builtin {
            view: BuiltinView::Upcoming,
        })
        .unwrap();
    assert_eq!(titles(&upcoming), ["Late", "Now", "Far"]);
    let rows = upcoming.tasks.unwrap();
    assert!(
        rows.iter()
            .all(|r| r.group == Some(crate::query::Group::Due))
    );
    let body = crate::vault::BY_PROJECT_MD
        .split("```query\n")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .unwrap();
    let by_project = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: body.into(),
        })
        .unwrap();
    let mut listed = titles(&by_project);
    listed.sort_unstable();
    assert_eq!(
        listed,
        ["Ask Sam", "Far", "Late", "Now", "Pick a CMS", "Undated"]
    );
    let rows = by_project.tasks.unwrap();
    assert!(
        rows.iter()
            .all(|r| r.group == Some(crate::query::Group::Project))
    );
    // A list without a `group:` line (or with `group: none`) has no groups.
    for text in ["is:open", "is:open\ngroup: none"] {
        let plain = s
            .query_tasks(&TaskQuery::Query {
                limit: None,
                text: text.into(),
            })
            .unwrap();
        assert!(
            plain.tasks.unwrap().iter().all(|r| r.group.is_none()),
            "{text}"
        );
    }
}

#[test]
fn lists_of_several_vaults_merge_into_one_order() {
    // R-3.6.30; docs/decisions/2026-11-26-upcoming-lists-every-dated-task-and-a-by-project-view.md:
    // with every vault open, Upcoming starts with every overdue task, whichever vault it is in,
    // and By project heads each project once.
    let (personal, _) = session(&[
        (
            "Inbox.md",
            "# Inbox\n\n- [ ] Yesterday @due(2026-11-24)\n- [ ] Next week @due(2026-12-02)\n- [ ] Loose\n",
        ),
        ("projects/Web/index.md", WEB),
    ]);
    let (team, _) = session(&[
        (
            "Inbox.md",
            "# Inbox\n\n- [ ] Three days ago @due(2026-11-22)\n- [ ] Team loose\n",
        ),
        ("projects/Web/index.md", WEB),
    ]);
    let both = |q: &TaskQuery| {
        super::merge::task_results([
            ("personal".to_owned(), personal.query_tasks(q)),
            ("team".to_owned(), team.query_tasks(q)),
        ])
        .unwrap()
    };
    let upcoming = both(&TaskQuery::Builtin {
        view: BuiltinView::Upcoming,
    });
    assert_eq!(
        titles(&upcoming),
        ["Three days ago", "Yesterday", "Next week"]
    );
    // Each vault's answer says how its list is grouped, so the merge can take the first
    // vault's grouping even when it has no rows (R-3.6.30).
    let upcoming_md = TaskQuery::Builtin {
        view: BuiltinView::Upcoming,
    };
    assert_eq!(
        personal.query_tasks(&upcoming_md).unwrap().group,
        Some(crate::query::Group::Due)
    );
    assert_eq!(upcoming.group, Some(crate::query::Group::Due));
    assert_eq!(
        personal
            .query_tasks(&TaskQuery::Builtin {
                view: BuiltinView::Inbox
            })
            .unwrap()
            .group,
        None
    );
    let body = crate::vault::BY_PROJECT_MD
        .split("```query\n")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .unwrap();
    let by_project = both(&TaskQuery::Query {
        limit: None,
        text: body.into(),
    });
    let projects: Vec<Option<&str>> = by_project
        .tasks
        .as_ref()
        .unwrap()
        .iter()
        .map(|t| t.project.as_ref().map(|p| p.key.as_str()))
        .collect();
    // Both vaults' Website tasks under one heading, then every task with no project.
    assert_eq!(
        projects,
        [
            Some("web"),
            Some("web"),
            Some("web"),
            Some("web"),
            None,
            None,
            None,
            None,
            None
        ]
    );
    // Within the no-project group the sort line still holds across vaults: by due date.
    assert_eq!(
        titles(&by_project)[4..],
        [
            "Three days ago",
            "Yesterday",
            "Next week",
            "Loose",
            "Team loose"
        ]
    );
}

#[test]
fn r_3_7_12_capture_date_order_is_the_grammars_own() {
    // R-3.7.12, R-3.6.7: the order the date field follows with "Follow language" is the one
    // capture reads numeric dates in without a `date_order`.
    assert_eq!(super::capture_date_order("en-US").unwrap(), DateOrder::Mdy);
    assert_eq!(super::capture_date_order("en-GB").unwrap(), DateOrder::Dmy);
    assert_eq!(super::capture_date_order("EN_gb").unwrap(), DateOrder::Dmy);
    assert_eq!(super::capture_date_order("sv").unwrap_err().code, "invalid");
    let (s, _) = session(&[]);
    for (locale, reading) in [("en-US", "2026-03-04"), ("en-GB", "2026-04-03")] {
        let order = super::capture_date_order(locale).unwrap();
        let preview = s
            .capture_preview("Pay rent 3/4/2026", &[], locale, None)
            .unwrap();
        let same = s
            .capture_preview("Pay rent 3/4/2026", &[], locale, Some(order))
            .unwrap();
        assert_eq!(json_of(&preview.due), json_of(&same.due), "{locale}");
        assert!(json_of(&preview.due).contains(reading), "{locale}");
    }
}

fn json_of<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap()
}

#[test]
fn r_3_6_49_parse_note_parses_unsaved_text_as_read_note_does() {
    // R-3.6.49: the editor's parse of unsaved text is the one `read_note` gives.
    let (s, _) = session(&[("notes/n.md", NOTE)]);
    let read = s.read_note(&vp("notes/n.md")).unwrap().parsed;
    assert_eq!(
        super::parse_note("notes/n.md", NOTE.to_owned()).unwrap(),
        read
    );
    let edited = super::parse_note("notes/n.md", format!("{NOTE}- [ ] **new**\n")).unwrap();
    assert_eq!(edited.tasks.len(), read.tasks.len() + 1);
    assert_eq!(edited.inline_styles.len(), read.inline_styles.len() + 1);
    // Nothing was written.
    assert_eq!(s.read_note(&vp("notes/n.md")).unwrap().text, NOTE);
    assert_eq!(
        super::parse_note("../x.md", String::new())
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[test]
fn r_3_1_69_table_ops_answer_with_an_edit_or_invalid() {
    // R-3.1.69: the table ops for the app; refusals are `invalid`.
    use crate::format::{TableCell, TableOp};
    let text = "| a | b |\n|---|---|\n";
    let e = super::edit_table(text, 1, &TableOp::InsertRow { at: 1 }).unwrap();
    assert_eq!((e.span.start, e.insert.as_str()), (text.len(), "|  |  |\n"));
    assert_eq!(e.caret, TableCell { row: 1, col: 0 });
    let err = super::edit_table(text, 2, &TableOp::Tidy).unwrap_err();
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("table_line"), "{}", err.message);
    let err = super::edit_table(text, 1, &TableOp::DeleteRow { row: 0 }).unwrap_err();
    assert_eq!(err.code, "invalid");
    assert_eq!(super::new_table(1, 2).unwrap(), "|     |\n| --- |\n|     |");
    assert_eq!(super::new_table(0, 2).unwrap_err().code, "invalid");
}

#[test]
fn notes_backlinks_and_search() {
    // R-3.10.5
    let (s, _) = session(&[("projects/Web/index.md", WEB), ("notes/n.md", NOTE)]);
    let doc = s.read_note(&vp("notes/n.md")).unwrap();
    assert_eq!(doc.text, NOTE);
    assert_eq!(doc.hash, ContentHash::of(NOTE.as_bytes()));
    assert_eq!(doc.parsed.links.len(), 2);
    assert_eq!(s.read_note(&vp("nope.md")).unwrap_err().code, "notFound");
    let back = s.backlinks(&vp("projects/Web/index.md"));
    assert_eq!(back.len(), 1);
    assert_eq!(
        (
            back[0].line,
            back[0].excerpt.as_str(),
            back[0].title.as_str()
        ),
        (3, "See [[Website]] and [[@t-cms1]].", "Notes")
    );
    let all = [SearchKind::Notes, SearchKind::Headings, SearchKind::Tasks];
    let hits: Vec<_> = s
        .suggest("web", &all, None)
        .into_iter()
        .map(|h| (h.kind, h.insert))
        .collect();
    assert!(hits.contains(&(SearchKind::Notes, "Website".into())));
    let heads: Vec<_> = s
        .suggest("ide", &[SearchKind::Headings], None)
        .into_iter()
        .map(|h| h.insert)
        .collect();
    assert_eq!(heads, ["Notes#Ideas"]);
    // A task without an id is offered too, with where it is, and given an id when chosen
    // (R-3.6.21 as changed by decision 2026-11-30-linking-is-made-friendlier-chips-a-preview-card-one-picker-a,
    // §Q10; it used to be left out).
    let tasks: Vec<_> = s
        .suggest("ask", &[SearchKind::Tasks], None)
        .into_iter()
        .map(|h| (h.insert, h.task.map(|t| (t.path, t.id))))
        .collect();
    assert_eq!(
        tasks,
        [(String::new(), Some((vp("projects/Web/index.md"), None)))]
    );
    let tasks: Vec<_> = s
        .suggest("cms", &[SearchKind::Tasks], None)
        .into_iter()
        .map(|h| h.insert)
        .collect();
    assert_eq!(tasks, ["@t-cms1"]);
    let detail = s
        .get_task(&TaskAddress {
            id: Some("t-cms1".parse().unwrap()),
            ..at("x.md", 0)
        })
        .unwrap();
    assert_eq!(detail.subtasks.len(), 1);
    assert_eq!(detail.backlinks.len(), 1);
    assert_eq!(detail.task.title, "Pick a CMS");
    assert_eq!(
        s.get_task(&at("projects/Web/index.md", 99))
            .unwrap_err()
            .code,
        "notFound"
    );
}

#[test]
fn links_resolve_by_path_file_name_and_title_whatever_the_search_finds() {
    // R-3.2.22, R-3.6.19: the editor opens what the core resolves, also for a target whose
    // words are only in the path or file name (the search matches titles and text only).
    use crate::index::{LinkRef, LinkTarget};
    use crate::model::{LinkKind, LinkSyntax};
    let plan = "# Quarterly goals\n\nGrow.\n";
    let index = "# Overview\n";
    let (s, _) = session(&[
        ("Plan.md", plan),
        ("areas/web/index.md", index),
        ("notes/n.md", NOTE),
        ("projects/Web/index.md", WEB),
    ]);
    let wiki = |target: &str| LinkRef {
        kind: LinkKind::Note,
        syntax: LinkSyntax::Wiki,
        target: target.into(),
    };
    let from = vp("notes/n.md");
    assert_eq!(s.suggest("plan", &[SearchKind::Notes], None), Vec::new());
    assert_eq!(
        s.suggest("areas web index", &[SearchKind::Notes], None),
        Vec::new()
    );
    let note = |p: &str| Some(LinkTarget::Note(vp(p)));
    assert_eq!(s.resolve_link(&from, &wiki("Plan")), note("Plan.md"));
    assert_eq!(s.resolve_link(&from, &wiki("plan")), note("Plan.md"));
    assert_eq!(
        s.resolve_link(&from, &wiki("areas/web/index")),
        note("areas/web/index.md")
    );
    assert_eq!(
        s.resolve_link(&from, &wiki("Quarterly goals")),
        note("Plan.md")
    );
    assert_eq!(s.resolve_link(&from, &wiki("Nothing here")), None);
    // A markdown link is a path relative to its note.
    let md = LinkRef {
        kind: LinkKind::Note,
        syntax: LinkSyntax::Markdown,
        target: "../Plan.md".into(),
    };
    assert_eq!(s.resolve_link(&from, &md), note("Plan.md"));
    let task = LinkRef {
        kind: LinkKind::Task,
        syntax: LinkSyntax::Wiki,
        target: "t-cms1".into(),
    };
    assert_eq!(
        s.resolve_link(&from, &task),
        Some(LinkTarget::Task(vp("projects/Web/index.md"), 0))
    );
    let external = LinkRef {
        kind: LinkKind::External,
        syntax: LinkSyntax::Markdown,
        target: "https://example.com".into(),
    };
    assert_eq!(s.resolve_link(&from, &external), None);
}

#[test]
fn ops_write_through_compare_and_swap_as_the_app() {
    // R-3.10.4
    let (mut s, fs) = session(&[("Inbox.md", INBOX), ("projects/Web/index.md", WEB)]);
    let r = s
        .apply_ops(
            &[Op::Complete {
                task: at("Inbox.md", 5),
                outcome: None,
                option: None,
            }],
            &APP,
        )
        .unwrap();
    let next = r.next.expect("a recurring task gets its next instance");
    assert_eq!(next.due, Some(date(2026, 11, 30)));
    assert!(r.change.is_some());
    s.apply_ops(
        &[
            Op::SetDue {
                task: at("Inbox.md", 3),
                due: Some(date(2026, 12, 1)),
            },
            Op::SetPriority {
                task: at("Inbox.md", 3),
                priority: Some(Priority::High),
            },
            Op::SetTitle {
                task: at("Inbox.md", 3),
                title: "Call Bob back".into(),
            },
        ],
        &APP,
    )
    .unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert!(text.contains("- [ ] Call Bob back"), "{text}");
    // The task had `@due(2026-11-25T15:00)`: a reschedule keeps the time (R-3.6.14,
    // docs/decisions/2026-11-27-rescheduling-a-task-keeps-its-due-time.md).
    assert!(
        text.contains("@due(2026-12-01T15:00)") && text.contains("@p(high)"),
        "{text}"
    );
    // A level other than the three names does not even read as an op (R-3.1.18; this
    // asserted that `priority: 7` is `invalid` before docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
    for bad in ["7", "1", "\"urgent\""] {
        let json = format!(
            r#"{{"kind":"set_priority","task":{{"vault":"v1","path":"Inbox.md","line":3,"id":null}},"priority":{bad}}}"#
        );
        assert!(serde_json::from_str::<Op>(&json).is_err(), "{json}");
    }
    s.apply_ops(
        &[Op::SetDue {
            task: at("Inbox.md", 3),
            due: None,
        }],
        &APP,
    )
    .unwrap();
    assert!(
        !s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("2026-12-01")
    );
    let reopened = s.apply_ops(
        &[Op::Reopen {
            task: at("Inbox.md", 6),
        }],
        &APP,
    );
    assert!(reopened.is_ok(), "{reopened:?}");
    s.apply_ops(
        &[Op::SetProject {
            task: at("Inbox.md", 3),
            project: "web".into(),
        }],
        &APP,
    )
    .unwrap();
    assert!(
        s.read_note(&vp("projects/Web/index.md"))
            .unwrap()
            .text
            .contains("Call Bob back")
    );
    assert_eq!(
        s.apply_ops(
            &[Op::SetProject {
                task: at("Inbox.md", 3),
                project: "nope".into()
            }],
            &APP
        )
        .unwrap_err()
        .code,
        "notFound"
    );
    let moved = s
        .apply_ops(
            &[Op::Move {
                task: at("projects/Web/index.md", 9),
                before: None,
                note: vp("Later.md"),
            }],
            &APP,
        )
        .unwrap();
    assert!(moved.files.iter().any(|f| f.path == vp("Later.md")));
    // R-3.6.16 settles moving before another task (the earlier `unavailable` was the
    // "not supported yet" assumption in R-3.10.4); moving a task before itself changes nothing.
    let unmoved = s
        .apply_ops(
            &[Op::Move {
                task: at("Later.md", 1),
                before: Some(at("Later.md", 1)),
                note: vp("Later.md"),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(unmoved.files, []);
    let promoted = s
        .apply_ops(
            &[Op::PromoteToNote {
                task: at("Inbox.md", 4),
            }],
            &APP,
        )
        .unwrap();
    assert!(promoted.created.is_some());
    // write_note is a compare-and-swap against the hash the app read.
    let stale = s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("Inbox.md"),
            expected: Some(ContentHash::of(b"old")),
            text: "x".into(),
        }],
        &APP,
    );
    assert_eq!(stale.unwrap_err().code, "conflict");
    assert_eq!(
        s.apply_ops(
            &[Op::WriteNote {
                vault: "other".into(),
                path: vp("a.md"),
                expected: None,
                text: "x".into()
            }],
            &APP
        )
        .unwrap_err()
        .code,
        "notFound"
    );
    assert_eq!(
        fs.read(&vp("Inbox.md")).unwrap().unwrap(),
        s.read_note(&vp("Inbox.md")).unwrap().text.as_bytes()
    );
    assert!(
        s.history(&HistoryFilter::default())
            .unwrap()
            .iter()
            .all(|e| e.actor == Actor::App)
    );
}

#[test]
fn undo_and_history() {
    // R-3.10.7
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    let r = s
        .apply_ops(
            &[Op::SetTitle {
                task: at("Inbox.md", 3),
                title: "Changed".into(),
            }],
            &APP,
        )
        .unwrap();
    let change = r.change.unwrap();
    let feed = s
        .history(&HistoryFilter {
            path: Some(vp("Inbox.md")),
            ..HistoryFilter::default()
        })
        .unwrap();
    assert_eq!(feed[0].id, change, "newest first");
    assert!(feed[0].undoable);
    assert!(
        !feed[1].undoable,
        "an older change of the same file is not directly undoable"
    );
    assert_eq!(
        s.history(&HistoryFilter {
            limit: Some(1),
            ..HistoryFilter::default()
        })
        .unwrap()
        .len(),
        1
    );
    assert_eq!(
        s.history(&HistoryFilter {
            actor_kind: Some("agents".into()),
            ..HistoryFilter::default()
        })
        .unwrap()
        .len(),
        0
    );
    assert_eq!(
        s.history(&HistoryFilter {
            actor_kind: Some("aliens".into()),
            ..HistoryFilter::default()
        })
        .unwrap_err()
        .code,
        "invalid"
    );
    assert_eq!(
        s.history(&HistoryFilter {
            since: Some("not a time".into()),
            ..HistoryFilter::default()
        })
        .unwrap_err()
        .code,
        "invalid"
    );
    assert_eq!(
        s.history(&HistoryFilter {
            since: Some("2030-01-01T00:00:00Z".into()),
            ..HistoryFilter::default()
        })
        .unwrap()
        .len(),
        0
    );
    let json = serde_json::to_value(&feed[0]).unwrap();
    assert_eq!(json["actor"], "app");
    s.undo(change.as_str(), &APP).unwrap();
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, INBOX);
    assert_eq!(s.undo("nonsense", &APP).unwrap_err().code, "invalid");
    // Undoing an older change when the file moved on elsewhere: the change is reverted on top
    // of the current text with the 3-way merge (R-3.10.7).
    let older = set_inbox_title(&mut s, 3, "One").change.unwrap();
    set_inbox_title(&mut s, 4, "Later on");
    s.undo(older.as_str(), &APP).unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert!(
        text.contains("Call Bob") && text.contains("Later on") && !text.contains("One"),
        "{text}"
    );
    // When the same line changed since, nothing is written.
    let older = set_inbox_title(&mut s, 3, "One").change.unwrap();
    set_inbox_title(&mut s, 3, "Two");
    assert_eq!(s.undo(older.as_str(), &APP).unwrap_err().code, "conflict");
    assert!(s.read_note(&vp("Inbox.md")).unwrap().text.contains("Two"));
}

#[test]
fn capture_preview_and_commit() {
    // R-3.10.8
    let (mut s, _) = session(&[("projects/Web/index.md", WEB)]);
    let p = s
        .capture_preview("Call Bob tomorrow p1 >web", &[], "en-GB", None)
        .unwrap();
    assert_eq!(p.title, "Call Bob");
    assert_eq!(p.due.as_deref(), Some("2026-11-26"));
    assert_eq!(p.p.as_deref(), Some("high"));
    assert_eq!(p.target.as_deref(), Some("web"));
    assert!(p.chips.iter().any(|c| c.field == Field::Due));
    let ignored = Span::from(
        p.chips
            .iter()
            .find(|c| c.field == Field::Due)
            .unwrap()
            .span
            .clone(),
    );
    let plain = s
        .capture_preview("Call Bob tomorrow p1 >web", &[ignored], "en-GB", None)
        .unwrap();
    assert_eq!(plain.due, None);
    assert_eq!(plain.ignored, [ignored.range()]);
    assert_eq!(
        s.capture_preview("x", &[], "xx-XX", None).unwrap_err().code,
        "invalid"
    );
    let done = s
        .capture(
            &CaptureRequest {
                vault: "v1".into(),
                text: "Call Bob tomorrow p1 >web".into(),
                ignored: vec![],
                locale: "en-GB".into(),
                date_order: None,
                defaults: None,
                project_folder: String::new(),
                parent: None,
            },
            &APP,
        )
        .unwrap();
    assert_eq!(done.task.path, vp("projects/Web/index.md"));
    let detail = s.get_task(&done.task).unwrap();
    assert_eq!(
        (detail.task.title.as_str(), detail.task.priority),
        ("Call Bob", Some(Priority::High))
    );
    let inbox = s
        .capture(
            &CaptureRequest {
                vault: "v1".into(),
                text: "Plain thing".into(),
                ignored: vec![],
                locale: "en-US".into(),
                date_order: None,
                defaults: None,
                project_folder: String::new(),
                parent: None,
            },
            &APP,
        )
        .unwrap();
    assert_eq!(inbox.task.path, vp("Inbox.md"));
    let missing = s.capture(
        &CaptureRequest {
            vault: "v1".into(),
            text: "x >Nowhere".into(),
            ignored: vec![],
            locale: "en-US".into(),
            date_order: None,
            defaults: None,
            project_folder: String::new(),
            parent: None,
        },
        &APP,
    );
    assert_eq!(missing.unwrap_err().code, "notFound");
    let wrong = s.capture(
        &CaptureRequest {
            vault: "v2".into(),
            text: "x".into(),
            ignored: vec![],
            locale: "en-US".into(),
            date_order: None,
            defaults: None,
            project_folder: String::new(),
            parent: None,
        },
        &APP,
    );
    assert_eq!(wrong.unwrap_err().code, "notFound");
}

#[test]
fn r_3_7_12_capture_reads_numeric_dates_in_the_date_order_given() {
    // R-3.7.4, R-3.7.12: the user's date format wins over the locale's order for numeric dates,
    // in the preview and on save (product owner, 2026-11-27).
    let (mut s, _) = session(&[]);
    let due = |s: &Session, order| {
        s.capture_preview("Pay rent 03/04", &[], "en-US", order)
            .unwrap()
            .due
    };
    assert_eq!(due(&s, None).as_deref(), Some("2027-03-04"));
    assert_eq!(due(&s, Some(DateOrder::Dmy)).as_deref(), Some("2027-04-03"));
    let request: CaptureRequest = serde_json::from_value(serde_json::json!({
        "vault": "v1", "text": "Pay rent 3.4.", "ignored": [], "locale": "en-US",
        "date_order": "dmy",
    }))
    .unwrap();
    let done = s.capture(&request, &APP).unwrap();
    let task = s.get_task(&done.task).unwrap().task;
    assert_eq!(task.title, "Pay rent");
    assert_eq!(
        task.due.map(|d| d.to_string()).as_deref(),
        Some("2027-04-03")
    );
    // Absent or null: the locale's order.
    let request: CaptureRequest = serde_json::from_value(serde_json::json!({
        "vault": "v1", "text": "x", "ignored": [], "locale": "en-US", "date_order": null,
    }))
    .unwrap();
    assert_eq!(request.date_order, None);
}

#[test]
fn errors_carry_an_app_code() {
    // R-3.10.3
    use super::ApiError;
    use crate::vault::{FsError, VaultError};
    let json = serde_json::to_value(ApiError::conflict("x")).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "code": "conflict", "message": "x" })
    );
    assert_eq!(ApiError::from(FsError::NotFound(vp("a.md"))).code, "io");
    assert_eq!(ApiError::from(VaultError::NotInitialised).code, "notFound");
    assert_eq!(
        ApiError::from(VaultError::AlreadyInitialised).code,
        "invalid"
    );
    assert_eq!(
        ApiError::from(VaultError::Random("r".into())).code,
        "internal"
    );
    assert_eq!(
        ApiError::from(VaultError::Fs(FsError::NotFound(vp("a.md")))).code,
        "io"
    );
    assert_eq!(
        ApiError::from(crate::ops::OpError::Exists(vp("a.md"))).code,
        "conflict"
    );
    assert_eq!(
        ApiError::from(crate::ops::OpError::IntoOwnSubtree).code,
        "invalid"
    );
    assert_eq!(ApiError::internal("x").to_string(), "internal: x");
    for code in [
        ApiError::not_found(""),
        ApiError::invalid(""),
        ApiError::conflict(""),
        ApiError::io(""),
        ApiError::unavailable(""),
        ApiError::internal(""),
    ]
    .map(|e| e.code)
    {
        assert!(
            [
                "unavailable",
                "notFound",
                "conflict",
                "invalid",
                "io",
                "internal"
            ]
            .contains(&code)
        );
    }
}

#[test]
fn op_json_matches_the_app_shapes() {
    // R-3.10.2
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "set_due",
        "task": { "vault": "v1", "path": "Inbox.md", "line": 3, "id": null },
        "due": "2026-12-01"
    }))
    .unwrap();
    assert_eq!(
        op,
        Op::SetDue {
            task: at("Inbox.md", 3),
            due: Some(date(2026, 12, 1))
        }
    );
    let q: TaskQuery =
        serde_json::from_value(serde_json::json!({ "kind": "builtin", "view": "today" })).unwrap();
    assert_eq!(
        q,
        TaskQuery::Builtin {
            view: BuiltinView::Today
        }
    );
    let f: HistoryFilter =
        serde_json::from_value(serde_json::json!({ "actorKind": "people", "limit": 3 })).unwrap();
    assert_eq!(
        (f.actor_kind.as_deref(), f.limit),
        (Some("people"), Some(3))
    );
    let r = TaskQueryResult {
        ok: true,
        tasks: Some(vec![]),
        ..TaskQueryResult::default()
    };
    // R-3.10.18, R-3.10.19: `status_fixed` and `defaults` are always present (the app's shapes).
    assert_eq!(
        serde_json::to_value(&r).unwrap(),
        serde_json::json!({ "ok": true, "tasks": [], "status_fixed": false, "defaults": null })
    );
}

#[test]
fn r_3_1_4_an_lf_edit_of_a_crlf_note_keeps_its_line_endings() {
    // R-3.1.4, R-3.6.20: the editor sends LF text; the lines it kept or edited keep CRLF, the
    // line it added takes the note's ending, CRLF (LF until the product owner's answer of
    // 2026-11-27 changed R-3.1.4).
    let crlf = "# N\r\n\r\nalpha\r\n\r\nbeta\r\n";
    let (mut s, fs) = session(&[("n.md", crlf)]);
    let read = s.read_note(&vp("n.md")).unwrap();
    write_n_from(&mut s, read.hash, "# N\n\nALPHA\n\nbeta\nadded\n");
    let written = "# N\r\n\r\nALPHA\r\n\r\nbeta\r\nadded\r\n";
    assert_eq!(fs.read(&vp("n.md")).unwrap().unwrap(), written.as_bytes());
    // The same text again changes nothing.
    let read = s.read_note(&vp("n.md")).unwrap();
    let again = write_n_from(&mut s, read.hash, "# N\n\nALPHA\n\nbeta\nadded\n");
    assert!(again.changes.is_empty(), "{again:?}");
}

#[test]
fn r_3_1_4_an_lf_edit_of_a_mixed_note_keeps_each_line_s_ending() {
    // R-3.1.4: LF, CRLF and lone CR lines each keep their own terminator.
    let mixed = "# N\r\none\ntwo\rthree\r\n";
    let (mut s, fs) = session(&[("n.md", mixed)]);
    let read = s.read_note(&vp("n.md")).unwrap();
    write_n_from(&mut s, read.hash, "# N\none\nTWO\nthree\n");
    assert_eq!(
        fs.read(&vp("n.md")).unwrap().unwrap(),
        b"# N\r\none\nTWO\rthree\r\n"
    );
}

#[test]
fn r_3_1_4_a_stale_lf_edit_of_a_crlf_note_merges_line_by_line() {
    // R-3.1.4, R-3.10.6: the edit is mapped onto its base's endings before the merge, so the
    // merge sees one changed line, not every line, and the other writer's change is kept.
    let (mut s, fs) = session(&[("n.md", "# N\r\n\r\nalpha\r\n\r\nbeta\r\n")]);
    let read = s.read_note(&vp("n.md")).unwrap();
    bot_replaces_in_n(&mut s, "beta", "BETA");
    let r = write_n_from(&mut s, read.hash, "# N\n\nALPHA\n\nbeta\n");
    assert_eq!(r.merges[0].conflicts.len(), 0);
    assert_eq!(
        fs.read(&vp("n.md")).unwrap().unwrap(),
        b"# N\r\n\r\nALPHA\r\n\r\nBETA\r\n"
    );
}

#[test]
fn a_stale_write_note_is_merged_not_rejected() {
    // R-3.10.6
    let (mut s, fs) = session(&[("n.md", "# N\n\nalpha\n\nbeta\n")]);
    let read = s.read_note(&vp("n.md")).unwrap();
    // Someone else changes another line meanwhile.
    bot_replaces_in_n(&mut s, "beta", "BETA");
    let r = write_n_from(&mut s, read.hash, "# N\n\nALPHA\n\nbeta\n");
    assert_eq!(
        s.read_note(&vp("n.md")).unwrap().text,
        "# N\n\nALPHA\n\nBETA\n"
    );
    assert_eq!(r.merges.len(), 1);
    assert_eq!(r.merges[0].conflicts.len(), 0);
    // Both changed the same line: a conflict callout keeps both.
    let read = s.read_note(&vp("n.md")).unwrap();
    bot_replaces_in_n(&mut s, "ALPHA", "theirs");
    let r = write_n_from(&mut s, read.hash, "# N\n\nmine\n\nBETA\n");
    assert_eq!(r.merges[0].conflicts.len(), 1);
    let text = s.read_note(&vp("n.md")).unwrap().text;
    assert!(text.contains("mine") && text.contains("theirs"), "{text}");
    assert_eq!(fs.read(&vp("n.md")).unwrap().unwrap(), text.as_bytes());
    // A base that is not in history cannot be merged.
    let unknown = s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("n.md"),
            expected: Some(ContentHash::of(b"never")),
            text: "x".into(),
        }],
        &APP,
    );
    assert_eq!(unknown.unwrap_err().code, "conflict");
    // Creating over an existing note is refused; writing a note removed meanwhile recreates it.
    let exists = s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("n.md"),
            expected: None,
            text: "x".into(),
        }],
        &APP,
    );
    assert_eq!(exists.unwrap_err().code, "conflict");
    let h = s.read_note(&vp("n.md")).unwrap().hash;
    fs.remove(&vp("n.md")).unwrap();
    s.file_changed(&[vp("n.md")]).unwrap();
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("n.md"),
            expected: Some(h),
            text: "back".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(s.read_note(&vp("n.md")).unwrap().text, "back");
}

#[test]
fn note_edits_appends_and_task_ops_by_id() {
    // R-3.10.4, R-3.10.6
    let (mut s, _) = session(&[("Inbox.md", INBOX), ("projects/Web/index.md", WEB)]);
    let bot = Actor::Agent("bot".into());
    let twice = s.apply_ops(
        &[Op::EditNote {
            path: vp("Inbox.md"),
            expected: None,
            edits: vec![FindReplace {
                find: "- [ ]".into(),
                replace: "x".into(),
            }],
        }],
        &bot,
    );
    assert_eq!(twice.unwrap_err().code, "invalid");
    let none = s.apply_ops(
        &[Op::EditNote {
            path: vp("Inbox.md"),
            expected: None,
            edits: vec![FindReplace {
                find: "zzz".into(),
                replace: "x".into(),
            }],
        }],
        &bot,
    );
    assert_eq!(none.unwrap_err().code, "invalid");
    let stale = s.apply_ops(
        &[Op::EditNote {
            path: vp("Inbox.md"),
            expected: Some(ContentHash::of(b"old")),
            edits: vec![],
        }],
        &bot,
    );
    assert_eq!(stale.unwrap_err().code, "conflict");
    let missing = s.apply_ops(
        &[Op::EditNote {
            path: vp("no.md"),
            expected: None,
            edits: vec![],
        }],
        &bot,
    );
    assert_eq!(missing.unwrap_err().code, "notFound");
    s.apply_ops(
        &[Op::AppendToNote {
            path: vp("log.md"),
            text: "first entry".into(),
            heading: Some("Log".into()),
        }],
        &bot,
    )
    .unwrap();
    assert!(s.read_note(&vp("log.md")).unwrap().text.contains("## Log"));
    let created = s
        .apply_ops(
            &[Op::CreateTask {
                task: crate::ops::NewTask {
                    title: "New one".into(),
                    tokens: vec![("p".into(), Some("2".into()))],
                },
                target: crate::ops::Target::Project {
                    key: "web".into(),
                    section: None,
                },
            }],
            &bot,
        )
        .unwrap();
    let address = created.task.unwrap();
    assert_eq!(address.path, vp("projects/Web/index.md"));
    let id = address.id.clone().unwrap();
    assert_eq!(s.task_by_id(&id), Some(address.clone()));
    let by_id = TaskAddress {
        vault: "v1".into(),
        path: vp("Inbox.md"),
        line: 0,
        id: Some(id.clone()),
    };
    s.apply_ops(
        &[Op::UpdateTask {
            task: by_id.clone(),
            changes: vec![crate::ops::FieldChange::Set {
                key: "est".into(),
                value: Some("1h".into()),
            }],
        }],
        &bot,
    )
    .unwrap();
    assert!(
        s.read_note(&vp("projects/Web/index.md"))
            .unwrap()
            .text
            .contains("@est(1h)")
    );
    s.apply_ops(
        &[Op::Cancel {
            task: by_id.clone(),
        }],
        &bot,
    )
    .unwrap();
    assert_eq!(
        s.get_task(&by_id).unwrap().task.status,
        crate::model::TaskStatus::Cancelled
    );
    let feed = s
        .history(&HistoryFilter {
            actor_kind: Some("agents".into()),
            ..HistoryFilter::default()
        })
        .unwrap();
    assert!(feed.iter().all(|e| e.actor == bot) && !feed.is_empty());
    let agenda = s.agenda(date(2026, 11, 25), date(2026, 11, 25));
    assert_eq!(
        agenda.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["Call Bob #work", "Weekly"]
    );
}

#[test]
fn r_3_10_1_changed_files_names_what_the_session_now_holds_differently() {
    // R-3.10.1: the desktop shell tells the UI about these only, so the session's own writes
    // (read already) cause no reload. Decision 2026-11-30-the-watcher-reports-what-changed-on-disk.
    let (mut s, fs) = session(&[("Inbox.md", INBOX), ("n.md", "# N\n")]);
    // Nothing changed: nothing named.
    let (changed, read) = s.changed_files(&[vp("Inbox.md"), vp("n.md"), vp("missing.md")]);
    assert_eq!(changed, Vec::<VaultPath>::new());
    read.unwrap();
    // Another writer changes a note, removes one, adds a note and a file beside the notes.
    fs.write_atomic(&vp("Inbox.md"), b"# Inbox\n\n- [ ] Elsewhere\n")
        .unwrap();
    fs.remove(&vp("n.md")).unwrap();
    fs.write_atomic(&vp("new.md"), b"# New\n").unwrap();
    fs.write_atomic(&vp("scan.png"), b"png").unwrap();
    let all = [vp("scan.png"), vp("new.md"), vp("n.md"), vp("Inbox.md")];
    let (changed, read) = s.changed_files(&all);
    read.unwrap();
    assert_eq!(
        changed,
        [vp("Inbox.md"), vp("n.md"), vp("new.md"), vp("scan.png")]
    );
    // Asked again: the session holds all of it now.
    assert_eq!(s.changed_files(&all).0, Vec::<VaultPath>::new());
    // The session's own write is read as it is made.
    let h = s.read_note(&vp("new.md")).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("new.md"),
            expected: Some(h),
            text: "# New\n\nmine\n".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(s.changed_files(&[vp("new.md")]).0, Vec::<VaultPath>::new());
    // The file beside the notes goes.
    fs.remove(&vp("scan.png")).unwrap();
    assert_eq!(s.changed_files(&[vp("scan.png")]).0, [vp("scan.png")]);
}

#[test]
fn changes_outside_the_session_are_picked_up() {
    // R-3.10.1, R-3.10.4
    let (mut s, fs) = session(&[("Inbox.md", INBOX)]);
    // A watcher reports an edit an agent made to the file directly.
    fs.write_atomic(&vp("Inbox.md"), b"# Inbox\n\n- [ ] From an agent\n")
        .unwrap();
    s.file_changed(&[vp("Inbox.md"), vp("image.png")]).unwrap();
    let inbox = |s: &Session| {
        titles(
            &s.query_tasks(&TaskQuery::Builtin {
                view: BuiltinView::Inbox,
            })
            .unwrap(),
        )
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>()
    };
    assert_eq!(inbox(&s), ["From an agent"]);
    // An unreported edit: the op runs again on the new text and keeps it.
    fs.write_atomic(
        &vp("Inbox.md"),
        b"# Inbox\n\n- [ ] From an agent\n- [ ] And another\n",
    )
    .unwrap();
    s.apply_ops(
        &[Op::SetTitle {
            task: at("Inbox.md", 3),
            title: "Edited".into(),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(inbox(&s), ["Edited", "And another"]);
    // Recording outside changes in history.
    fs.write_atomic(&vp("Inbox.md"), b"# Inbox\n\n- [ ] Outside\n")
        .unwrap();
    fs.write_atomic(&vp("new.md"), b"# New\n").unwrap();
    s.external_changes(&[vp("Inbox.md"), vp("new.md")], &Actor::External)
        .unwrap();
    assert_eq!(inbox(&s), ["Outside"]);
    let feed = s
        .history(&HistoryFilter {
            limit: Some(2),
            ..HistoryFilter::default()
        })
        .unwrap();
    assert!(feed.iter().all(|e| e.actor == Actor::External));
    fs.remove(&vp("new.md")).unwrap();
    s.reload().unwrap();
    assert!(s.read_note(&vp("new.md")).is_err());
}

#[test]
fn the_typed_write_path_for_mcp_and_the_cli() {
    // R-3.10.4, R-3.10.6
    use super::{SessionError, WriteMode};
    let (mut s, _) = session(&[("n.md", "# N\n\nalpha\n")]);
    let bot = Actor::Agent("bot".into());
    let rev = s.rev(&vp("n.md")).unwrap();
    assert_eq!(s.note(&vp("n.md")).unwrap().title, "N");
    assert!(s.notes().count() >= 4);
    assert!(s.listing().unwrap().files.contains(&vp("n.md")));
    assert_eq!(s.config().name, "Personal");
    assert_eq!(s.today(), date(2026, 11, 25));
    // run_op with a stale rev is refused with the current rev and content.
    let stale = ContentHash::of(b"old");
    let op = |set: &crate::ops::NoteSet<'_>, _: &mut dyn crate::ids::IdGen| {
        crate::ops::append_to_note(set, &vp("n.md"), "more", None)
    };
    match s.run_op(&bot, Some((&vp("n.md"), &stale)), &op) {
        Err(SessionError::RevMismatch {
            rev: Some(r),
            content: Some(c),
            ..
        }) => assert_eq!((r, c.as_str()), (rev, "# N\n\nalpha\n")),
        other => panic!("{other:?}"),
    }
    let applied = s.run_op(&bot, Some((&vp("n.md"), &rev)), &op).unwrap();
    assert_eq!(applied.written.len(), 1);
    assert!(s.note(&vp("n.md")).unwrap().source().contains("more"));
    // Strict writes refuse a stale rev; create-only refuses an existing note.
    let rev = s.rev(&vp("n.md")).unwrap();
    assert!(matches!(
        s.write_note(&vp("n.md"), Some(&stale), "x", &bot, WriteMode::Strict),
        Err(SessionError::RevMismatch { .. })
    ));
    assert!(matches!(
        s.write_note(&vp("n.md"), None, "x", &bot, WriteMode::Strict),
        Err(SessionError::RevMismatch { .. })
    ));
    let w = s
        .write_note(
            &vp("n.md"),
            Some(&rev),
            "# N\n\nbeta\n",
            &bot,
            WriteMode::Strict,
        )
        .unwrap();
    assert_eq!(w.rev, Some(ContentHash::of(b"# N\n\nbeta\n")));
    assert_eq!(w.merged, None);
    let same = s
        .write_note(
            &vp("n.md"),
            w.rev.as_ref(),
            "# N\n\nbeta\n",
            &bot,
            WriteMode::Strict,
        )
        .unwrap();
    assert!(same.change.is_none());
    // Edits computed from the current text, under the lock.
    let e = s
        .edit_note(&vp("n.md"), None, &bot, &|text: &str| -> Result<
            Vec<crate::format::Edit>,
            SessionError,
        > {
            let at = text.find("beta").unwrap();
            Ok(vec![crate::format::Edit {
                range: (at..at + 4).into(),
                replacement: "gamma".into(),
            }])
        })
        .unwrap();
    assert!(e.change.is_some());
    assert_eq!(s.note(&vp("n.md")).unwrap().source(), "# N\n\ngamma\n");
    let missing = s.edit_note(&vp("none.md"), None, &bot, &|_: &str| -> Result<
        Vec<crate::format::Edit>,
        SessionError,
    > { Ok(vec![]) });
    assert!(matches!(missing, Err(SessionError::Vault(_))));
    let bad = s.edit_note(&vp("n.md"), Some(&stale), &bot, &|_: &str| -> Result<
        Vec<crate::format::Edit>,
        SessionError,
    > { Ok(vec![]) });
    assert!(matches!(bad, Err(SessionError::RevMismatch { .. })));
    let records = s
        .changes(&crate::history::ChangeFilter {
            actor: Some(bot.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(records.len(), 3);
    let id = records.last().unwrap().id.clone();
    assert!(matches!(
        s.undo_change(&id, &bot).unwrap(),
        crate::vault::UndoOutcome::Undone(_)
    ));
    assert_eq!(s.note(&vp("n.md")).unwrap().source(), "# N\n\nbeta\n");
    assert_eq!(
        super::ApiError::from(SessionError::Conflict).code,
        "conflict"
    );
    assert_eq!(
        super::ApiError::from(SessionError::PartialWrite { written: vec![] }).code,
        "conflict"
    );
    assert_eq!(
        super::ApiError::from(SessionError::Op(crate::ops::OpError::IntoOwnSubtree)).code,
        "invalid"
    );
}

#[test]
fn concurrent_sessions_never_lose_a_write() {
    // R-3.10.4
    let (s, fs) = session(&[("log.md", "# Log\n")]);
    drop(s);
    let workers: Vec<_> = (0..4)
        .map(|w| {
            let fs = fs.clone();
            std::thread::spawn(move || {
                let env = VaultEnv {
                    clock: Arc::new(ManualClock::new(NOW)),
                    id_gen: Box::new(SeededIdGen::new(w)),
                };
                let mut s = Session::open("v1", fs, env).unwrap();
                for i in 0..6 {
                    s.apply_ops(
                        &[Op::AppendToNote {
                            path: vp("log.md"),
                            text: format!("- [ ] w{w} i{i}"),
                            heading: None,
                        }],
                        &APP,
                    )
                    .unwrap();
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    let text = String::from_utf8(fs.read(&vp("log.md")).unwrap().unwrap()).unwrap();
    for w in 0..4 {
        for i in 0..6 {
            assert!(
                text.contains(&format!("w{w} i{i}")),
                "w{w} i{i} missing:\n{text}"
            );
        }
    }
}

#[test]
fn title_marks_point_into_the_title() {
    // R-3.10.5
    let (s, _) = session(&[(
        "Inbox.md",
        "# Inbox\n\n- [ ]   Draft @p(high) [[Landing page]] for  #work/client @due(2026-11-28) see [x](a.md)\n",
    )]);
    let rows = s
        .query_tasks(&TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        })
        .unwrap()
        .tasks
        .unwrap();
    let row = &rows[0];
    assert_eq!(
        row.title,
        "Draft [[Landing page]] for  #work/client see [x](a.md)"
    );
    let marks: Vec<(TitleMarkKind, &str, &str)> = row
        .title_marks
        .iter()
        .map(|m| (m.kind, &row.title[m.span.range()], m.target.as_str()))
        .collect();
    assert_eq!(
        marks,
        [
            (TitleMarkKind::Link, "[[Landing page]]", "Landing page"),
            (TitleMarkKind::Tag, "#work/client", "work/client"),
            (TitleMarkKind::Link, "[x](a.md)", "a.md"),
        ]
    );
    let json = serde_json::to_value(&row.title_marks[1]).unwrap();
    assert_eq!(json["kind"], "tag");
    // R-3.6.13: a link carries what `resolve_link` takes, so a click opens it; a tag has none.
    assert!(json.get("link").is_none(), "{json}");
    let link = serde_json::to_value(&row.title_marks[0]).unwrap();
    assert_eq!(
        link["link"],
        serde_json::json!({ "kind": "note", "syntax": "wiki", "target": "Landing page" })
    );
    assert_eq!(
        serde_json::to_value(&row.title_marks[2]).unwrap()["link"],
        serde_json::json!({ "kind": "note", "syntax": "markdown", "target": "a.md" })
    );
}

#[test]
fn replay_brings_back_writes_that_never_reached_the_storage() {
    // R-3.10.9
    let (mut s, fs) = session(&[
        ("a.md", "# A\n\none\n\ntwo\n"),
        ("b.md", "# B\n"),
        ("c.md", "# C\n"),
    ]);
    let intent = |p: &str, base: Option<&str>, text: Option<&str>| NoteIntent {
        path: vp(p),
        base: base.map(str::to_owned),
        text: text.map(str::to_owned),
    };
    // Meanwhile: a.md changed elsewhere in another place, b.md is unchanged, c.md was removed.
    fs.write_atomic(&vp("a.md"), b"# A\n\none\n\nTWO\n")
        .unwrap();
    fs.remove(&vp("c.md")).unwrap();
    s.reload().unwrap();
    let done = s
        .replay(
            &[
                intent(
                    "a.md",
                    Some("# A\n\none\n\ntwo\n"),
                    Some("# A\n\nONE\n\ntwo\n"),
                ),
                intent("b.md", Some("# B\n"), Some("# B\n\nmore\n")),
                intent("c.md", Some("# C\n"), Some("# C\n\nedited\n")),
                intent("new.md", None, Some("# New\n")),
                intent("already.md", None, None),
            ],
            &APP,
        )
        .unwrap();
    assert_eq!(done.len(), 4);
    assert_eq!(
        s.read_note(&vp("a.md")).unwrap().text,
        "# A\n\nONE\n\nTWO\n"
    );
    assert_eq!(s.read_note(&vp("b.md")).unwrap().text, "# B\n\nmore\n");
    assert_eq!(s.read_note(&vp("c.md")).unwrap().text, "# C\n\nedited\n");
    assert_eq!(s.read_note(&vp("new.md")).unwrap().text, "# New\n");
    // Replaying again changes nothing.
    let again = s
        .replay(
            &[intent("b.md", Some("# B\n"), Some("# B\n\nmore\n"))],
            &APP,
        )
        .unwrap();
    assert_eq!(again.len(), 0);
    // An intended removal of a note edited since keeps the edit.
    let kept = s
        .replay(&[intent("b.md", Some("# B\n"), None)], &APP)
        .unwrap();
    assert_eq!(kept.len(), 0);
    assert!(s.read_note(&vp("b.md")).is_ok());
    // An intended removal of an unchanged note is replayed.
    s.replay(&[intent("new.md", Some("# New\n"), None)], &APP)
        .unwrap();
    assert!(s.read_note(&vp("new.md")).is_err());
}

#[test]
fn replaying_a_merged_intent_again_changes_nothing() {
    // R-3.10.9: replaying twice changes nothing more, also after a merge with a conflict
    // callout and after a merge with no base.
    let (mut s, fs) = session(&[("a.md", "# A\n\none\n"), ("b.md", "# B\n\nx\n")]);
    fs.write_atomic(&vp("a.md"), b"# A\n\nTHEIRS\n").unwrap();
    s.reload().unwrap();
    let intents = [
        NoteIntent {
            path: vp("a.md"),
            base: Some("# A\n\none\n".into()),
            text: Some("# A\n\nMINE\n".into()),
        },
        NoteIntent {
            path: vp("b.md"),
            base: None,
            text: Some("# B\n\nx\n\ny\n".into()),
        },
    ];
    let first = s.replay(&intents, &APP).unwrap();
    assert!(!first[0].conflicts.is_empty(), "{first:?}");
    let a = s.read_note(&vp("a.md")).unwrap().text;
    let b = s.read_note(&vp("b.md")).unwrap().text;
    let again = s.replay(&intents, &APP).unwrap();
    assert_eq!(s.read_note(&vp("a.md")).unwrap().text, a);
    assert_eq!(s.read_note(&vp("b.md")).unwrap().text, b);
    assert_eq!(again.len(), 0, "{again:?}");
}

/// A storage that lets a test act as another program at a chosen moment
/// ([`crate::vault::TestFs`]: a read that meddles or fails once, note swaps in order, stamps).
type Meddler = crate::vault::TestFs;

fn meddled(files: &[(&str, &str)]) -> (Session, Arc<Meddler>) {
    let fs = Arc::new(Meddler::default());
    let mut s = Session::init(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &APP,
        env(),
    )
    .unwrap()
    .with_now(now());
    for (p, text) in files {
        let expected = s.read_note(&vp(p)).ok().map(|d| d.hash);
        s.apply_ops(
            &[Op::WriteNote {
                vault: "v1".into(),
                path: vp(p),
                expected,
                text: (*text).to_owned(),
            }],
            &APP,
        )
        .unwrap();
    }
    fs.swaps.lock().unwrap().clear();
    (s, fs)
}

fn move_buy_to_later(s: &mut Session) -> Result<ApplyResult, super::ApiError> {
    s.apply_ops(
        &[Op::Move {
            task: at("Inbox.md", 3),
            before: None,
            note: vp("Later.md"),
        }],
        &APP,
    )
}

#[test]
fn r_3_10_4_a_multi_file_write_reruns_when_its_first_file_changed() {
    // R-3.10.4: new notes first, then edits, then removals; the first note changed underneath
    // means a re-run, and the task is moved exactly once.
    let (mut s, fs) = meddled(&[
        ("Inbox.md", "# Inbox\n\n- [ ] Buy milk\n"),
        ("Later.md", "# Later\n"),
    ]);
    fs.on_read("Later.md", "Later.md", "# Later\n\noutside\n");
    move_buy_to_later(&mut s).unwrap();
    let later = s.read_note(&vp("Later.md")).unwrap().text;
    assert_eq!(later.matches("Buy milk").count(), 1, "{later}");
    assert!(later.contains("outside"));
    assert!(
        !s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("Buy milk")
    );
    // The target (an insertion) was written before the source (a removal), on both attempts.
    let swaps = fs.swaps.lock().unwrap().clone();
    assert_eq!(swaps.first().map(String::as_str), Some("Later.md"));
    assert_eq!(swaps.last().map(String::as_str), Some("Inbox.md"));
}

#[test]
fn r_3_10_4_a_note_changed_after_the_first_write_stops_naming_the_written_notes() {
    // R-3.10.4: "stops with the written notes named (`conflict`)"; no text is lost.
    let (mut s, fs) = meddled(&[
        ("Inbox.md", "# Inbox\n\n- [ ] Buy milk\n"),
        ("Later.md", "# Later\n"),
    ]);
    fs.on_read(
        "Inbox.md",
        "Inbox.md",
        "# Inbox\n\n- [ ] Buy milk\n- [ ] outside\n",
    );
    let e = move_buy_to_later(&mut s).unwrap_err();
    assert_eq!(e.code, "conflict");
    assert!(
        e.message
            .contains("only these files were written: Later.md"),
        "{}",
        e.message
    );
    let inbox = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert!(
        inbox.contains("Buy milk") && inbox.contains("outside"),
        "{inbox}"
    );
    assert!(
        s.read_note(&vp("Later.md"))
            .unwrap()
            .text
            .contains("Buy milk")
    );
    assert_eq!(*fs.swaps.lock().unwrap(), ["Later.md"]);
}

#[test]
fn r_3_10_4_a_move_to_a_new_note_creates_it_before_removing_the_task() {
    // R-3.10.4: new notes first, removals last.
    let (mut s, fs) = meddled(&[("Inbox.md", "# Inbox\n\n- [ ] Buy milk\n")]);
    s.apply_ops(
        &[Op::Move {
            task: at("Inbox.md", 3),
            before: None,
            note: vp("New.md"),
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(*fs.swaps.lock().unwrap(), ["New.md", "Inbox.md"]);
}

#[test]
fn r_3_10_4_partial_writes_name_every_written_note() {
    // R-3.10.4
    let e = super::ApiError::from(super::SessionError::PartialWrite {
        written: vec![vp("a.md"), vp("notes/b.md")],
    });
    assert_eq!(e.code, "conflict");
    assert!(
        e.message
            .ends_with("only these files were written: a.md, notes/b.md")
    );
}

#[test]
fn r_3_10_1_a_failed_read_is_not_a_deletion() {
    // R-3.10.1: only a missing file is dropped; a read error keeps the note and is reported.
    let (mut s, fs) = meddled(&[("Inbox.md", "# Inbox\n\n- [ ] Buy milk\n")]);
    *fs.fail.lock().unwrap() = Some(vp("Inbox.md"));
    fs.inner
        .write_atomic(&vp("Inbox.md"), b"# Inbox\n\n- [ ] Changed\n")
        .unwrap();
    let e = s.file_changed(&[vp("Inbox.md")]).unwrap_err();
    assert_eq!(e.code, "io");
    assert!(
        s.note(&vp("Inbox.md"))
            .unwrap()
            .source()
            .contains("Buy milk")
    );
    assert!(s.list_notes(None).iter().any(|n| n.path == vp("Inbox.md")));
    *fs.fail.lock().unwrap() = Some(vp("Inbox.md"));
    assert_eq!(s.reload().unwrap_err().code, "io");
    assert!(s.note(&vp("Inbox.md")).is_some());
    s.file_changed(&[vp("Inbox.md")]).unwrap();
    assert!(
        s.note(&vp("Inbox.md"))
            .unwrap()
            .source()
            .contains("Changed")
    );
}

#[test]
fn r_3_10_1_changed_files_still_names_the_others_when_one_read_fails() {
    // R-3.10.1: every path is re-read when one fails, and the changed ones come back beside the
    // error, so the desktop shell still tells the UI about them.
    // Decision 2026-11-30-the-watcher-reports-what-changed-on-disk.
    let (mut s, fs) = meddled(&[("a.md", "# A\n"), ("b.md", "# B\n")]);
    *fs.fail.lock().unwrap() = Some(vp("a.md"));
    fs.inner
        .write_atomic(&vp("a.md"), b"# A\n\nmore\n")
        .unwrap();
    fs.inner
        .write_atomic(&vp("b.md"), b"# B\n\nmore\n")
        .unwrap();
    let (changed, read) = s.changed_files(&[vp("a.md"), vp("b.md")]);
    assert_eq!(changed, [vp("b.md")]);
    assert_eq!(read.unwrap_err().code, "io");
    assert!(s.note(&vp("a.md")).is_some());
    // A note overwritten with bytes that are not UTF-8 text is gone, named once.
    fs.inner.write_atomic(&vp("b.md"), b"\xff\xfe").unwrap();
    let (changed, read) = s.changed_files(&[vp("b.md")]);
    read.unwrap();
    assert_eq!(changed, [vp("b.md")]);
    assert!(s.note(&vp("b.md")).is_none());
    let (changed, read) = s.changed_files(&[vp("b.md")]);
    read.unwrap();
    assert_eq!(changed, Vec::<VaultPath>::new());
}

#[test]
fn a_stale_task_address_never_acts_on_another_task() {
    // TaskAddress: the id is preferred over the line; an id the vault no longer has means the
    // task is gone, even when another task now sits on that line.
    let (mut s, _) = session(&[("Inbox.md", "# Inbox\n\n- [ ] A @id(t-aaaa)\n- [ ] B\n")]);
    s.apply_ops(
        &[Op::EditNote {
            path: vp("Inbox.md"),
            expected: None,
            edits: vec![FindReplace {
                find: "- [ ] A @id(t-aaaa)\n".into(),
                replace: String::new(),
            }],
        }],
        &APP,
    )
    .unwrap();
    let mut stale = at("Inbox.md", 3);
    stale.id = Some(crate::ids::TaskId::parse("t-aaaa").unwrap());
    let e = s
        .apply_ops(
            &[Op::Complete {
                task: stale,
                outcome: None,
                option: None,
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "notFound");
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "# Inbox\n\n- [ ] B\n"
    );
}

#[test]
fn ops_for_another_vault_are_not_found_here() {
    // R-3.10.2: a request names its vault; an address for another vault writes nothing.
    let (mut s, _) = session(&[("Inbox.md", "# Inbox\n\n- [ ] A\n")]);
    let mut other = at("Inbox.md", 3);
    other.vault = "v2".into();
    let e = s
        .apply_ops(
            &[Op::Complete {
                task: other.clone(),
                outcome: None,
                option: None,
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "notFound");
    assert_eq!(s.get_task(&other).unwrap_err().code, "notFound");
    assert_eq!(
        s.read_note(&vp("Inbox.md")).unwrap().text,
        "# Inbox\n\n- [ ] A\n"
    );
}

#[test]
fn r_3_2_28_completing_a_task_in_a_ten_thousand_note_vault_copies_no_notes() {
    // R-3.2.28 (10,000 notes): an op builds its note set from references; it used to
    // deep-copy every parsed note twice per click.
    let (mut s, fs) = session(&[]);
    for i in 0..10_000 {
        fs.write_atomic(
            &vp(&format!("n/{i}.md")),
            format!("# Note {i}\n\n- [ ] task {i} #t [[Note {}]]\n", i + 1).as_bytes(),
        )
        .unwrap();
    }
    s.reload().unwrap();
    let started = std::time::Instant::now();
    s.apply_ops(
        &[Op::Complete {
            task: at("n/5.md", 3),
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
    let took = started.elapsed();
    assert!(s.read_note(&vp("n/5.md")).unwrap().text.contains("- [x]"));
    assert!(took < std::time::Duration::from_secs(5), "took {took:?}");
}

fn title_fragment() -> impl proptest::strategy::Strategy<Value = String> {
    use proptest::prelude::*;
    prop_oneof![
        3 => "[a-zäöüé日本🎉]{1,6}",
        1 => "#[a-zé]{1,5}(/[a-z]{1,3})?".prop_map(|s| s),
        1 => "\\[\\[[A-Za-zé ]{1,6}\\]\\]".prop_map(|s| s),
        1 => Just("[x](a.md)".to_owned()),
        1 => Just("@p(high)".to_owned()),
        1 => Just("@due(2026-11-28)".to_owned()),
        1 => Just("@zz".to_owned()),
    ]
}

proptest::proptest! {
    /// R-3.10.5, R-3.1.15: every title mark points into the title at exactly the link's or
    /// tag's text, on character boundaries, in order.
    #[test]
    fn r_3_10_5_title_marks_slice_the_title(
        parts in proptest::collection::vec(
            (title_fragment(), proptest::sample::select(vec![" ", "  ", "\t", " \t "])),
            1..8,
        ),
    ) {
        use proptest::prelude::*;
        let mut line = "- [ ]".to_owned();
        for (p, sep) in &parts {
            line.push_str(sep);
            line.push_str(p);
        }
        let text = format!("# N\n\n{line}\n");
        let note = crate::format::ParsedNote::parse(vp("n.md"), text.as_str());
        prop_assume!(note.tasks.len() == 1);
        let task = &note.tasks[0];
        let marks = super::title_marks(&note, 0);
        let sources: Vec<&str> = task
            .links
            .iter()
            .map(|l| &text[l.span.range()])
            .chain(
                note.tags
                    .iter()
                    .filter(|o| task.location.line_span.contains(o.span))
                    .map(|o| &text[o.span.range()]),
            )
            .collect();
        prop_assert_eq!(marks.len(), sources.len());
        for m in &marks {
            let got = task.title.get(m.span.range());
            prop_assert!(got.is_some_and(|g| sources.contains(&g)), "{:?} in {:?}", m, task.title);
        }
        prop_assert!(marks.windows(2).all(|w| w[0].span.end <= w[1].span.start));
    }
}

/// The field names of `interface name` in the app's `app/src/core/types.ts`.
fn app_type_fields(name: &str) -> Vec<String> {
    let ts = include_str!("../../../../app/src/core/types.ts");
    let start = ts
        .find(&format!("export interface {name} {{"))
        .unwrap_or_else(|| panic!("no interface {name} in types.ts"));
    let body = &ts[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find("\n}").unwrap()];
    let mut fields: Vec<String> = body
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("readonly "))
        .filter_map(|l| {
            let name = l.trim_start_matches("readonly ").split(':').next()?;
            Some(name.trim_end_matches('?').to_owned())
        })
        .collect();
    fields.sort();
    fields
}

/// The body of `export type name = ...;` in app/src/core/types.ts.
fn app_type_body(name: &str) -> &'static str {
    let ts = include_str!("../../../../app/src/core/types.ts");
    let start = ts
        .find(&format!("export type {name} ="))
        .unwrap_or_else(|| panic!("no type {name} in types.ts"));
    let body = &ts[start..];
    &body[..body.find(";\n").unwrap()]
}

/// The `kind`s of a tagged union type in app/src/core/types.ts, sorted.
fn app_union_kinds(name: &str) -> Vec<String> {
    let body = app_type_body(name);
    let mut kinds: Vec<String> = body
        .split("readonly kind: \"")
        .skip(1)
        .filter_map(|rest| Some(rest.split('"').next()?.to_owned()))
        .collect();
    kinds.sort();
    kinds
}

#[test]
fn r_3_10_2_field_changes_are_the_app_s() {
    // R-3.10.2: every `ops::FieldChange` the bridge accepts is in types.ts's union, and no more.
    // The match makes a new variant fail to compile until it is listed here.
    use crate::ops::FieldChange;
    let all = [
        FieldChange::Title { title: "t".into() },
        FieldChange::Set {
            key: "due".into(),
            value: None,
        },
        FieldChange::Add {
            key: "remind".into(),
            value: None,
        },
        FieldChange::Remove { key: "due".into() },
        FieldChange::RemoveValue {
            key: "blocked-by".into(),
            value: "t-aaaa".into(),
        },
    ];
    for c in &all {
        match c {
            FieldChange::Title { .. }
            | FieldChange::Set { .. }
            | FieldChange::Add { .. }
            | FieldChange::Remove { .. }
            | FieldChange::RemoveValue { .. } => {}
        }
    }
    let mut kinds: Vec<String> = all
        .iter()
        .map(|c| {
            serde_json::to_value(c).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    kinds.sort();
    assert_eq!(kinds, app_union_kinds("FieldChange"));
}

#[test]
fn r_3_10_2_apply_results_and_merges_have_the_app_s_shape() {
    // R-3.10.2 (field names follow app/src/core/types.ts), R-3.10.6 (a merged write names the
    // conflict callouts it wrote).
    let (mut s, _) = session(&[("n.md", "# N\n\none\n")]);
    let base = s.read_note(&vp("n.md")).unwrap().hash;
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("n.md"),
            expected: Some(base),
            text: "# N\n\ntheirs\n".into(),
        }],
        &APP,
    )
    .unwrap();
    let merged = write_n_from(&mut s, base, "# N\n\nmine\n");
    assert_eq!(merged.merges.len(), 1);
    assert_eq!(json_fields(&merged), app_type_fields("ApplyResult"));
    assert_eq!(json_fields(&merged.merges[0]), app_type_fields("NoteMerge"));
    let conflict = &merged.merges[0].conflicts[0];
    assert_eq!(json_fields(conflict), app_type_fields("ConflictInfo"));
    assert_eq!(serde_json::to_value(conflict).unwrap()["kind"], "text");
}

#[test]
fn r_3_6_16_a_task_moves_before_another_in_that_task_s_note() {
    // R-3.6.16, R-3.1.44: with its subtree, at the other task's indentation.
    let (mut s, _) = session(&[
        ("Inbox.md", "# Inbox\n\n- [ ] Move me\n  - [ ] child\n"),
        ("b.md", "# B\n\n- [ ] First\n  - [ ] Sub\n"),
    ]);
    s.apply_ops(
        &[Op::Move {
            task: at("Inbox.md", 3),
            before: Some(at("b.md", 4)),
            note: vp("b.md"),
        }],
        &APP,
    )
    .unwrap();
    let b = s.read_note(&vp("b.md")).unwrap().text;
    assert!(
        b.starts_with("# B\n\n- [ ] First\n  - [ ] Move me @id("),
        "{b}"
    );
    assert!(b.ends_with(")\n    - [ ] child\n  - [ ] Sub\n"), "{b}");
    assert_eq!(s.read_note(&vp("Inbox.md")).unwrap().text, "# Inbox\n\n");
    // The note named must be the other task's note.
    let e = s
        .apply_ops(
            &[Op::Move {
                task: at("b.md", 3),
                before: Some(at("b.md", 4)),
                note: vp("Inbox.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    // Before one of its own subtasks is refused.
    let e = s
        .apply_ops(
            &[Op::Move {
                task: at("b.md", 3),
                before: Some(at("b.md", 6)),
                note: vp("b.md"),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}

#[test]
fn refresh_reads_every_file_a_tool_rewrote_even_with_its_old_modification_time() {
    // R-3.10.1: `refresh` skips a file only while its settled stamp is unchanged. A tool that
    // keeps the source's modification time (rsync -t, a sync tool, a restore) still changes
    // the status-change time, so the new content is read; `reload` re-reads everything. (The
    // old expectation here, a same-size rewrite with the old time left unread, is what
    // R-3.10.1 rules out.)
    let dir = tempfile::tempdir().unwrap();
    let fs = Arc::new(crate::vault::NativeFs::new(dir.path()));
    let mut s = Session::init(
        "v1",
        fs.clone(),
        VaultConfig::new("Personal", "UTC"),
        &APP,
        env(),
    )
    .unwrap();
    let file = dir.path().join("a.md");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let set_mtime = |t: std::time::SystemTime| {
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(t)
            .unwrap();
    };
    std::fs::write(&file, "# A\n").unwrap();
    set_mtime(old);
    s.refresh().unwrap();
    assert_eq!(s.note(&vp("a.md")).unwrap().source(), "# A\n");
    // Same size, same (old) modification time: still read.
    std::fs::write(&file, "# B\n").unwrap();
    set_mtime(old);
    s.refresh().unwrap();
    assert_eq!(s.note(&vp("a.md")).unwrap().source(), "# B\n");
    std::fs::write(&file, "# C\n").unwrap();
    s.reload().unwrap();
    assert_eq!(s.note(&vp("a.md")).unwrap().source(), "# C\n");
    // A removed file is dropped.
    std::fs::remove_file(&file).unwrap();
    s.refresh().unwrap();
    assert!(s.note(&vp("a.md")).is_none());
}

#[test]
fn a_write_against_content_changed_under_the_same_stamp_succeeds() {
    // R-3.10.1, R-3.3.44: the caller read the new content; the session's copy is older but has
    // the same stamp. The write's check reads the file, so it is not refused.
    let (mut s, fs) = meddled(&[("n.md", "old text\n")]);
    let stamp = crate::vault::Stamp {
        len: 9,
        modified_nanos: 1,
        changed_nanos: 1,
        file_id: (1, 1),
    };
    fs.stamp_as(&vp("n.md"), stamp);
    s.reload().unwrap();
    fs.inner.write_atomic(&vp("n.md"), b"new text\n").unwrap();
    s.apply_ops(
        &[Op::EditNote {
            path: vp("n.md"),
            expected: Some(ContentHash::of(b"new text\n")),
            edits: vec![FindReplace {
                find: "new".into(),
                replace: "newer".into(),
            }],
        }],
        &APP,
    )
    .unwrap();
    assert_eq!(
        fs.inner.read(&vp("n.md")).unwrap().unwrap(),
        b"newer text\n"
    );
}

#[test]
fn only_refresh_trusts_an_unchanged_stamp() {
    // R-3.10.1: storage that gives the same stamp to new content (a coarse clock, a tool that
    // sets the times back). `refresh` may skip the file; a reported change, `reload` and a
    // write's retry read it.
    let (mut s, fs) = meddled(&[("a.md", "- [ ] a\n")]);
    let stamp = crate::vault::Stamp {
        len: 8,
        modified_nanos: 1,
        changed_nanos: 1,
        file_id: (1, 1),
    };
    fs.stamp_as(&vp("a.md"), stamp);
    s.reload().unwrap();
    fs.inner.write_atomic(&vp("a.md"), b"- [x] a\n").unwrap();
    s.refresh().unwrap();
    assert_eq!(
        s.note(&vp("a.md")).unwrap().source(),
        "- [ ] a\n",
        "skipped by stamp"
    );
    s.file_changed(&[vp("a.md")]).unwrap();
    assert_eq!(s.note(&vp("a.md")).unwrap().source(), "- [x] a\n");
    fs.inner.write_atomic(&vp("a.md"), b"- [ ] b\n").unwrap();
    s.reload().unwrap();
    assert_eq!(s.note(&vp("a.md")).unwrap().source(), "- [ ] b\n");
    // Removed, then recreated under the same stamp: read again.
    fs.inner.remove(&vp("a.md")).unwrap();
    s.refresh().unwrap();
    assert!(s.note(&vp("a.md")).is_none());
    fs.inner.write_atomic(&vp("a.md"), b"- [ ] c\n").unwrap();
    s.refresh().unwrap();
    assert_eq!(s.note(&vp("a.md")).unwrap().source(), "- [ ] c\n");
}

/// Writes `path` as `actor`, as a whole-note write.
fn write_as(s: &mut Session, path: &str, actor: &Actor) {
    write_text_as(s, path, &format!("# {path}\n"), actor);
}

/// Writes `text` to the note `path` as `actor`, whatever it held, as a whole-note write.
fn write_text_as(s: &mut Session, path: &str, text: &str, actor: &Actor) {
    let expected = s.read_note(&vp(path)).ok().map(|d| d.hash);
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp(path),
            expected,
            text: text.to_owned(),
        }],
        actor,
    )
    .unwrap();
}

#[test]
fn history_actor_filters_count_app_and_cli_as_people_and_external_as_other_apps() {
    // R-3.10.7, R-3.6.23 (docs/decisions: the Changes feed's actor filters). Before the fix,
    // `people` listed `user:` actors only, so the owner's own `app` edits were unfindable, and
    // there was no filter for `external` edits.
    let (mut s, _) = session(&[]);
    write_as(&mut s, "u.md", &Actor::User("u-1".into()));
    write_as(&mut s, "a.md", &Actor::App);
    write_as(&mut s, "c.md", &Actor::Cli);
    write_as(&mut s, "g.md", &Actor::agent("claude").unwrap());
    write_as(&mut s, "d.md", &Actor::Device("laptop".into()));
    write_as(&mut s, "s.md", &Actor::System);
    write_as(&mut s, "e.md", &Actor::External);
    let paths = |kind: &str| -> Vec<String> {
        s.history(&HistoryFilter {
            actor_kind: Some(kind.into()),
            ..HistoryFilter::default()
        })
        .unwrap()
        .iter()
        .filter(|e| e.paths[0].as_str().len() == 4) // only this test's notes
        .map(|e| e.paths[0].as_str().to_owned())
        .collect()
    };
    assert_eq!(paths("people"), ["c.md", "a.md", "u.md"]);
    assert_eq!(paths("agents"), ["g.md"]);
    assert_eq!(paths("devices"), ["d.md"]);
    assert_eq!(paths("apps"), ["e.md"]);
    let all = s.history(&HistoryFilter::default()).unwrap();
    assert!(
        all.iter().any(|e| e.paths[0].as_str() == "s.md"),
        "system changes are listed unfiltered"
    );
}

#[test]
fn history_unreviewed_filter_and_paging_by_limit() {
    // R-3.6.23: the unreviewed filter is the core's, applied before `limit`, so paging never
    // drops an older unreviewed change. Review mode does not exist yet: every change is
    // reviewed, so the filter lists none however long the history is.
    let (mut s, _) = session(&[("Inbox.md", INBOX)]);
    for i in 0..5 {
        set_inbox_title(&mut s, 3, &format!("T{i}"));
    }
    let page = |limit: usize| {
        s.history(&HistoryFilter {
            limit: Some(limit),
            ..HistoryFilter::default()
        })
        .unwrap()
    };
    // Paging by a larger limit lists the same entries first, then older ones.
    let (first, more) = (page(2), page(4));
    assert_eq!(first.len(), 2);
    assert_eq!(&more[..2], &first[..]);
    assert_eq!(more.len(), 4);
    let unreviewed = s
        .history(&HistoryFilter {
            unreviewed: true,
            limit: Some(2),
            ..HistoryFilter::default()
        })
        .unwrap();
    assert_eq!(unreviewed, Vec::new());
    // The sidebar's count (2026-12-09: one count, not a page of 500 entries per change) counts
    // what the filter lists, unlimited.
    let all_unreviewed = s
        .history(&HistoryFilter {
            unreviewed: true,
            ..HistoryFilter::default()
        })
        .unwrap();
    assert_eq!(s.unreviewed_count().unwrap(), all_unreviewed.len());
    assert!(!page(usize::MAX).is_empty(), "the history has changes");
    let f: HistoryFilter = serde_json::from_value(
        serde_json::json!({ "actorKind": "apps", "unreviewed": true, "limit": 201 }),
    )
    .unwrap();
    assert_eq!(
        (f.actor_kind.as_deref(), f.unreviewed, f.limit),
        (Some("apps"), true, Some(201))
    );
}

#[test]
fn request_dates_are_read_by_the_format_date_parser() {
    // R-3.10.2, R-3.1.17: jiff's own parser would take each of these forms as 2026-12-01.
    for due in [
        "20261201",
        "+002026-12-01",
        "2026-12-01T15:00",
        "2026-12-01 15:00",
        "2026-12-01T15",
        "2026-12-01[Europe/Paris]",
    ] {
        let r = serde_json::from_value::<Op>(serde_json::json!({
            "kind": "set_due",
            "task": { "vault": "v1", "path": "Inbox.md", "line": 3, "id": null },
            "due": due
        }));
        assert!(r.is_err(), "{due}");
    }
    let cleared: Op = serde_json::from_value(serde_json::json!({
        "kind": "set_due",
        "task": { "vault": "v1", "path": "Inbox.md", "line": 3, "id": null },
        "due": null
    }))
    .unwrap();
    assert_eq!(
        cleared,
        Op::SetDue {
            task: at("Inbox.md", 3),
            due: None
        }
    );
}

#[test]
fn r_3_6_14_set_due_keeps_the_time_and_offset_of_the_due_it_replaces() {
    // Regression: SetDue wrote a bare date, so `t`, `m` and the date picker dropped the time
    // (docs/decisions/2026-11-27-rescheduling-a-task-keeps-its-due-time.md).
    let inbox = "# Inbox\n\n- [ ] Timed @due(2026-11-28T15:00) @id(t-a1)\n- [ ] Fixed @due(2026-11-28T09:30+02:00) @id(t-a2)\n- [ ] Bare @due(2026-11-28) @id(t-a3)\n- [ ] None @id(t-a4)\n";
    let (mut s, _) = session(&[("Inbox.md", inbox)]);
    let due = |line, d| Op::SetDue {
        task: at("Inbox.md", line),
        due: d,
    };
    let to = Some(date(2026, 12, 2));
    s.apply_ops(&[due(3, to), due(4, to), due(5, to), due(6, to)], &APP)
        .unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    let lines: Vec<&str> = text.lines().skip(2).collect();
    assert_eq!(
        lines[..3],
        [
            "- [ ] Timed @due(2026-12-02T15:00) @id(t-a1)",
            // An offset time is rewritten in UTC, at its local time in the viewer's zone (UTC
            // here) (docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
            "- [ ] Fixed @due(2026-12-02T07:30Z) @id(t-a2)",
            "- [ ] Bare @due(2026-12-02) @id(t-a3)",
        ]
    );
    assert!(lines[3].contains("@due(2026-12-02)"), "{text}");
    // Setting the date it already has changes nothing.
    let same = s.apply_ops(&[due(3, to)], &APP).unwrap();
    assert!(same.change.is_none());
    // Clearing removes the whole token, time included.
    s.apply_ops(&[due(3, None)], &APP).unwrap();
    assert!(
        s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("- [ ] Timed @id(t-a1)\n")
    );
}

#[test]
fn r_3_6_14_set_due_time_keeps_the_date_and_writes_utc() {
    // Regression: the detail panel built `@due(<date>T<time>)` itself; the core now sets the
    // time, keeping the date. An explicit offset is not kept: the time is written in UTC
    // (R-3.1.62, docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
    let inbox = "# Inbox\n\n- [ ] Fixed @due(2026-11-28T15:00+01:00) @id(t-a1)\n- [ ] Bare @due(2026-11-28) @id(t-a2)\n- [ ] None @id(t-a3)\n";
    let (mut s, _) = session(&[("Inbox.md", inbox)]);
    let time = |line, t: Option<&str>| Op::SetDueTime {
        task: at("Inbox.md", line),
        time: t.map(str::to_owned),
    };
    s.apply_ops(&[time(3, Some("16:00")), time(4, Some("09:15"))], &APP)
        .unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    // The time is the viewer's local one (UTC here), stored in UTC
    // (docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).
    assert!(
        text.contains("- [ ] Fixed @due(2026-11-28T16:00Z) @id(t-a1)\n"),
        "{text}"
    );
    assert!(
        text.contains("- [ ] Bare @due(2026-11-28T09:15Z) @id(t-a2)\n"),
        "{text}"
    );
    s.apply_ops(&[time(4, None)], &APP).unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert!(
        text.contains("- [ ] Bare @due(2026-11-28) @id(t-a2)\n"),
        "{text}"
    );
    for (line, t) in [(5, Some("10:00")), (3, Some("25:00")), (3, Some("10"))] {
        let e = s.apply_ops(&[time(line, t)], &APP).unwrap_err();
        assert_eq!(e.code, "invalid", "{line} {t:?}");
    }
    let json: Op = serde_json::from_value(serde_json::json!({
        "kind": "set_due_time",
        "task": { "vault": "v1", "path": "Inbox.md", "line": 3, "id": null },
        "time": "16:00"
    }))
    .unwrap();
    assert_eq!(json, time(3, Some("16:00")));
}

#[test]
fn a_capture_with_typed_tokens_or_clicked_text_saves() {
    // R-3.7.14, R-3.10.8: before the fix each of these failed with `invalid` (InvalidTitle).
    let (mut s, _) = session(&[]);
    let mut save = |text: &str, ignored: Vec<Span>| {
        s.capture(
            &CaptureRequest {
                vault: "v1".into(),
                text: text.into(),
                ignored,
                locale: "en-GB".into(),
                date_order: None,
                defaults: None,
                project_folder: String::new(),
                parent: None,
            },
            &APP,
        )
        .unwrap()
    };
    save("Plan @due(next week) p2", vec![]);
    save("Review PR @due", vec![]);
    save("Review PR @sam", vec![Span::from(10..14)]);
    save("Ship @due(2026-12-01) tomorrow", vec![]);
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.split(" @id(").next().unwrap())
        .collect();
    assert_eq!(
        lines,
        [
            "# Inbox",
            "- [ ] Plan @due(next week) @p(medium)",
            "- [ ] Review PR @due",
            "- [ ] Review PR \\@sam",
            "- [ ] Ship tomorrow @due(2026-12-01)",
        ]
    );
}

mod activity;
mod agent_activity;
mod agents;
mod blockers;
mod bulk_undo;
mod claims;
mod comments;
mod completion;
mod context;
mod embeds;
mod file_ops;
mod files;
mod handoff;
mod insights;
mod line_endings;
mod links;
mod lists;
mod overwrites;
mod pdfs;
mod people;
mod people_list;
mod preview_run;
mod procedure_check;
mod procedures;
mod projects;
mod reads;
mod ready;
mod reorganise;
mod scorecards;
mod starter;
mod statuses;
mod subtask_capture;
mod subtrees;
mod sync_conflicts;
mod task_notes;
mod templates;
mod times;
mod versions;
mod views;

/// A capture of `text` in vault `v1`, read in en-GB, with `defaults`.
fn capture_request(text: &str, defaults: Option<TaskDefaults>) -> CaptureRequest {
    CaptureRequest {
        vault: "v1".into(),
        text: text.into(),
        ignored: vec![],
        locale: "en-GB".into(),
        date_order: None,
        defaults,
        project_folder: String::new(),
        parent: None,
    }
}

fn save(
    s: &mut Session,
    text: &str,
    defaults: Option<TaskDefaults>,
) -> Result<CaptureResult, super::ApiError> {
    s.capture(&capture_request(text, defaults), &APP)
}

#[test]
fn r_3_7_15_hash_name_previews_an_existing_or_new_project() {
    // R-3.7.15: `#Name` matches a project's title, folder name or key, ignoring case and
    // accents.
    let (s, _) = session(&[(
        "projects/Café/index.md",
        "---\ntype: project\nkey: cafe-x\ntitle: Café Plans\n---\n# Café Plans\n",
    )]);
    for typed in ["#cafe", "#\"cafe plans\"", "#CAFE-X", "#Café"] {
        let p = s
            .capture_preview(&format!("Order beans {typed}"), &[], "en-GB", None)
            .unwrap();
        let project = p.project.unwrap();
        assert!(project.exists, "{typed}");
        assert_eq!(project.key.as_deref(), Some("cafe-x"), "{typed}");
        assert_eq!(p.title, "Order beans");
    }
    let p = s
        .capture_preview("Buy domain #Website", &[], "en-GB", None)
        .unwrap();
    let project = p.project.unwrap();
    assert_eq!(
        (project.name.as_str(), project.exists, project.key),
        ("Website", false, None)
    );
    assert!(p.chips.iter().any(|c| c.field == Field::Project));
}

#[test]
fn r_3_7_15_a_new_hash_name_creates_the_project_with_its_task() {
    // R-3.7.15, R-3.3.58, R-3.10.8: "Buy domain #Website today" in Today creates the project
    // folder (at the vault's root, marked; in `projects/` before
    // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md)
    // and puts the task in its index.md, due today, not in the Inbox.
    let (mut s, _) = session(&[]);
    let r = save(
        &mut s,
        "Buy domain #Website today",
        Some(TaskDefaults {
            due: Some(date(2026, 11, 25)),
            ..TaskDefaults::default()
        }),
    )
    .unwrap();
    assert_eq!(r.created_project.as_deref(), Some("website"));
    assert_eq!(r.task.path, vp("Website/index.md"));
    assert_eq!(r.changes.len(), 2, "the project, then the task");
    let text = s.read_note(&vp("Website/index.md")).unwrap().text;
    assert!(
        text.starts_with(
            "---\ntype: project\n---\n# Website\n- [ ] Buy domain @due(2026-11-25) @id("
        ),
        "{text}"
    );
    let projects = s.list_projects();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].open_tasks, 1);
    let inbox = s
        .query_tasks(&TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        })
        .unwrap();
    assert_eq!(titles(&inbox), Vec::<&str>::new());
    // The second time it exists: no new project.
    let again = save(&mut s, "Renew cert #website", None).unwrap();
    assert_eq!(again.created_project, None);
    assert_eq!(again.task.path, vp("Website/index.md"));
    assert_eq!(s.list_projects().len(), 1);
}

#[test]
fn r_3_1_3_a_task_for_a_project_goes_into_its_index_spelled_in_any_case() {
    // R-3.1.3, R-3.1.36: `Index.md` is the project's index; no clashing `index.md` is created.
    let (mut s, fs) = session(&[(
        "projects/Site/Index.md",
        "---\ntype: project\nkey: site-x\n---\n# Site\n",
    )]);
    let r = save(&mut s, "Buy domain #site-x", None).unwrap();
    assert_eq!(r.task.path, vp("projects/Site/Index.md"));
    assert!(fs.read(&vp("projects/Site/index.md")).unwrap().is_none());
}

#[test]
fn r_3_10_8_a_refused_capture_creates_no_project() {
    // R-3.10.8: an unknown `>Name` is `notFound`; the new `#Name` it came with is not created.
    // New projects go to the vault's root (in `projects/` before
    // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
    let (mut s, _) = session(&[]);
    let e = save(&mut s, "Buy domain #Website >Nowhere", None).unwrap_err();
    assert_eq!(e.code, "notFound");
    assert_eq!(s.list_projects(), Vec::new());
    assert!(s.read_note(&vp("Website/index.md")).is_err());
    // A `>Name` naming the project the `#Name` creates goes to that project.
    let r = save(&mut s, "Buy domain #Website >website", None).unwrap();
    assert_eq!(r.created_project.as_deref(), Some("website"));
    assert_eq!(r.task.path, vp("Website/index.md"));
    assert!(!r.inbox);
    // So does a `>Name` naming it by its planned key, or by its folder's portable name, as
    // `Projects::by_name` finds it once it exists.
    let r = save(&mut s, "Buy domain #\"Web Site\" >web-site", None).unwrap();
    assert_eq!(r.created_project.as_deref(), Some("web-site"));
    assert_eq!(r.task.path, vp("Web Site/index.md"));
    let r = save(&mut s, "Plan #\"Q3: Launch\" >\"Q3- Launch\"", None).unwrap();
    assert_eq!(r.task.path, vp("Q3- Launch/index.md"));
    assert!(!r.inbox);
    // Where the task went is said by the result: nothing named, the Inbox.
    assert!(save(&mut s, "Call Bob", None).unwrap().inbox);
}

#[test]
fn r_3_10_8_list_defaults_and_what_was_typed_wins() {
    // R-3.10.8: the list's due date, priority, tag and project fill what was not typed.
    let (mut s, _) = session(&[
        (
            "projects/Home/index.md",
            "---\ntype: project\n---\n# Home\n",
        ),
        (
            "projects/Work/index.md",
            "---\ntype: project\ntasks_heading: Next\n---\n# Work\n\nIntro.\n\n## Later\n",
        ),
    ]);
    let defaults = TaskDefaults {
        due: Some(date(2026, 11, 30)),
        project: Some("home".into()),
        tag: Some("errand".into()),
        priority: Some(Priority::Medium),
        status: Some("waiting".into()),
    };
    let r = save(&mut s, "Fix tap", Some(defaults.clone())).unwrap();
    assert_eq!(r.task.path, vp("projects/Home/index.md"));
    let row = s.get_task(&r.task).unwrap().task;
    assert_eq!(row.title, "Fix tap #errand");
    assert_eq!(
        (row.due, row.priority, row.status_name.as_deref()),
        (
            Some(date(2026, 11, 30)),
            Some(Priority::Medium),
            Some("Waiting")
        )
    );
    // Typed date, priority and `#Name` win; a typed tag is not added twice.
    let r = save(
        &mut s,
        "Send invoice tomorrow p1 #Work #errand",
        Some(defaults.clone()),
    );
    let r = r.unwrap();
    assert_eq!(r.task.path, vp("projects/Work/index.md"));
    let row = s.get_task(&r.task).unwrap().task;
    assert_eq!(row.title, "Send invoice #errand");
    assert_eq!(
        (row.due, row.priority),
        (Some(date(2026, 11, 26)), Some(Priority::High))
    );
    // R-3.1.43: under the project's tasks heading, added when missing.
    let text = s.read_note(&vp("projects/Work/index.md")).unwrap().text;
    assert!(
        text.contains(
            "## Later\n\n## Next\n- [ ] Send invoice #errand @status(Waiting) @due(2026-11-26) @p(high) @id("
        ),
        "{text}"
    );
    // A `>` target wins over the list's project.
    let r = save(&mut s, "Note it >Inbox", Some(defaults.clone())).unwrap();
    assert_eq!(r.task.path, vp("Inbox.md"));
    // A typed `@status(…)` wins over the list's status: one `@status` on the line.
    let r = save(
        &mut s,
        "Chase reply @status(Blocked) >Inbox",
        Some(defaults.clone()),
    )
    .unwrap();
    assert_eq!(
        s.get_task(&r.task).unwrap().task.status_name.as_deref(),
        Some("Blocked")
    );
    let inbox = s.read_note(&vp("Inbox.md")).unwrap().text;
    let line = inbox.lines().find(|l| l.contains("Chase reply")).unwrap();
    assert!(
        line.contains("@status(Blocked)") && line.matches("@status(").count() == 1,
        "{line}"
    );
    // `>` and `#`: the note, with the project as a token.
    let r = save(&mut s, "Both >Inbox #Work", None).unwrap();
    assert_eq!(r.task.path, vp("Inbox.md"));
    assert_eq!(
        s.get_task(&r.task).unwrap().task.project.unwrap().key,
        "work"
    );
    // Bad defaults are refused.
    let unknown = save(
        &mut s,
        "x",
        Some(TaskDefaults {
            project: Some("nope".into()),
            ..TaskDefaults::default()
        }),
    );
    assert_eq!(unknown.unwrap_err().code, "notFound");
    // A status the vault does not define (R-3.6.57; a priority of 5 was refused here before
    // priorities became names, docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md).
    let someday = save(
        &mut s,
        "x",
        Some(TaskDefaults {
            status: Some("Someday".into()),
            ..TaskDefaults::default()
        }),
    );
    assert_eq!(someday.unwrap_err().code, "invalid");
    let tag = save(
        &mut s,
        "x",
        Some(TaskDefaults {
            tag: Some("bad tag".into()),
            ..TaskDefaults::default()
        }),
    );
    assert_eq!(tag.unwrap_err().code, "invalid");
}

#[test]
fn r_3_6_13_title_marks_say_what_each_link_points_at() {
    // R-3.6.13: a web address and a task link in a title carry their kind, so the UI opens the
    // first in the browser and the second as the task's details.
    let (s, _) = session(&[(
        "Inbox.md",
        "# Inbox\n\n- [ ] Read [the docs](https://example.com/a?b=1) then [[@t-abcd]]\n- [ ] Other @id(t-abcd)\n",
    )]);
    let rows = s
        .query_tasks(&TaskQuery::Builtin {
            view: BuiltinView::Inbox,
        })
        .unwrap()
        .tasks
        .unwrap();
    let row = rows.iter().find(|r| r.title.starts_with("Read")).unwrap();
    let links: Vec<serde_json::Value> = row
        .title_marks
        .iter()
        .map(|m| serde_json::to_value(m.link.as_ref().unwrap()).unwrap())
        .collect();
    assert_eq!(
        links,
        [
            serde_json::json!({ "kind": "external", "syntax": "markdown", "target": "https://example.com/a?b=1" }),
            serde_json::json!({ "kind": "task", "syntax": "wiki", "target": "t-abcd" }),
        ]
    );
    let task = row.title_marks[1].link.as_ref().unwrap();
    assert!(matches!(
        s.resolve_link(&VaultPath::new("Inbox.md").unwrap(), task),
        Some(crate::index::LinkTarget::Task(..))
    ));
}

// R-3.6.20; the product owner, 2026-11-30: "I should be free to open a note in any markdown
// editor if I want to. So even if we don't catch the changes, at the very least, it should not
// break anything." A note no Allmend process has recorded (it was there before, or written by
// another editor) and then changed by another editor still takes the app's save from the
// version the app read: merged, both edits kept, however the session took in the other
// version (not at all, a watcher's report, a reload after a watcher overflow, the refresh a
// server runs before each request). Without the version it held kept as the base, the save was
// refused as a conflict, again on every retry.
#[test]
fn r_3_6_20_a_save_from_an_unrecorded_version_merges_with_another_editor_s_change() {
    #[derive(Debug, Clone, Copy)]
    enum TakenIn {
        Not,
        Reported,
        Reloaded,
        Refreshed,
    }
    for taken_in in [
        TakenIn::Not,
        TakenIn::Reported,
        TakenIn::Reloaded,
        TakenIn::Refreshed,
    ] {
        let (mut s, fs) = session(&[]);
        let path = vp("Plan.md");
        fs.write_atomic(&path, UNRECORDED_PLAN.as_bytes()).unwrap();
        s.file_changed(std::slice::from_ref(&path)).unwrap(); // the app reads it
        let read = s.read_note(&path).unwrap().hash;
        assert_eq!(s.vault().history().blob(&read).unwrap(), None, "unrecorded");
        fs.write_atomic(&path, VIM_PLAN.as_bytes()).unwrap();
        match taken_in {
            TakenIn::Not => {}
            TakenIn::Reported => s.file_changed(std::slice::from_ref(&path)).unwrap(),
            TakenIn::Reloaded => s.reload().unwrap(),
            TakenIn::Refreshed => s.refresh().unwrap(),
        }
        assert_saved_from(&mut s, &*fs, &path, read, &format!("{taken_in:?}"));
    }
}

const UNRECORDED_PLAN: &str = "# Plan\n\nIntro\n\n- [ ] One\n\nEnd\n";
const VIM_PLAN: &str = "# Plan\n\nIntro, from vim\n\n- [ ] One\n\nEnd\n";

/// Saves the app's edit of [`UNRECORDED_PLAN`] (read at `read`) and asserts it merged with
/// [`VIM_PLAN`].
fn assert_saved_from(
    s: &mut Session,
    fs: &dyn Fs,
    path: &VaultPath,
    read: ContentHash,
    case: &str,
) {
    let saved = s
        .apply_ops(
            &[Op::WriteNote {
                vault: "v1".into(),
                path: path.clone(),
                expected: Some(read),
                text: "# Plan\n\nIntro\n\n- [ ] One\n\nEnd, from the app\n".into(),
            }],
            &APP,
        )
        .unwrap();
    assert_eq!(saved.files.len(), 1, "{case}");
    assert_eq!(
        String::from_utf8(fs.read(path).unwrap().unwrap()).unwrap(),
        "# Plan\n\nIntro, from vim\n\n- [ ] One\n\nEnd, from the app\n",
        "{case}"
    );
}

/// Storage that misbehaves on demand: once `vim_before_lock` is armed (false), vim writes
/// Plan.md just before the next write lock is taken; with `blobs_fail`, history's blobs cannot
/// be stored (a full disk).
struct Unruly {
    fs: MemoryFs,
    vim_before_lock: std::sync::atomic::AtomicBool,
    blobs_fail: std::sync::atomic::AtomicBool,
}

impl Unruly {
    fn new() -> Self {
        Self {
            fs: MemoryFs::new(),
            vim_before_lock: std::sync::atomic::AtomicBool::new(true),
            blobs_fail: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl Fs for Unruly {
    fn read(&self, p: &VaultPath) -> Result<Option<Vec<u8>>, crate::vault::FsError> {
        self.fs.read(p)
    }
    fn write_atomic(&self, p: &VaultPath, d: &[u8]) -> Result<(), crate::vault::FsError> {
        if self.blobs_fail.load(std::sync::atomic::Ordering::SeqCst)
            && p.as_str().starts_with(crate::history::BLOBS_DIR)
        {
            return Err(crate::vault::FsError::Io {
                op: "write",
                path: p.as_str().to_owned(),
                kind: std::io::ErrorKind::Other,
                message: "no space left on device".into(),
            });
        }
        self.fs.write_atomic(p, d)
    }
    fn append(&self, p: &VaultPath, d: &[u8]) -> Result<(), crate::vault::FsError> {
        self.fs.append(p, d)
    }
    fn rename(&self, a: &VaultPath, b: &VaultPath) -> Result<(), crate::vault::FsError> {
        self.fs.rename(a, b)
    }
    fn remove(&self, p: &VaultPath) -> Result<(), crate::vault::FsError> {
        self.fs.remove(p)
    }
    fn list(&self) -> Result<crate::vault::Listing, crate::vault::FsError> {
        self.fs.list()
    }
    fn swap(
        &self,
        p: &VaultPath,
        e: Option<&ContentHash>,
        n: Option<&[u8]>,
    ) -> Result<crate::vault::SwapOutcome, crate::vault::FsError> {
        self.fs.swap(p, e, n)
    }
    fn with_lock(
        &self,
        f: &mut dyn FnMut() -> Result<(), crate::vault::FsError>,
    ) -> Result<(), crate::vault::FsError> {
        if !self
            .vim_before_lock
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            self.fs.write_atomic(&vp("Plan.md"), VIM_PLAN.as_bytes())?;
        }
        self.fs.with_lock(f)
    }
}

/// A session over [`Unruly`] storage that has read Plan.md as [`UNRECORDED_PLAN`], which no
/// Allmend process recorded, with the rev it read.
fn unruly_with_unrecorded_plan() -> (Session, Arc<Unruly>, VaultPath, ContentHash) {
    let (mut s, fs) = session_on(Arc::new(Unruly::new()), &[]);
    let path = vp("Plan.md");
    fs.write_atomic(&path, UNRECORDED_PLAN.as_bytes()).unwrap();
    s.file_changed(std::slice::from_ref(&path)).unwrap();
    let read = s.read_note(&path).unwrap().hash;
    assert_eq!(s.vault().history().blob(&read).unwrap(), None, "unrecorded");
    (s, fs, path, read)
}

// R-3.6.20, as above: another editor writes the note between the save's read and its write
// (before the write lock is taken), so the write meets a changed file and is retried. The retry
// re-reads the note, replacing the version the session held; the save still merges from it.
#[test]
fn r_3_6_20_a_save_from_an_unrecorded_version_merges_when_another_editor_writes_during_it() {
    let (mut s, fs, path, read) = unruly_with_unrecorded_plan();
    fs.vim_before_lock
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_saved_from(&mut s, &*fs, &path, read, "raced");
    assert!(
        fs.vim_before_lock.load(std::sync::atomic::Ordering::SeqCst),
        "vim wrote during the save"
    );
}

// R-3.6.20 and E9: when the version the session held cannot be kept in history (a full disk), a
// save from it can no longer merge, so taking in the other version reports the failure to the
// caller, which logs it, instead of dropping it.
#[test]
fn r_3_6_20_a_held_version_that_cannot_be_kept_is_reported() {
    for reload in [false, true] {
        let (mut s, fs, path, _) = unruly_with_unrecorded_plan();
        fs.write_atomic(&path, VIM_PLAN.as_bytes()).unwrap();
        fs.blobs_fail
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let e = if reload {
            s.reload().unwrap_err()
        } else {
            s.file_changed(std::slice::from_ref(&path)).unwrap_err()
        };
        assert_eq!(e.code, "io", "reload {reload}");
        assert!(
            e.message.contains("no space left"),
            "reload {reload}: {}",
            e.message
        );
        // The other editor's version is still taken in.
        assert!(
            s.read_note(&path).unwrap().text.contains("from vim"),
            "reload {reload}"
        );
    }
}

#[test]
fn r_3_7_8_the_lists_due_date_replaces_a_repeats_first_due_date_from_today() {
    // R-3.7.8 (docs/decisions/2026-12-04-every-repeat-gets-a-first-due-date-unless-one-is-given.md):
    // the list's default due date wins over a repeat's first due date found from today, and a
    // time typed with no date joins the list's day (review question delta1#1, 2026-12-04); a date
    // phrase or a typed `@due` still wins over the list's.
    let today = Some(TaskDefaults {
        due: Some(date(2026, 11, 25)),
        ..TaskDefaults::default()
    });
    let saturday = Some(TaskDefaults {
        due: Some(date(2026, 11, 28)),
        ..TaskDefaults::default()
    });
    for (text, defaults, due) in [
        ("Sync every monday", today.clone(), "@due(2026-11-25)"),
        ("Water plants daily", saturday.clone(), "@due(2026-11-28)"),
        (
            "Stand-up daily 9am",
            saturday.clone(),
            "@due(2026-11-28T09:00",
        ),
        ("Stand-up daily 9am", None, "@due(2026-11-26T09:00"),
        // Today's list at 10:00: 09:00 has passed, so the date found from today stands
        // (tomorrow), rather than a task overdue as it is added (review question
        // vault-core-session#1); a time still to come today stays today.
        ("Stand-up daily 9am", today.clone(), "@due(2026-11-26T09:00"),
        (
            "Stand-up daily 11am",
            today.clone(),
            "@due(2026-11-25T11:00",
        ),
        // Any rule: a time still to come joins Today's day; one already past keeps the date
        // found from today, the rule's next day (Monday 30 November).
        (
            "Sync every monday 11am",
            today.clone(),
            "@due(2026-11-25T11:00",
        ),
        (
            "Sync every monday 9am",
            today.clone(),
            "@due(2026-11-30T09:00",
        ),
        ("Sync every monday", None, "@due(2026-11-30)"),
        (
            "Sync every monday tomorrow",
            today.clone(),
            "@due(2026-11-26)",
        ),
        (
            "Gym @every(friday) @due(2026-12-01)",
            saturday,
            "@due(2026-12-01)",
        ),
    ] {
        let (mut s, _) = session(&[]);
        let r = save(&mut s, text, defaults).unwrap();
        let note = s.read_note(&r.task.path).unwrap().text;
        let saved = note.lines().find(|l| l.starts_with("- [ ]")).unwrap();
        assert!(saved.contains(due), "{text}: {saved}");
        assert_eq!(saved.matches("@due(").count(), 1, "{text}: {saved}");
    }
}
