// SPDX-License-Identifier: AGPL-3.0-or-later
//! Templates (R-3.1.75, R-3.1.76, R-3.10.39, R-3.3.98's daily template) and bookmarks
//! (R-3.3.99): docs/proposals/notes-round.md §3.1, §3.5, steps 4 and 5.

use proptest::prelude::*;

use super::files::{apply, text, undo_all};
use super::*;
use crate::ops::Target;

pub(super) fn all_tasks(s: &Session) -> Vec<String> {
    let r = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: String::new(),
        })
        .unwrap();
    titles(&r).into_iter().map(str::to_owned).collect()
}

const MEETING: &str = "---\nid: n-1a2b\ntags: [meeting]\n---\n# Meeting template\n\nDate: {{date}} {{time}}\n\n## Actions\n- [ ] Send the notes @due({{date+1d}}) @id(t-tmpl)\n  - [ ] Ask {{client}}\n- [ ] Book [[Room]] @blocked-by(t-none)\n";

fn with_template() -> (Session, Arc<MemoryFs>) {
    session(&[
        ("templates/Meeting.md", MEETING),
        ("templates/sub/Daily.md", "# Daily\n\n## Log\n{{cursor}}\n"),
        ("Room.md", "# Room\n"),
        (
            "Work/index.md",
            "---\ntype: project\nkey: work\n---\n# Work\n",
        ),
        ("Plan.md", "# Plan\n\n- [ ] Real task\n"),
    ])
}

#[test]
fn r_3_1_75_a_templates_tasks_are_no_tasks_but_its_links_count() {
    // R-3.1.75 (notes-round §Q2 (a), assumed 2026-11-30, not confirmed): out of every task list
    // and query, the agenda and lookups by id; its links still backlink.
    let (s, _) = with_template();
    let tasks = all_tasks(&s);
    assert!(tasks.contains(&"Real task".to_owned()), "{tasks:?}");
    assert!(
        !tasks
            .iter()
            .any(|t| t.contains("Send the notes") || t.contains("Book"))
    );
    assert_eq!(s.agenda(date(2000, 1, 1), date(2100, 1, 1)), []);
    assert!(
        s.task_by_id(&crate::ids::TaskId::parse("t-tmpl").unwrap())
            .is_none()
    );
    let back = s.backlinks(&vp("Room.md"));
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].path, vp("templates/Meeting.md"));
    // The template is found by search and listed as a note.
    assert!(
        s.list_notes(None)
            .iter()
            .any(|n| n.path == vp("templates/Meeting.md"))
    );
}

#[test]
fn r_3_1_75_the_templates_folder_is_a_setting() {
    // R-3.1.75, R-3.3.4: `templates` names the folder; a note elsewhere is an ordinary note.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.templates = Some(vp("Blueprints"));
    let (s, _) = session_configured(
        Arc::new(MemoryFs::new()),
        config,
        &[
            ("templates/T.md", "# T\n\n- [ ] Counts\n"),
            ("blueprints/B.md", "# B\n\n- [ ] Template task\n"),
        ],
    );
    assert_eq!(all_tasks(&s), ["Counts"]);
    let listed: Vec<VaultPath> = s.templates().into_iter().map(|n| n.path).collect();
    assert_eq!(listed, [vp("blueprints/B.md")]);
}

#[test]
fn r_3_10_39_templates_are_listed_by_title() {
    // R-3.10.39
    let (s, _) = with_template();
    let listed: Vec<(String, VaultPath)> = s
        .templates()
        .into_iter()
        .map(|n| (n.title, n.path))
        .collect();
    assert_eq!(
        listed,
        [
            ("Daily".to_owned(), vp("templates/sub/Daily.md")),
            ("Meeting template".to_owned(), vp("templates/Meeting.md")),
        ]
    );
}

