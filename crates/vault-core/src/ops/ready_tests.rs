// SPDX-License-Identifier: AGPL-3.0-or-later
//! When a task is ready for an agent (R-3.3.79;
//! docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md).

use jiff::civil::{Date, date};
use jiff::{SignedDuration, Timestamp};
use proptest::prelude::*;

use super::*;
use crate::format::ParsedNote;
use crate::ops::{ClaimRefusal, ClaimRules, Claimant, NoteSet, OpError, TaskRef, decide_claim};
use crate::paths::VaultPath;
use crate::vault::ClaimMode;

fn task(line: &str) -> Task {
    let note = ParsedNote::parse(VaultPath::new("Inbox.md").unwrap(), format!("{line}\n"));
    note.tasks[0].clone()
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

fn clock(name: &str, now: &str) -> ReadyClock {
    ReadyClock {
        zone: zone(name),
        zone_name: name.to_owned(),
        now: now.parse().unwrap(),
    }
}

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

#[test]
fn r_3_3_79_a_task_without_start_or_due_is_always_ready() {
    // R-3.3.79 (owner 2026-12-07): a task with neither is ready.
    let t = task("- [ ] Write docs @every(month on 1)");
    assert_eq!(ready_at(&t, &zone("Europe/Berlin")), None);
    assert!(clock("Europe/Berlin", "1970-01-01T00:00:00Z").is_ready(&t));
}

#[test]
fn r_3_3_79_the_start_wins_over_the_due() {
    // "do not claim a task until its start date OR due date is today. If no start date is
    // set, the due date is the start date" (owner 2026-12-07).
    let z = zone("UTC");
    let both = task("- [ ] T @start(2026-12-10) @due(2026-12-20)");
    assert_eq!(
        ready_at(&both, &z),
        Some((
            ts("2026-12-10T00:00:00Z"),
            ReadyFrom::Start,
            DateValue::Date(date(2026, 12, 10))
        ))
    );
    // A start after the due is still the start.
    let late = task("- [ ] T @start(2026-12-30) @due(2026-12-20)");
    assert_eq!(ready_at(&late, &z).unwrap().0, ts("2026-12-30T00:00:00Z"));
    let due = task("- [ ] T @due(2026-12-20)");
    assert_eq!(
        ready_at(&due, &z).unwrap().1,
        ReadyFrom::Due,
        "without a start, the due is the start"
    );
    // An invalid `@start` is no start.
    let bad = task("- [ ] T @start(soon) @due(2026-12-20)");
    assert_eq!(ready_at(&bad, &z).unwrap().1, ReadyFrom::Due);
}

#[test]
fn r_3_3_79_a_date_is_ready_from_local_midnight_in_the_vault_s_zone() {
    // R-3.3.79: a date from the start of that day in the vault's timezone.
    let t = task("- [ ] Pay rent @due(2027-01-01)");
    let berlin = |now| clock("Europe/Berlin", now);
    assert!(!berlin("2026-12-31T22:59:59Z").is_ready(&t));
    assert!(berlin("2026-12-31T23:00:00Z").is_ready(&t));
    // Overdue is ready.
    assert!(berlin("2027-03-01T00:00:00Z").is_ready(&t));
    let n = berlin("2026-12-31T12:00:00Z").not_ready(&t).unwrap();
    assert_eq!(
        n,
        NotReady {
            ready_at: ts("2026-12-31T23:00:00Z"),
            local: "2027-01-01".into(),
            timezone: "Europe/Berlin".into(),
            from: ReadyFrom::Due,
        }
    );
}

#[test]
fn r_3_3_79_a_time_is_ready_from_its_instant() {
    // "This also applies to any timings" (owner 2026-12-07).
    let utc = task("- [ ] Call @start(2027-01-01T08:00Z)");
    let c = |now| clock("Europe/Berlin", now);
    assert!(!c("2027-01-01T07:59:00Z").is_ready(&utc));
    assert!(c("2027-01-01T08:00:00Z").is_ready(&utc));
    // Shown as the local time in the vault's zone.
    assert_eq!(
        c("2027-01-01T07:00:00Z").not_ready(&utc).unwrap().local,
        "2027-01-01T09:00"
    );
    let offset = task("- [ ] Call @due(2027-01-01T09:00+01:00)");
    assert_eq!(
        ready_at(&offset, &zone("UTC")).unwrap().0,
        ts("2027-01-01T08:00:00Z")
    );
    // A floating time is a local time in the vault's zone.
    let floating = task("- [ ] Call @due(2027-01-01T09:00)");
    assert_eq!(
        ready_at(&floating, &zone("Europe/Berlin")).unwrap().0,
        ts("2027-01-01T08:00:00Z")
    );
}

#[test]
fn r_3_3_79_a_day_a_clock_change_starts_late_is_ready_from_its_first_instant() {
    // São Paulo skipped from 00:00 to 01:00 on 2018-11-04: the day starts at 01:00 local.
    let z = zone("America/Sao_Paulo");
    let at = ready_instant(&DateValue::Date(date(2018, 11, 4)), &z).unwrap();
    assert_eq!(at, ts("2018-11-04T03:00:00Z"));
    assert_eq!(at.to_zoned_datetime(z).date(), date(2018, 11, 4));
}

#[test]
fn r_3_3_79_require_ready_refuses_only_an_open_task_not_ready() {
    // R-3.3.79 (assumed 2026-12-07): an agent's completion; a closed task passes (its
    // completion again only writes an Outcome, R-3.3.80). Checked by the agent's completion
    // gate since an agent completes only a task it holds
    // (docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md), so the
    // ready task is held here.
    let notes = [ParsedNote::parse(
        VaultPath::new("Inbox.md").unwrap(),
        "- [ ] Later @due(2027-01-01)\n- [x] Done @due(2027-01-01)\n- [ ] Now @due(2026-12-01) @status(In progress) @assign(agent:claude)\n"
            .to_owned(),
    )];
    let set = NoteSet::from_refs(notes.iter(), VaultPath::new("Inbox.md").unwrap());
    let gate = crate::ops::AgentCompletion {
        agent: "agent:claude".into(),
        clock: clock("UTC", "2026-12-07T12:00:00Z"),
        claim_status: Some("In progress".into()),
        statuses: vec!["In progress".into()],
        standing: std::collections::HashMap::new(),
    };
    let at = |index| TaskRef {
        path: VaultPath::new("Inbox.md").unwrap(),
        index,
    };
    assert!(matches!(
        gate.check(&set, &at(0)),
        Err(OpError::NotReady(n)) if n.local == "2027-01-01"
    ));
    assert!(gate.check(&set, &at(1)).is_ok());
    assert!(gate.check(&set, &at(2)).is_ok());
    assert!(matches!(
        gate.check(&set, &at(9)),
        Err(OpError::NoSuchTask { .. })
    ));
}

#[test]
fn r_3_3_79_the_refusal_s_shape() {
    // R-3.3.79: MCP's `claim_refused` data and the app's refusal.
    let n = clock("Europe/Berlin", "2026-12-07T00:00:00Z")
        .not_ready(&task("- [ ] T @start(2027-01-01)"))
        .unwrap();
    let json = serde_json::to_value(ClaimRefusal::NotReady(n.clone())).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "reason": "not_ready",
            "ready_at": "2026-12-31T23:00:00Z",
            "local": "2027-01-01",
            "timezone": "Europe/Berlin",
            "from": "start",
        })
    );
    let back: ClaimRefusal = serde_json::from_value(json).unwrap();
    assert_eq!(back, ClaimRefusal::NotReady(n.clone()));
    let text = ClaimRefusal::NotReady(n).to_string();
    assert!(
        text.contains("isn't ready until 2027-01-01 (Europe/Berlin, its start date)"),
        "{text}"
    );
}

