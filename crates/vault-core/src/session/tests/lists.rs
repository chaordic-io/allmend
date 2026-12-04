// SPDX-License-Identifier: AGPL-3.0-or-later
//! The status choice (R-3.10.18), list defaults (R-3.10.19), a project page's order (R-3.10.20),
//! recurrence data (R-3.10.21), project summaries (R-3.1.36) and moving single-note projects
//! (R-3.1.56).

use super::*;

const TASKS: &str = "# Inbox\n\n- [ ] Open one @due(2026-11-25)\n- [x] Done today @due(2026-11-20) @done(2026-11-25)\n- [x] Done before @due(2026-11-28) @done(2026-11-21)\n- [-] Dropped today @cancelled(2026-11-25)\n- [-] Dropped later @due(2026-11-30) @cancelled(2026-11-23)\n- [ ] Undated\n";

fn builtin(view: BuiltinView) -> TaskQuery {
    TaskQuery::Builtin { view }
}

fn list(s: &Session, q: &TaskQuery, c: Option<StatusChoice>) -> TaskQueryResult {
    s.query_tasks_with(q, c).unwrap()
}

#[test]
fn r_3_10_18_the_status_choice_replaces_the_status_term() {
    let (s, _) = session(&[("Inbox.md", TASKS)]);
    let inbox = builtin(BuiltinView::Inbox);
    // No choice: what the query asks for (no status term: open tasks, R-3.2.4).
    assert_eq!(titles(&list(&s, &inbox, None)), ["Open one", "Undated"]);
    assert_eq!(
        titles(&list(&s, &inbox, Some(StatusChoice::Open))),
        ["Open one", "Undated"]
    );
    // Done: done and cancelled, by completion, newest first.
    assert_eq!(
        titles(&list(&s, &inbox, Some(StatusChoice::Done))),
        [
            "Done today",
            "Dropped today",
            "Dropped later",
            "Done before"
        ]
    );
    assert_eq!(titles(&list(&s, &inbox, Some(StatusChoice::All))).len(), 6);
    // Today in Done: what was completed today.
    let today = builtin(BuiltinView::Today);
    assert_eq!(titles(&list(&s, &today, None)), ["Open one"]);
    assert_eq!(
        titles(&list(&s, &today, Some(StatusChoice::Done))),
        ["Done today", "Dropped today"]
    );
    // Upcoming in Done: completed tasks that had a due date, grouped by completion day.
    let up = list(
        &s,
        &builtin(BuiltinView::Upcoming),
        Some(StatusChoice::Done),
    );
    assert_eq!(titles(&up), ["Done today", "Dropped later", "Done before"]);
    assert_eq!(up.group, Some(crate::query::Group::Done));
    assert!(
        up.tasks
            .unwrap()
            .iter()
            .all(|t| t.group == Some(crate::query::Group::Done))
    );
    assert!(!list(&s, &today, Some(StatusChoice::Done)).status_fixed);
    // A view asking for another status keeps it, and says so.
    let fixed = TaskQuery::Query {
        limit: None,
        text: "is:done".into(),
    };
    let r = list(&s, &fixed, Some(StatusChoice::Open));
    assert!(r.status_fixed);
    assert_eq!(titles(&r), ["Done today", "Done before"]);
    let nested = TaskQuery::Query {
        limit: None,
        text: "is:open or p:high".into(),
    };
    assert!(list(&s, &nested, None).status_fixed);
    let open = TaskQuery::Query {
        limit: None,
        text: "is:open has:due".into(),
    };
    let r = list(&s, &open, Some(StatusChoice::All));
    assert!(!r.status_fixed);
    assert_eq!(r.tasks.as_ref().unwrap().len(), 4);
    let cancelled = r
        .tasks
        .unwrap()
        .into_iter()
        .find(|t| t.title == "Dropped later")
        .unwrap();
    assert_eq!(cancelled.cancelled, Some(date(2026, 11, 23)));
}