#[test]
fn r_3_10_39_a_note_is_made_from_a_template() {
    // R-3.10.39, R-3.1.76: expanded, ids dropped, titled with its name; one change, undoable.
    let (mut s, _) = with_template();
    let r = apply(
        &mut s,
        Op::CreateNote {
            folder: "Meetings".into(),
            name: "Kick-off".into(),
            template: Some(vp("templates/Meeting.md")),
        },
    );
    assert_eq!(r.created, Some(vp("Meetings/Kick-off.md")));
    assert_eq!(
        text(&s, "Meetings/Kick-off.md"),
        "---\ntags: [meeting]\n---\n# Kick-off\n\nDate: 2026-11-25 10:00\n\n## Actions\n- [ ] Send the notes @due(2026-11-26)\n  - [ ] Ask {{client}}\n- [ ] Book [[Room]] @blocked-by(t-none)\n"
    );
    // The copy's tasks are tasks.
    assert!(all_tasks(&s).contains(&"Send the notes".to_owned()));
    let e = s
        .apply_ops(
            &[Op::CreateNote {
                folder: String::new(),
                name: "X".into(),
                template: Some(vp("templates/Gone.md")),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!((e.code, e.field), ("notFound", Some("template")));
    // The op's JSON: `template` optional.
    let op: Op = serde_json::from_str(
        r#"{"kind":"create_note","folder":"","name":"A","template":"templates/Meeting.md"}"#,
    )
    .unwrap();
    assert!(matches!(
        op,
        Op::CreateNote {
            template: Some(_),
            ..
        }
    ));
}

#[test]
fn r_3_10_39_tasks_are_added_from_a_template_where_a_task_would_go() {
    // R-3.10.39 (notes-round §Q4 (a), assumed 2026-11-30, not confirmed): the inbox, a
    // project, a note, under a task; subtasks come along, ids are dropped, one change.
    let template = vp("templates/Meeting.md");
    for (target, path, before) in [
        (Target::Inbox, "Inbox.md", None),
        (
            Target::Project {
                key: "work".into(),
                section: None,
            },
            "Work/index.md",
            None,
        ),
        (
            Target::Note {
                path: vp("Plan.md"),
                heading: None,
            },
            "Plan.md",
            Some("# Plan\n\n- [ ] Real task\n"),
        ),
    ] {
        let (mut s, _) = with_template();
        let start = before.map_or_else(|| text(&s, path), str::to_owned);
        let r = apply(
            &mut s,
            Op::AddTasksFromTemplate {
                template: template.clone(),
                target,
            },
        );
        assert_eq!(r.changes.len(), 1);
        assert_eq!(
            text(&s, path),
            format!(
                "{start}- [ ] Send the notes @due(2026-11-26)\n  - [ ] Ask {{{{client}}}}\n- [ ] Book [[Room]] @blocked-by(t-none)\n"
            )
        );
    }
    // Under a task: indented as its subtasks.
    let (mut s, _) = with_template();
    let parent = s
        .query_tasks(&TaskQuery::Query {
            limit: None,
            text: String::new(),
        })
        .unwrap()
        .tasks
        .unwrap();
    let parent = parent.iter().find(|t| t.title == "Real task").unwrap();
    apply(
        &mut s,
        Op::AddTasksFromTemplate {
            template: vp("templates/Meeting.md"),
            target: Target::Under {
                parent: crate::ops::TaskRef {
                    path: vp("Plan.md"),
                    index: 0,
                },
            },
        },
    );
    let _ = parent;
    assert_eq!(
        text(&s, "Plan.md"),
        "# Plan\n\n- [ ] Real task\n  - [ ] Send the notes @due(2026-11-26)\n    - [ ] Ask {{client}}\n  - [ ] Book [[Room]] @blocked-by(t-none)\n"
    );
    // A template without tasks adds nothing and says so.
    let e = s
        .apply_ops(
            &[Op::AddTasksFromTemplate {
                template: vp("templates/sub/Daily.md"),
                target: Target::Inbox,
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!((e.code, e.field), ("invalid", Some("template")));
}

#[test]
fn r_3_10_39_template_text_is_the_body_for_insert_template() {
    // R-3.10.39: `{{title}}` is the note it goes into; the cursor offset comes along.
    let (s, _) = session(&[
        (
            "templates/T.md",
            "---\nid: n-1a2b\n---\n# T\n\nFor {{title}}: {{cursor}}done\n",
        ),
        ("Plan.md", "# Plan\n"),
    ]);
    let e = s
        .template_text(&vp("templates/T.md"), Some(&vp("Plan.md")))
        .unwrap();
    assert_eq!(e.text, "For Plan: done\n");
    assert_eq!(e.cursor, Some("For Plan: ".len()));
    assert_eq!(
        s.template_text(&vp("templates/x.md"), None)
            .unwrap_err()
            .code,
        "notFound"
    );
}

#[test]
fn r_3_3_98_the_daily_template_makes_the_days_note() {
    // R-3.3.98 (notes-round §Q5 (a), assumed 2026-11-30, not confirmed): the template's
    // expansion for that day, titled with its date; without one, or with one that is gone, the
    // date heading.
    let mut config = VaultConfig::new("Personal", "UTC");
    config.daily_template = Some(vp("templates/Daily.md"));
    let (mut s, _) = session_configured(
        Arc::new(MemoryFs::new()),
        config,
        &[(
            "templates/Daily.md",
            "# Daily\n\nYesterday: {{date-1d}}\n- [ ] Plan the day\n",
        )],
    );
    let r = apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(date(2026, 12, 1)),
        },
    );
    assert_eq!(r.created, Some(vp("daily/2026-12-01.md")));
    assert_eq!(
        text(&s, "daily/2026-12-01.md"),
        "# 2026-12-01\n\nYesterday: 2026-11-30\n- [ ] Plan the day\n"
    );
    apply(
        &mut s,
        Op::DeleteNote {
            path: vp("templates/Daily.md"),
        },
    );
    apply(
        &mut s,
        Op::OpenDailyNote {
            date: Some(date(2026, 12, 2)),
        },
    );
    assert_eq!(text(&s, "daily/2026-12-02.md"), "# 2026-12-02\n");
}

#[test]
fn r_3_3_98_use_as_daily_template_sets_the_key() {
    // R-3.3.98: `set_daily_template` writes `daily_template` into config.toml, as a change by
    // the actor; `null` removes it; a note that does not exist is refused.
    let (mut s, _) = with_template();
    let r = apply(
        &mut s,
        Op::SetDailyTemplate {
            template: Some(vp("templates/sub/Daily.md")),
        },
    );
    assert_eq!(r.changes.len(), 1);
    assert_eq!(
        s.config().daily_template,
        Some(vp("templates/sub/Daily.md"))
    );
    let made = apply(&mut s, Op::OpenDailyNote { date: None });
    let day = made.created.unwrap();
    assert_eq!(text(&s, day.as_str()), "# 2026-11-25\n\n## Log\n\n");
    apply(&mut s, Op::SetDailyTemplate { template: None });
    assert_eq!(s.config().daily_template, None);
    let e = s
        .apply_ops(
            &[Op::SetDailyTemplate {
                template: Some(vp("templates/None.md")),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!((e.code, e.field), ("notFound", Some("template")));
}

const BOOKMARKS: &str = "# Bookmarks\n\n- [[Plan]]\n- [[Plan#Budget|money]]\n- [[Gone]]\n- [[views/Invoices]]\n- [[logo.png]]\nKept text.\n";

/// A session holding `files` and the file `logo.png`.
fn with_logo(files: &[(&str, &str)]) -> (Session, Arc<MemoryFs>) {
    let (mut s, fs) = session(files);
    fs.write_atomic(&vp("logo.png"), b"png").unwrap();
    s.reload().unwrap();
    (s, fs)
}

/// The link of the bookmark on `line`, as `bookmarks()` gives it: what `unbookmark` and
/// `move_bookmark` carry with the line.
fn link_on(s: &Session, line: u32) -> LinkQuery {
    s.bookmarks()
        .items
        .into_iter()
        .find(|b| b.line == line)
        .unwrap()
        .link
}

fn with_bookmarks() -> (Session, Arc<MemoryFs>) {
    with_logo(&[
        ("Bookmarks.md", BOOKMARKS),
        ("Plan.md", "# Plan\n\n## Budget\n"),
        (
            "views/Invoices.md",
            "# Invoices\n\n```query\nis:open\n```\n",
        ),
        ("Other.md", "# Other\n"),
    ])
}

#[test]
fn r_3_3_99_bookmarks_are_the_links_of_the_bookmarks_note() {
    // R-3.3.99 (notes-round §Q13 (a), assumed 2026-11-30, not confirmed): in order, each with
    // its line and state; a missing one is listed as missing, not dropped.
    let (s, _) = with_bookmarks();
    let b = s.bookmarks();
    assert_eq!(b.path, vp("Bookmarks.md"));
    let lines: Vec<u32> = b.items.iter().map(|i| i.line).collect();
    assert_eq!(lines, [3, 4, 5, 6, 7]);
    assert!(matches!(&b.items[0].state, LinkState::Note { path, .. } if *path == vp("Plan.md")));
    assert!(matches!(
        &b.items[1].state,
        LinkState::Note {
            heading_found: Some(true),
            ..
        }
    ));
    assert_eq!(b.items[1].text.as_deref(), Some("money"));
    assert_eq!(b.items[2].state, LinkState::Missing);
    assert!(matches!(&b.items[4].state, LinkState::File { .. }));
    // No note: no bookmarks.
    let (s, _) = session(&[]);
    assert_eq!(s.bookmarks().items, []);
}

#[test]
fn r_3_3_99_bookmarking_appends_one_line_once() {
    // R-3.3.99: the first bookmark makes the note; a second bookmark of the same place writes
    // nothing; each write is one change by the actor.
    let (mut s, _) = with_logo(&[("Plan.md", "# Plan\n\n## Budget\n")]);
    let note = LinkTo::Note {
        path: vp("Plan.md"),
        heading: None,
    };
    let r = apply(
        &mut s,
        Op::Bookmark {
            target: note.clone(),
        },
    );
    assert_eq!(r.changes.len(), 1);
    assert_eq!(text(&s, "Bookmarks.md"), "# Bookmarks\n\n- [[Plan]]\n");
    assert_eq!(apply(&mut s, Op::Bookmark { target: note }).changes, []);
    apply(
        &mut s,
        Op::Bookmark {
            target: LinkTo::Note {
                path: vp("Plan.md"),
                heading: Some("Budget".into()),
            },
        },
    );
    apply(
        &mut s,
        Op::Bookmark {
            target: LinkTo::File {
                path: vp("logo.png"),
            },
        },
    );
    assert_eq!(
        apply(
            &mut s,
            Op::Bookmark {
                target: LinkTo::Note {
                    path: vp("Plan.md"),
                    heading: Some("budget".into()),
                },
            },
        )
        .changes,
        []
    );
    assert_eq!(
        text(&s, "Bookmarks.md"),
        "# Bookmarks\n\n- [[Plan]]\n- [[Plan#Budget]]\n- [[logo.png]]\n"
    );
    for target in [
        LinkTo::Web {
            address: "https://example.org".into(),
        },
        LinkTo::Task {
            id: crate::ids::TaskId::parse("t-1a2b").unwrap(),
        },
    ] {
        let e = s.apply_ops(&[Op::Bookmark { target }], &APP).unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some("target")));
    }
}

#[test]
fn r_3_3_99_a_bookmark_is_removed_or_moved_as_one_line() {
    // R-3.3.99
    let (mut s, _) = with_bookmarks();
    let op = Op::Unbookmark {
        line: 5,
        link: link_on(&s, 5),
    };
    apply(&mut s, op);
    assert_eq!(
        text(&s, "Bookmarks.md"),
        BOOKMARKS.replace("- [[Gone]]\n", "")
    );
    let op = Op::MoveBookmark {
        line: 6,
        link: link_on(&s, 6),
        before: Some(3),
    };
    apply(&mut s, op);
    assert_eq!(
        text(&s, "Bookmarks.md"),
        "# Bookmarks\n\n- [[logo.png]]\n- [[Plan]]\n- [[Plan#Budget|money]]\n- [[views/Invoices]]\nKept text.\n"
    );
    let op = Op::MoveBookmark {
        line: 3,
        link: link_on(&s, 3),
        before: None,
    };
    apply(&mut s, op);
    assert_eq!(
        text(&s, "Bookmarks.md"),
        "# Bookmarks\n\n- [[Plan]]\n- [[Plan#Budget|money]]\n- [[views/Invoices]]\n- [[logo.png]]\nKept text.\n"
    );
    let link = link_on(&s, 3);
    let e = s
        .apply_ops(&[Op::Unbookmark { line: 1, link }], &APP)
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}

#[test]
fn r_3_3_99_a_stale_line_is_refused_and_nothing_written() {
    // R-3.3.99: the op carries the bookmark's link with its line; when a bookmark was added
    // above since the list was read, the line holds another bookmark, which is neither removed
    // nor moved in its place.
    let (mut s, fs) = with_bookmarks();
    let gone = link_on(&s, 5);
    let fresh = BOOKMARKS.replace("- [[Plan]]\n", "- [[Other]]\n- [[Plan]]\n");
    fs.write_atomic(&vp("Bookmarks.md"), fresh.as_bytes())
        .unwrap();
    s.reload().unwrap();
    assert_eq!(link_on(&s, 5).heading.as_deref(), Some("Budget"));
    for op in [
        Op::Unbookmark {
            line: 5,
            link: gone.clone(),
        },
        Op::MoveBookmark {
            line: 5,
            link: gone.clone(),
            before: Some(3),
        },
        Op::MoveBookmark {
            line: 5,
            link: gone.clone(),
            before: None,
        },
    ] {
        let e = s.apply_ops(&[op], &APP).unwrap_err();
        assert_eq!((e.code, e.field), ("invalid", Some("link")));
        assert_eq!(text(&s, "Bookmarks.md"), fresh);
    }
    // With the line the bookmark has now, it goes.
    let op = Op::Unbookmark {
        line: 6,
        link: gone,
    };
    apply(&mut s, op);
    assert_eq!(text(&s, "Bookmarks.md"), fresh.replace("- [[Gone]]\n", ""));
}

#[test]
fn r_3_3_99_a_stale_line_with_the_same_target_is_refused() {
    // R-3.3.99: the bookmark on the line must still be the link read, in kind, syntax, target
    // and heading; one that differs only in one of them is neither removed nor moved.
    for (read, now) in [
        ("[[Plan#Budget]]", "[[Plan#Costs]]"), // heading only
        ("[[Plan.md]]", "[Plan](Plan.md)"),    // syntax only
        ("[[Plan]]", "![[Plan]]"),             // kind only
    ] {
        let note = format!("# Bookmarks\n\n- [[Other]]\n- {read}\n- {now}\n");
        let (mut s, fs) = with_logo(&[
            ("Bookmarks.md", &note),
            ("Plan.md", "# Plan\n\n## Budget\n\n## Costs\n"),
            ("Other.md", "# Other\n"),
        ]);
        let stale = link_on(&s, 4);
        let fresh = note.replace("- [[Other]]\n", "");
        fs.write_atomic(&vp("Bookmarks.md"), fresh.as_bytes())
            .unwrap();
        s.reload().unwrap();
        let held = link_on(&s, 4);
        assert_ne!(held, stale, "{read} / {now}");
        assert_eq!(held.target, stale.target, "{read} / {now}");
        for op in [
            Op::Unbookmark {
                line: 4,
                link: stale.clone(),
            },
            Op::MoveBookmark {
                line: 4,
                link: stale.clone(),
                before: Some(3),
            },
        ] {
            let e = s.apply_ops(&[op], &APP).unwrap_err();
            assert_eq!(
                (e.code, e.field),
                ("invalid", Some("link")),
                "{read} / {now}"
            );
            assert_eq!(text(&s, "Bookmarks.md"), fresh, "{read} / {now}");
        }
    }
}

#[test]
fn r_3_3_99_each_bookmark_write_is_one_undoable_change_by_its_actor() {
    // R-3.3.99: bookmark, unbookmark and move are each one change by the actor, undoable.
    let (mut s, _) = with_bookmarks();
    let ops = [
        Op::Bookmark {
            target: LinkTo::Note {
                path: vp("Other.md"),
                heading: None,
            },
        },
        Op::Unbookmark {
            line: 5,
            link: link_on(&s, 5),
        },
        Op::MoveBookmark {
            line: 7,
            link: link_on(&s, 7),
            before: Some(3),
        },
    ];
    for op in ops {
        let before = text(&s, "Bookmarks.md");
        let r = apply(&mut s, op);
        assert_eq!(r.changes.len(), 1);
        assert_ne!(text(&s, "Bookmarks.md"), before);
        let history = s.history(&HistoryFilter::default()).unwrap();
        assert_eq!(history[0].actor, APP);
        undo_all(&mut s, &r);
        assert_eq!(text(&s, "Bookmarks.md"), before);
    }
    // A `before` that is no bookmark (the note changed since it was read) is refused.
    let e = s
        .apply_ops(
            &[Op::MoveBookmark {
                line: 3,
                link: link_on(&s, 3),
                before: Some(1),
            }],
            &APP,
        )
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert_eq!(text(&s, "Bookmarks.md"), BOOKMARKS);
}

#[test]
fn r_3_3_99_the_bookmarks_note_is_a_setting() {
    // R-3.3.99, R-3.3.4
    let mut config = VaultConfig::new("Personal", "UTC");
    config.bookmarks = Some(vp("Pins/Mine.md"));
    let (mut s, _) = session_configured(
        Arc::new(MemoryFs::new()),
        config,
        &[("Plan.md", "# Plan\n")],
    );
    apply(
        &mut s,
        Op::Bookmark {
            target: LinkTo::Note {
                path: vp("Plan.md"),
                heading: None,
            },
        },
    );
    assert_eq!(text(&s, "Pins/Mine.md"), "# Bookmarks\n\n- [[Plan]]\n");
    assert_eq!(s.bookmarks().path, vp("Pins/Mine.md"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// R-3.3.99, R-3.1.49: a bookmarked note stays bookmarked through any rename or move: the
    /// link rewriting keeps the bookmarks note's link pointing at it.
    #[test]
    fn r_3_3_99_a_bookmark_follows_its_note_through_renames(
        moves in prop::collection::vec(("[A-Za-z][a-z]{0,6}( [a-z]{1,4})?", prop::option::of("[a-z]{1,5}")), 1..4),
    ) {
        // R-3.3.99
        let (mut s, _) = session(&[("Plan.md", "# Plan\n"), ("Other.md", "# Other\n")]);
        apply(&mut s, Op::Bookmark { target: LinkTo::Note { path: vp("Plan.md"), heading: None } });
        let mut at = vp("Plan.md");
        for (name, folder) in moves {
            let r = s.apply_ops(&[Op::RenameNoteAs { path: at.clone(), name: name.clone() }], &APP);
            if let Ok(r) = r {
                at = r.created.unwrap();
            }
            if let Some(f) = folder
                && s.apply_ops(&[Op::MoveNote { path: at.clone(), folder: f.clone() }], &APP).is_ok()
            {
                at = vp(&format!("{f}/{}", at.file_name()));
            }
            let b = s.bookmarks();
            prop_assert_eq!(b.items.len(), 1);
            let pointed_at = match &b.items[0].state { LinkState::Note { path, .. } => Some(path.clone()), _ => None };
            prop_assert_eq!(pointed_at, Some(at.clone()));
        }
    }
}

#[test]
fn r_3_3_99_the_bookmarks_note_is_no_backlink_of_what_it_bookmarks() {
    // R-3.3.99 (assumed 2026-11-30, not confirmed): bookmarking a note doesn't list "Bookmarks"
    // under its "Linked from"; a real note's link still does.
    let (mut s, _) = with_logo(&[
        ("Plan.md", "# Plan\n"),
        ("Notes.md", "# Notes\n\nSee [[Plan]].\n"),
    ]);
    apply(
        &mut s,
        Op::Bookmark {
            target: LinkTo::Note {
                path: vp("Plan.md"),
                heading: None,
            },
        },
    );
    let from: Vec<VaultPath> = s
        .backlinks(&vp("Plan.md"))
        .into_iter()
        .map(|b| b.path)
        .collect();
    assert_eq!(from, [vp("Notes.md")]);
}
