// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task times stored in UTC and read in the viewer's zone (R-3.1.62, R-3.2.5, R-3.6.14,
//! docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

use super::*;
use crate::ops::FieldChange;

/// The viewer's clock standing at `at`, local time in `zone`.
fn clock(at: DateTime, zone: &'static str) -> Now {
    Box::new(move || at.to_zoned_datetime(TimeZone::get(zone).unwrap()).unwrap())
}

fn in_zone(files: &[(&str, &str)], at: DateTime, zone: &'static str) -> Session {
    session(files).0.with_now(clock(at, zone))
}

fn inbox(s: &Session) -> String {
    s.read_note(&vp("Inbox.md")).unwrap().text
}

fn capture(s: &mut Session, text: &str) {
    s.capture(
        &CaptureRequest {
            vault: "v1".into(),
            text: text.into(),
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
}

fn rows(s: &Session, query: &str) -> Vec<TaskRow> {
    s.query_tasks(&TaskQuery::Query {
        limit: None,
        text: query.into(),
    })
    .unwrap()
    .tasks
    .unwrap()
}

#[test]
fn r_3_1_62_create_task_stores_the_local_time_in_utc() {
    // Regression: `Op::CreateTask` stores the times it is given as capture and MCP's
    // create_task do: local in the caller's zone, written in UTC; a date stays a date.
    let mut s = in_zone(
        &[],
        DateTime::constant(2026, 11, 25, 10, 0, 0, 0),
        "Europe/Berlin",
    );
    s.apply_ops(
        &[Op::CreateTask {
            task: crate::ops::NewTask {
                title: "Call Ann".into(),
                tokens: vec![
                    ("due".into(), Some("2026-11-28T15:00".into())),
                    ("remind".into(), Some("2026-11-28T13:00+00:00".into())),
                    ("start".into(), Some("2026-11-27".into())),
                ],
            },
            target: crate::ops::Target::Inbox,
        }],
        &APP,
    )
    .unwrap();
    let text = inbox(&s);
    assert!(text.contains("@due(2026-11-28T14:00Z)"), "{text}");
    assert!(text.contains("@remind(2026-11-28T13:00Z)"), "{text}");
    assert!(text.contains("@start(2026-11-27)"), "{text}");
}

#[test]
fn r_3_1_62_capture_stores_the_local_time_in_utc() {
    // Berlin is UTC+1 in winter and UTC+2 in summer.
    let mut winter = in_zone(
        &[],
        DateTime::constant(2026, 11, 25, 10, 0, 0, 0),
        "Europe/Berlin",
    );
    capture(&mut winter, "Call Ann tomorrow 1pm");
    assert!(
        inbox(&winter).contains("@due(2026-11-26T12:00Z)"),
        "{}",
        inbox(&winter)
    );
    let mut summer = in_zone(
        &[],
        DateTime::constant(2026, 7, 14, 10, 0, 0, 0),
        "Europe/Berlin",
    );
    capture(&mut summer, "Call Ann tomorrow 1pm");
    assert!(
        inbox(&summer).contains("@due(2026-07-15T11:00Z)"),
        "{}",
        inbox(&summer)
    );
    // A date stays a date; a typed `@remind` time is the viewer's local one too.
    capture(
        &mut summer,
        "Pay rent @due(2026-08-01) @remind(2026-07-31T09:00)",
    );
    let text = inbox(&summer);
    assert!(
        text.contains("@due(2026-08-01) @remind(2026-07-31T07:00Z)"),
        "{text}"
    );
}

#[test]
fn r_3_1_62_a_floating_time_stays_as_written_and_shows_as_written() {
    let file = "# Inbox\n\n- [ ] Floating @due(2026-11-28T15:00) @id(t-a1)\n- [ ] Utc @due(2026-11-28T23:30Z) @id(t-a2)\n";
    let paris = in_zone(
        &[("Inbox.md", file)],
        DateTime::constant(2026, 11, 25, 10, 0, 0, 0),
        "Europe/Paris",
    );
    let r = rows(&paris, "is:open");
    assert_eq!(r[0].due, Some(date(2026, 11, 28)));
    assert_eq!(r[0].due_time.as_deref(), Some("15:00"));
    assert_eq!(r[0].due_value.unwrap().to_string(), "2026-11-28T15:00");
    // 23:30Z is half past midnight the next day in Paris.
    assert_eq!(r[1].due, Some(date(2026, 11, 29)));
    assert_eq!(r[1].due_time.as_deref(), Some("00:30"));
    assert_eq!(r[1].due_value.unwrap().to_string(), "2026-11-28T23:30Z");
    // Reading never rewrites the file.
    assert_eq!(inbox(&paris), file);
}

#[test]
fn r_3_2_5_due_today_follows_the_viewers_day() {
    // A task due 23:30Z on the 25th is today in New York and tomorrow in Berlin.
    let file = "# Inbox\n\n- [ ] Late @due(2026-11-25T23:30Z) @id(t-a1)\n";
    let at = DateTime::constant(2026, 11, 25, 12, 0, 0, 0);
    let ny = in_zone(&[("Inbox.md", file)], at, "America/New_York");
    let berlin = in_zone(&[("Inbox.md", file)], at, "Europe/Berlin");
    assert_eq!(rows(&ny, "due:today").len(), 1);
    assert_eq!(rows(&berlin, "due:today").len(), 0);
    assert_eq!(rows(&berlin, "due:tomorrow").len(), 1);
    // The Upcoming day groups use the same day.
    let upcoming = berlin
        .query_tasks(&TaskQuery::Builtin {
            view: BuiltinView::Upcoming,
        })
        .unwrap();
    let late = upcoming.tasks.unwrap();
    assert_eq!(late[0].due, Some(date(2026, 11, 26)));
}

#[test]
fn r_3_6_14_a_reschedule_keeps_the_local_time_across_dst() {
    // 09:00 in Berlin on Friday 27 March (CET) moved to Monday 30 March (CEST) stays 09:00.
    let file = "# Inbox\n\n- [ ] Standup @due(2026-03-27T08:00Z) @id(t-a1)\n- [ ] Floating @due(2026-03-27T09:00) @id(t-a2)\n";
    let mut s = in_zone(
        &[("Inbox.md", file)],
        DateTime::constant(2026, 3, 26, 10, 0, 0, 0),
        "Europe/Berlin",
    );
    s.apply_ops(
        &[
            Op::SetDue {
                task: at("Inbox.md", 3),
                due: Some(date(2026, 3, 30)),
            },
            Op::SetDue {
                task: at("Inbox.md", 4),
                due: Some(date(2026, 3, 30)),
            },
        ],
        &APP,
    )
    .unwrap();
    let text = inbox(&s);
    assert!(text.contains("Standup @due(2026-03-30T07:00Z)"), "{text}");
    // A floating time keeps its time as written.
    assert!(text.contains("Floating @due(2026-03-30T09:00)"), "{text}");
    // Setting the time stores the viewer's local time in UTC.
    s.apply_ops(
        &[Op::SetDueTime {
            task: at("Inbox.md", 3),
            time: Some("10:15".into()),
        }],
        &APP,
    )
    .unwrap();
    assert!(
        inbox(&s).contains("Standup @due(2026-03-30T08:15Z)"),
        "{}",
        inbox(&s)
    );
}

#[test]
fn r_3_1_47_a_weekly_time_completed_across_dst_keeps_its_local_time() {
    // A weekly Monday 09:00 (CET) task completed in Berlin after the change to summer time.
    let file = "# Inbox\n\n- [ ] Standup @due(2026-03-23T08:00Z) @remind(2026-03-23T07:45Z) @every(1w) @id(t-aaaa)\n";
    let mut s = in_zone(
        &[("Inbox.md", file)],
        DateTime::constant(2026, 3, 29, 10, 0, 0, 0),
        "Europe/Berlin",
    );
    let r = s
        .apply_ops(
            &[Op::Complete {
                task: at("Inbox.md", 3),
                outcome: None,
                option: None,
            }],
            &APP,
        )
        .unwrap();
    let text = inbox(&s);
    assert!(
        text.contains(
            "- [ ] Standup @due(2026-03-30T07:00Z) @remind(2026-03-30T06:45Z) @every(1w)"
        ),
        "{text}"
    );
    let next = r.next.unwrap();
    assert_eq!(next.due_time.as_deref(), Some("09:00"));
    // The row's next-instance date is the viewer's day.
    assert_eq!(next.recurrence.unwrap().next, Some(date(2026, 4, 6)));
}

#[test]
fn r_3_1_62_update_task_stores_new_local_times_and_keeps_given_back_ones() {
    let file = "# Inbox\n\n- [ ] Pay @remind(2026-11-27T09:00) @id(t-a1)\n";
    let mut s = in_zone(
        &[("Inbox.md", file)],
        DateTime::constant(2026, 11, 25, 10, 0, 0, 0),
        "Asia/Kolkata",
    );
    // What the detail panel sends to add a reminder: the old one again, then a new one.
    s.apply_ops(
        &[Op::UpdateTask {
            task: at("Inbox.md", 3),
            changes: vec![
                FieldChange::Remove {
                    key: "remind".into(),
                },
                FieldChange::Add {
                    key: "remind".into(),
                    value: Some("2026-11-27T09:00".into()),
                },
                FieldChange::Add {
                    key: "remind".into(),
                    value: Some("2026-11-28T09:00".into()),
                },
                FieldChange::Set {
                    key: "start".into(),
                    value: Some("2026-11-26T08:00+00:00".into()),
                },
            ],
        }],
        &APP,
    )
    .unwrap();
    let text = inbox(&s);
    assert!(
        text.contains(
            "Pay @start(2026-11-26T08:00Z) @remind(2026-11-27T09:00) @remind(2026-11-28T03:30Z)"
        ),
        "{text}"
    );
}

#[test]
fn r_3_1_46_completing_and_cancelling_stamp_the_instant_in_utc_shown_in_local_time() {
    // R-3.1.46, R-3.1.62: completed at 17:52 in Berlin (16:52Z): written in UTC, read back as
    // the viewer's day and clock; reopening removes it; a date-only value stays valid.
    let file = "# Inbox\n\n- [ ] Pay @id(t-a1)\n- [ ] Call @id(t-b2)\n- [x] Old @done(2026-11-20) @id(t-c3)\n";
    let mut s = in_zone(
        &[("Inbox.md", file)],
        DateTime::constant(2026, 11, 27, 17, 52, 41, 0),
        "Europe/Berlin",
    );
    s.apply_ops(
        &[Op::Complete {
            task: at("Inbox.md", 3),
            outcome: None,
            option: None,
        }],
        &APP,
    )
    .unwrap();
    s.apply_ops(
        &[Op::Cancel {
            task: at("Inbox.md", 4),
        }],
        &APP,
    )
    .unwrap();
    let text = inbox(&s);
    assert!(
        text.contains("- [x] Pay @done(2026-11-27T16:52Z) @id(t-a1)\n"),
        "{text}"
    );
    assert!(
        text.contains("- [-] Call @cancelled(2026-11-27T16:52Z) @id(t-b2)\n"),
        "{text}"
    );
    let done = rows(&s, "is:done\nsort: completed");
    let shown: Vec<_> = done
        .iter()
        .map(|r| (r.title.as_str(), r.done, r.done_time.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Pay", Some(date(2026, 11, 27)), Some("17:52")),
            ("Old", Some(date(2026, 11, 20)), None),
        ]
    );
    let cancelled = rows(&s, "is:cancelled");
    assert_eq!(cancelled[0].cancelled_time.as_deref(), Some("17:52"));
    s.apply_ops(
        &[Op::Reopen {
            task: at("Inbox.md", 3),
        }],
        &APP,
    )
    .unwrap();
    assert!(inbox(&s).contains("- [ ] Pay @id(t-a1)\n"));
}

#[test]
fn r_3_2_25_done_lists_order_by_the_instant_newest_first_grouped_by_the_local_day() {
    // 23:30Z on the 26th is the 27th in Berlin: it heads that day, after nothing later that
    // day; a date-only completion on the 27th comes after the day's timed ones (R-3.4.5).
    let file = "# Inbox\n\n- [x] A @done(2026-11-27T08:00Z) @id(t-a1)\n- [x] B @done(2026-11-27) @id(t-b2)\n- [x] C @done(2026-11-26T23:30Z) @id(t-c3)\n- [x] D @done(2026-11-27T10:15Z) @id(t-d4)\n- [x] E @done(2026-11-26T12:00Z) @id(t-e5)\n";
    let s = in_zone(
        &[("Inbox.md", file)],
        DateTime::constant(2026, 11, 28, 9, 0, 0, 0),
        "Europe/Berlin",
    );
    let ordered = |q: &str| {
        rows(&s, q)
            .iter()
            .map(|r| r.title.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ordered("is:done\nsort: completed"),
        ["D", "A", "C", "B", "E"]
    );
    let grouped = rows(&s, "is:done\ngroup: done\nsort: completed");
    let days: Vec<_> = grouped.iter().map(|r| (r.title.as_str(), r.done)).collect();
    assert_eq!(
        days,
        [
            ("D", Some(date(2026, 11, 27))),
            ("A", Some(date(2026, 11, 27))),
            ("C", Some(date(2026, 11, 27))),
            ("B", Some(date(2026, 11, 27))),
            ("E", Some(date(2026, 11, 26))),
        ]
    );
}

#[test]
fn r_3_1_46_a_completion_is_stamped_in_utc_to_the_minute() {
    // R-3.1.46, R-3.1.62: 23:30:45 in Berlin on 25 November is 22:30 UTC that day; a moment
    // outside the four-digit years falls back to the local date.
    let at = DateTime::constant(2026, 11, 25, 23, 30, 45, 0);
    let s = in_zone(&[], at, "Europe/Berlin");
    assert_eq!(s.completion_stamp().to_string(), "2026-11-25T22:30Z");
    let early = DateTime::constant(-1, 6, 1, 10, 0, 0, 0);
    let s = in_zone(&[], early, "UTC");
    let stamp = s.completion_stamp();
    assert!(
        matches!(stamp, crate::model::DateValue::Date(d) if d == early.date()),
        "{stamp:?}"
    );
}

/// R-3.7.8, R-3.7.5: a repeat's time typed with no date joins the list's day in the viewer's
/// zone, then is stored in UTC: in Sydney (UTC+11), "Stand-up daily 9am" added in Saturday 28
/// November's list is due Saturday at 09:00 there, Friday 22:00 in UTC. On Today's list, after
/// 09:00, it is due tomorrow at 09:00, not overdue as it is added.
#[test]
fn r_3_7_8_a_repeats_time_joins_the_lists_day_in_the_viewers_zone() {
    let at = jiff::civil::date(2026, 11, 25).at(10, 0, 0, 0);
    let list = |day: Date| {
        Some(TaskDefaults {
            due: Some(day),
            ..TaskDefaults::default()
        })
    };
    for (defaults, stored) in [
        (list(date(2026, 11, 28)), "@due(2026-11-27T22:00Z)"),
        (list(date(2026, 11, 25)), "@due(2026-11-25T22:00Z)"),
    ] {
        let mut s = in_zone(&[], at, "Australia/Sydney");
        s.capture(&capture_request("Stand-up daily 9am", defaults), &APP)
            .unwrap();
        let text = inbox(&s);
        assert!(text.contains(stored), "{stored}: {text}");
    }
}