#[test]
fn r_3_10_18_done_lists_of_several_vaults_merge_newest_first() {
    // R-3.10.18, R-3.6.31: the merged list keeps the completion order.
    let (a, _) = session(&[(
        "Inbox.md",
        "- [x] a old @done(2026-11-01)\n- [x] a new @done(2026-11-20)\n",
    )]);
    let (b, _) = session(&[("Inbox.md", "- [x] b mid @done(2026-11-10)\n")]);
    let q = builtin(BuiltinView::Inbox);
    let merged = crate::session::merge::task_results([
        (
            "a".to_owned(),
            a.query_tasks_with(&q, Some(StatusChoice::Done)),
        ),
        (
            "b".to_owned(),
            b.query_tasks_with(&q, Some(StatusChoice::Done)),
        ),
    ])
    .unwrap();
    assert_eq!(titles(&merged), ["a new", "b mid", "a old"]);
}

#[test]
fn r_3_10_19_lists_say_which_fields_a_new_task_takes() {
    let (s, _) = session(&[
        ("projects/Web/index.md", "---\ntype: project\n---\n"),
        ("projects/Web/plan.md", "- [ ] x\n"),
    ]);
    let d = |q: TaskQuery| s.query_tasks(&q).unwrap().defaults;
    assert_eq!(
        d(builtin(BuiltinView::Today)),
        Some(TaskDefaults {
            due: Some(date(2026, 11, 25)),
            ..TaskDefaults::default()
        })
    );
    assert_eq!(d(builtin(BuiltinView::Inbox)), None);
    assert_eq!(d(builtin(BuiltinView::Upcoming)), None);
    assert_eq!(
        d(TaskQuery::Project { key: "web".into() })
            .unwrap()
            .project
            .as_deref(),
        Some("web")
    );
    let q = |text: &str| {
        d(TaskQuery::Query {
            limit: None,
            text: text.into(),
        })
    };
    assert_eq!(
        q("due:tomorrow #work p:medium project:Web status:blocked is:open"),
        Some(TaskDefaults {
            due: Some(date(2026, 11, 26)),
            project: Some("web".into()),
            tag: Some("work".into()),
            priority: Some(crate::model::Priority::Medium),
            status: Some("Blocked".into()),
        })
    );
    // A status the vault does not define is no default (R-3.10.19).
    assert_eq!(q("status:Someday"), None);
    // Ambiguous or not a single value: none.
    assert_eq!(q("#a #b due:<=today p:>=medium"), None);
    assert_eq!(q("status:Blocked or status:Waiting"), None);
    assert_eq!(q("#a or #b"), None);
    assert_eq!(q("project:nope"), None);
    assert_eq!(
        q("due:2026-12-01 -#x").and_then(|d| d.due),
        Some(date(2026, 12, 1))
    );
}

#[test]
fn r_3_10_20_a_project_page_lists_index_md_first() {
    let (s, _) = session(&[
        ("projects/Web/a.md", "- [ ] from a\n"),
        (
            "projects/Web/index.md",
            "---\ntype: project\n---\n# Web\n- [ ] first in index\n- [ ] second in index\n",
        ),
        ("projects/Web/z/deep.md", "- [ ] deep\n"),
    ]);
    let r = s
        .query_tasks(&TaskQuery::Project { key: "web".into() })
        .unwrap();
    assert_eq!(
        titles(&r),
        ["first in index", "second in index", "from a", "deep"]
    );
    let p = &s.list_projects()[0];
    assert_eq!(
        (
            p.key.as_str(),
            p.title.as_str(),
            p.folder.as_str(),
            p.path.as_str()
        ),
        ("web", "Web", "projects/Web", "projects/Web/index.md")
    );
    assert_eq!(p.index, Some(vp("projects/Web/index.md")));
    // A folder without a marked index.md is no project (it was one in `projects/` before
    // docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md).
    let (s, _) = session(&[("projects/Bare/a.md", "- [ ] x\n")]);
    assert_eq!(s.list_projects(), []);
}

