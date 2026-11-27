//! Task times stored in UTC and read in the viewer's zone (R-3.1.62, R-3.2.5, R-3.6.14,
//! docs/decisions/2026-11-27-task-times-are-stored-in-utc-and-shown-in-the-viewer-s-zone.md).

use jiff::civil::DateTime;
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
            defaults: None,
        },
        &APP,
    )
    .unwrap();
}

fn rows(s: &Session, query: &str) -> Vec<TaskRow> {
    s.query_tasks(&TaskQuery::Query { text: query.into() })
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