#[test]
fn r_3_3_79_an_agent_s_claim_waits_a_person_s_does_not() {
    // R-3.3.79: agents only (owner 2026-12-07); people are not restricted (assumed
    // 2026-12-07, not confirmed); `force` overrides; a closed task's reason comes first.
    let t = task("- [ ] T @assign(agent:claude) @due(2027-01-01)");
    let n = clock("UTC", "2026-12-07T00:00:00Z").not_ready(&t).unwrap();
    let statuses = vec!["In progress".to_owned()];
    let rules = ClaimRules {
        claim_status: Some("In progress"),
        statuses: &statuses,
    };
    let agent = Claimant {
        by: Some("agent:claude".into()),
        instance: Some("i1".into()),
        mode: Some(ClaimMode::Assigned),
    };
    let person = Claimant {
        by: Some("sam".into()),
        instance: None,
        mode: None,
    };
    let decide = |task: &Task, who: &Claimant, force| {
        decide_claim(task, false, Some(&n), None, who, &rules, force)
    };
    assert_eq!(
        decide(&t, &agent, false),
        Err(ClaimRefusal::NotReady(n.clone()))
    );
    assert!(decide(&t, &agent, true).is_ok());
    assert!(decide(&t, &person, false).is_ok());
    let done = task("- [x] T @assign(agent:claude) @due(2027-01-01)");
    assert_eq!(decide(&done, &agent, false), Err(ClaimRefusal::Done));
    // The mode comes first: `force` never widens it.
    let others = task("- [ ] T @assign(sam) @due(2027-01-01)");
    assert_eq!(
        decide(&others, &agent, true),
        Err(ClaimRefusal::NotAssigned)
    );
}

const ZONES: [&str; 5] = [
    "UTC",
    "Europe/Berlin",
    "America/New_York",
    "America/Sao_Paulo",
    "Pacific/Kiritimati",
];

fn any_date() -> impl Strategy<Value = Date> {
    (1990i16..2100, 1i8..=12, 1i8..=28).prop_map(|(y, m, d)| date(y, m, d))
}