#[test]
fn r_3_10_21_rows_carry_the_rule_as_data_with_the_next_date() {
    let (s, _) = session(&[(
        "Inbox.md",
        "- [ ] a @every(monday,friday) @due(2026-11-27)\n- [ ] b @every(2w!)\n- [ ] c @every(month on 15)\n- [ ] d @every(year on 03-14)\n- [ ] e @every(bogus)\n- [ ] f\n- [ ] g @every(weekday)\n- [ ] h @every(day)\n- [ ] i @every(3m on last)\n- [ ] j @every(month on last friday)\n",
    )]);
    let rows = s
        .query_tasks(&builtin(BuiltinView::Inbox))
        .unwrap()
        .tasks
        .unwrap();
    let r: Vec<_> = rows.iter().map(|t| t.recurrence.clone()).collect();
    let a = r[0].clone().unwrap();
    assert_eq!(a.rule, "monday,friday");
    assert_eq!(
        a.repeat,
        RepeatData::Weekdays {
            days: vec!["mon".into(), "fri".into()]
        }
    );
    assert!(!a.from_completion);
    assert_eq!(a.next, Some(date(2026, 11, 30)));
    let b = r[1].clone().unwrap();
    assert_eq!(
        (b.repeat, b.from_completion, b.next),
        (
            RepeatData::Interval {
                n: 2,
                unit: "week".into()
            },
            true,
            Some(date(2026, 12, 9))
        )
    );
    assert_eq!(
        r[2].clone().unwrap().repeat,
        RepeatData::MonthOn { every: 1, day: 15 }
    );
    assert_eq!(
        r[3].clone().unwrap().repeat,
        RepeatData::YearOn { month: 3, day: 14 }
    );
    assert_eq!(r[4], None);
    assert!(rows[4].recurring);
    assert_eq!(r[5], None);
    assert_eq!(r[6].clone().unwrap().repeat, RepeatData::Weekday);
    assert_eq!(r[7].clone().unwrap().repeat, RepeatData::Day);
    // docs/proposals/recurrence-phrases.md: the month positions and every N months.
    assert_eq!(
        r[8].clone().unwrap().repeat,
        RepeatData::MonthLast { every: 3 }
    );
    assert_eq!(
        r[9].clone().unwrap().repeat,
        RepeatData::MonthWeekday {
            every: 1,
            nth: "last".into(),
            day: "fri".into()
        }
    );
    let json = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(
        json["recurrence"],
        serde_json::json!({"rule": "monday,friday", "repeat": {"kind": "weekdays", "days": ["mon", "fri"]}, "from_completion": false, "next": "2026-11-30"})
    );
    // The app's `RepeatData` (app/src/core/types.ts) reads the month rules by these names.
    let repeat = |i: usize| serde_json::to_value(&rows[i]).unwrap()["recurrence"]["repeat"].clone();
    assert_eq!(
        repeat(8),
        serde_json::json!({"kind": "month_last", "every": 3})
    );
    assert_eq!(
        repeat(9),
        serde_json::json!({"kind": "month_weekday", "every": 1, "nth": "last", "day": "fri"})
    );
    let detail = s.get_task(&at("Inbox.md", 1)).unwrap();
    assert_eq!(detail.reminders, Vec::<String>::new());
}

#[test]
fn r_3_1_56_fix_moves_single_note_projects_into_folders() {
    // R-3.1.56 (proposal §Q1(a)): the note moves with its links rewritten and keeps resolving
    // `@project` tokens by the key it had.
    let (mut s, _) = session(&[
        (
            "projects/Website.md",
            "---\ntype: project\n---\n# Website relaunch\n- [ ] in it\n",
        ),
        (
            "daily.md",
            "- [ ] see [[projects/Website]] @project(website-relaunch)\n",
        ),
    ]);
    assert_eq!(s.list_projects().len(), 0);
    let r = s.fix_project_notes(&APP).unwrap();
    assert!(r.changes.len() >= 2);
    let moved = s.read_note(&vp("projects/Website/index.md")).unwrap().text;
    assert!(moved.contains("key: website-relaunch"), "{moved}");
    let daily = s.read_note(&vp("daily.md")).unwrap().text;
    assert!(
        daily.contains("[[projects/Website/index]]")
            || daily.contains("[[projects/Website/index.md]]"),
        "{daily}"
    );
    let p = &s.list_projects()[0];
    assert_eq!((p.key.as_str(), p.open_tasks), ("website-relaunch", 2));
    // Nothing left to move.
    assert_eq!(s.fix_project_notes(&APP).unwrap().changes.len(), 0);
}

#[test]
fn r_3_1_56_and_r_3_1_87_fix_leaves_a_project_note_with_git_markers_where_it_is() {
    // Assumed 2026-12-03, not confirmed (review question vault-core-format#2): a note with git's
    // markers is left for a person, so it gets no `key:` and is not moved.
    let marked = "---\ntype: project\n---\n# Website relaunch\n<<<<<<< HEAD\n- [ ] ours\n=======\n- [ ] theirs\n>>>>>>> a1b2c3\n";
    let (mut s, fs) = session(&[("projects/Website.md", marked)]);
    assert_eq!(s.fix_project_notes(&APP).unwrap().changes.len(), 0);
    let on_disk = fs.read(&vp("projects/Website.md")).unwrap().unwrap();
    assert_eq!(on_disk, marked.as_bytes());
}

#[test]
fn r_3_1_56_and_r_3_1_87_fix_leaves_a_project_linked_from_a_marked_note_where_it_is() {
    // Assumed 2026-12-03, not confirmed (R-3.1.56): the fix never rewrites a note with git's
    // markers, so a project whose move would rewrite a link in one is left for a person.
    let project = "---\ntype: project\n---\n# Website relaunch\n- [ ] in it\n";
    let notes =
        "# Notes\n<<<<<<< HEAD\n- see [[Website]]\n=======\n- read [[Website]]\n>>>>>>> a1b2c3\n";
    let (mut s, fs) = session(&[("projects/Website.md", project), ("Notes.md", notes)]);
    assert_eq!(s.fix_project_notes(&APP).unwrap().changes.len(), 0);
    assert_eq!(
        fs.read(&vp("projects/Website.md")).unwrap().unwrap(),
        project.as_bytes()
    );
    assert_eq!(fs.read(&vp("Notes.md")).unwrap().unwrap(), notes.as_bytes());
    assert!(!fs.exists(&vp("projects/Website/index.md")).unwrap());
}

fn arb_repeat() -> impl proptest::strategy::Strategy<Value = RepeatData> {
    use proptest::prelude::*;
    const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    prop_oneof![
        Just(RepeatData::Day),
        Just(RepeatData::Weekday),
        proptest::sample::subsequence(DAYS.to_vec(), 1..=7).prop_map(|d| RepeatData::Weekdays {
            days: d.into_iter().map(str::to_owned).collect()
        }),
        (
            1u32..=9999,
            prop_oneof![Just("day"), Just("week"), Just("month"), Just("year")]
        )
            .prop_map(|(n, u)| RepeatData::Interval {
                n,
                unit: u.to_owned()
            }),
        (1u32..=9999, 1u8..=31).prop_map(|(every, day)| RepeatData::MonthOn { every, day }),
        (1u32..=9999).prop_map(|every| RepeatData::MonthLast { every }),
        (
            1u32..=9999,
            proptest::sample::select(vec!["first", "second", "third", "fourth", "last"]),
            proptest::sample::select(DAYS.to_vec())
        )
            .prop_map(|(every, nth, day)| RepeatData::MonthWeekday {
                every,
                nth: nth.to_owned(),
                day: day.to_owned()
            }),
        (1u8..=12, 1u8..=28).prop_map(|(month, day)| RepeatData::YearOn { month, day }),
    ]
}