fn any_value() -> impl Strategy<Value = DateValue> {
    (any_date(), 0i8..24, 0i8..60, 0usize..4).prop_map(|(d, h, m, kind)| {
        let dt = d.at(h, m, 0, 0);
        match kind {
            0 => DateValue::Date(d),
            1 => DateValue::Floating(dt),
            2 => DateValue::Utc(dt),
            _ => DateValue::Fixed(dt, jiff::tz::offset(-5)),
        }
    })
}

fn any_task() -> impl Strategy<Value = Task> {
    (
        proptest::option::of(any_value()),
        proptest::option::of(any_value()),
    )
        .prop_map(|(start, due)| {
            let start = start.map_or_default(|s| format!(" @start({s})"));
            let due = due.map_or_default(|d| format!(" @due({d})"));
            task(&format!("- [ ] T{start}{due}"))
        })
}

fn any_now() -> impl Strategy<Value = Timestamp> {
    // 1989 to 2101.
    (599_616_000i64..4_133_980_800).prop_map(|s| Timestamp::from_second(s).unwrap())
}

fn clock_at(z: usize, now: Timestamp) -> ReadyClock {
    ReadyClock {
        zone: zone(ZONES[z]),
        zone_name: ZONES[z].into(),
        now,
    }
}

proptest! {
    #[test]
    fn r_3_3_79_ready_is_monotonic_in_time(
        t in any_task(),
        z in 0usize..ZONES.len(),
        a in any_now(),
        b in any_now(),
    ) {
        // Once ready, a task stays ready as time goes on.
        let (early, late) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(!clock_at(z, early).is_ready(&t) || clock_at(z, late).is_ready(&t));
        // And it is ready exactly from its instant.
        if let Some((at, _, _)) = ready_at(&t, &zone(ZONES[z])) {
            prop_assert!(clock_at(z, at).is_ready(&t));
            prop_assert!(!clock_at(z, at - SignedDuration::from_nanos(1)).is_ready(&t));
        } else {
            prop_assert!(clock_at(z, early).is_ready(&t));
        }
    }

    #[test]
    fn r_3_3_79_a_task_without_dates_is_always_ready(
        z in 0usize..ZONES.len(),
        now in any_now(),
        tail in "( #[a-z]{1,5}| @p\\(high\\)| @every\\(day\\)| @assign\\(agent:claude\\))*",
    ) {
        let t = task(&format!("- [ ] T{tail}"));
        prop_assert!(clock_at(z, now).is_ready(&t));
        prop_assert_eq!(clock_at(z, now).not_ready(&t), None);
    }

    #[test]
    fn r_3_3_79_a_date_is_ready_exactly_from_its_local_midnight(
        d in any_date(),
        z in 1usize..ZONES.len(),
    ) {
        // In zones with clock changes (São Paulo's at midnight until 2019): the instant is on
        // the day, and the one before it on an earlier day. A day the zone skipped altogether
        // (Kiritimati's 1994-12-31, when it crossed the date line) is ready from the next day
        // that exists, and the day before a skipped one is not the day before (regression: the
        // property asserted `d.yesterday()`, proptest found 1995-01-01 in Kiritimati).
        let zone = zone(ZONES[z]);
        let at = ready_instant(&DateValue::Date(d), &zone).unwrap();
        let day = at.to_zoned_datetime(zone.clone()).date();
        let before = (at - SignedDuration::from_nanos(1)).to_zoned_datetime(zone.clone()).date();
        prop_assert!(before < d && d <= day, "{before} < {d} <= {day}");
        // The next day that exists, so `d` itself whenever the zone has it.
        let exists = |x: Date| {
            x.at(12, 0, 0, 0)
                .to_zoned_datetime(zone.clone())
                .is_ok_and(|zd| zd.date() == x)
        };
        if exists(d) {
            prop_assert_eq!(day, d);
        }
        if exists(d) && exists(d.yesterday().unwrap()) {
            prop_assert_eq!(before, d.yesterday().unwrap());
        }
    }
}

#[test]
fn r_3_3_79_a_day_a_zone_skipped_is_ready_from_the_next_day() {
    // Pacific/Kiritimati went from UTC-10 to UTC+14 after 1994-12-30: 1994-12-31 never happened
    // there. A task dated that day is ready from the start of 1995-01-01; one dated 1995-01-01
    // too, and the instant before it is on 1994-12-30.
    let kiri = zone("Pacific/Kiritimati");
    let day = |s: &str| s.parse::<Date>().unwrap();
    let skipped = ready_instant(&DateValue::Date(day("1994-12-31")), &kiri).unwrap();
    let next = ready_instant(&DateValue::Date(day("1995-01-01")), &kiri).unwrap();
    assert_eq!(skipped, next);
    assert_eq!(
        next.to_zoned_datetime(kiri.clone()).date(),
        day("1995-01-01")
    );
    assert_eq!(
        (next - SignedDuration::from_nanos(1))
            .to_zoned_datetime(kiri)
            .date(),
        day("1994-12-30")
    );
}