proptest::proptest! {
    /// R-3.10.21: every rule structure gives canonical text that parses back to the same
    /// structure, so the app never writes `@every` text itself.
    #[test]
    fn r_3_10_21_repeat_structures_round_trip_through_the_rule_text(
        repeat in arb_repeat(),
        bang in proptest::bool::ANY,
    ) {
        let text = crate::session::lists::rule_text(&repeat, bang).unwrap();
        let rule: crate::recurrence::Rule = text.parse().unwrap();
        proptest::prop_assert_eq!(crate::session::lists::repeat_data(&rule.repeat), repeat);
        proptest::prop_assert_eq!(rule.from_completion, bang);
    }
}

#[test]
fn r_3_10_21_set_repeat_writes_the_canonical_rule() {
    let (mut s, _) = session(&[("Inbox.md", "# Inbox\n- [ ] Water plants @due(2026-11-27)\n")]);
    let set = |s: &mut Session, repeat: Option<RepeatData>, bang: bool| {
        s.apply_ops(
            &[Op::SetRepeat {
                task: at("Inbox.md", 2),
                repeat,
                from_completion: bang,
            }],
            &APP,
        )
    };
    let days = RepeatData::Weekdays {
        days: vec!["fri".into(), "mon".into(), "fri".into()],
    };
    set(&mut s, Some(days), false).unwrap();
    let text = s.read_note(&vp("Inbox.md")).unwrap().text;
    assert!(text.contains("@every(monday,friday)"), "{text}");
    set(
        &mut s,
        Some(RepeatData::Interval {
            n: 2,
            unit: "week".into(),
        }),
        true,
    )
    .unwrap();
    assert!(
        s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("@every(2w!)")
    );
    let op: Op = serde_json::from_value(serde_json::json!({
        "kind": "set_repeat",
        "task": {"vault": "v1", "path": "Inbox.md", "line": 2, "id": null},
        "repeat": {"kind": "month_on", "day": 15},
        "from_completion": false
    }))
    .unwrap();
    s.apply_ops(&[op], &APP).unwrap();
    assert!(
        s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("@every(month on 15)")
    );
    set(
        &mut s,
        Some(RepeatData::MonthWeekday {
            every: 3,
            nth: "last".into(),
            day: "fri".into(),
        }),
        false,
    )
    .unwrap();
    assert!(
        s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("@every(3m on last friday)")
    );
    for bad in [
        RepeatData::Interval {
            n: 0,
            unit: "day".into(),
        },
        RepeatData::Interval {
            n: 1,
            unit: "fortnight".into(),
        },
        RepeatData::Weekdays { days: vec![] },
        RepeatData::Weekdays {
            days: vec!["monday".into()],
        },
        RepeatData::MonthOn { every: 1, day: 40 },
        RepeatData::MonthOn { every: 0, day: 1 },
        RepeatData::MonthLast { every: 0 },
        RepeatData::MonthLast { every: 10_000 },
        RepeatData::MonthWeekday {
            every: 1,
            nth: "fifth".into(),
            day: "mon".into(),
        },
        RepeatData::MonthWeekday {
            every: 1,
            nth: "first".into(),
            day: "monday".into(),
        },
        RepeatData::YearOn { month: 13, day: 1 },
    ] {
        let e = set(&mut s, Some(bad.clone()), false).unwrap_err();
        assert_eq!(e.code, "invalid", "{bad:?}");
    }
    set(&mut s, None, false).unwrap();
    assert!(
        !s.read_note(&vp("Inbox.md"))
            .unwrap()
            .text
            .contains("@every")
    );
}
