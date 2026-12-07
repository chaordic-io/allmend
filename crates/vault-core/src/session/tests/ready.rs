// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agents take a task only once it is ready (R-3.3.79;
//! docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md): from
//! its start, else its due, in the vault's timezone, so a repeating task's next occurrence waits
//! for its day.

use std::sync::Mutex;

use super::claims::{addr, task};
use super::*;
use crate::model::Task;
use crate::ops::{ClaimRefusal, Claimant, NotReady, ReadyFrom};
use crate::session::ClaimResult;
use crate::vault::ClaimMode;

const BERLIN: &str = "Europe/Berlin";

/// The owner's example: "a task marked '1st day of the month, every month'" (2026-12-07).
const RENT: &str = "# Inbox\n- [ ] Pay rent @due(2026-12-01) @every(month on 1) @assign(agent:claude) @id(t-rent)\n";

fn claude() -> Claimant {
    Claimant {
        by: Some("agent:claude".into()),
        instance: Some("i1".into()),
        mode: Some(ClaimMode::Assigned),
    }
}

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

/// A session over a Berlin vault holding `inbox`, its clock the moment `at` holds.
fn berlin_session(inbox: &str, at: &Arc<Mutex<Timestamp>>) -> Session {
    let fs = Arc::new(MemoryFs::new());
    let clock = Arc::clone(at);
    let mut s = Session::init("v1", fs, VaultConfig::new("Personal", BERLIN), &APP, env())
        .unwrap()
        .with_now(Box::new(move || {
            clock
                .lock()
                .unwrap()
                .to_zoned_datetime(jiff::tz::TimeZone::get(BERLIN).unwrap())
        }));
    s.apply_ops(
        &[Op::WriteNote {
            vault: "v1".into(),
            path: vp("Inbox.md"),
            expected: s.read_note(&vp("Inbox.md")).ok().map(|d| d.hash),
            text: inbox.into(),
        }],
        &APP,
    )
    .unwrap();
    s
}

/// The open instance that follows `prev` (`@prev(prev)`).
fn next_of(s: &Session, prev: &str) -> String {
    s.note(&vp("Inbox.md"))
        .unwrap()
        .tasks
        .iter()
        .find(|t| {
            t.tokens_with("prev")
                .any(|k| k.value.as_deref() == Some(prev))
        })
        .and_then(Task::id)
        .unwrap()
        .to_string()
}

fn complete(s: &mut Session, id: &str) {
    let op = Op::Complete {
        task: addr(s, id),
        outcome: None,
        option: None,
    };
    s.apply_ops(&[op], &Actor::Agent("claude".into())).unwrap();
}

fn next_id(s: &Session) -> Option<String> {
    let r = s.next_task("agent:claude", &claude())?;
    s.note(&r.path).unwrap().tasks[r.index]
        .id()
        .map(|i| i.to_string())
}

#[test]
fn r_3_3_79_a_monthly_task_s_next_occurrence_waits_for_its_day() {
    // "if I have a task marked '1st day of the month, every month', I don't want it to start an
    // infinite loop of taking each subsequent next instance of the task" (owner 2026-12-07).
    let now = Arc::new(Mutex::new(ts("2026-12-01T08:00:00Z")));
    let mut s = berlin_session(RENT, &now);
    assert_eq!(next_id(&s).as_deref(), Some("t-rent"));
    let r = s
        .claim(
            &task(&s, "t-rent"),
            &claude(),
            false,
            &Actor::Agent("claude".into()),
        )
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
    complete(&mut s, "t-rent");
    let next = next_of(&s, "t-rent");
    // The next occurrence, due 2027-01-01, is not offered and can't be claimed until its day
    // starts in Berlin (2026-12-31T23:00Z).
    assert_eq!(next_id(&s), None);
    let refused = ClaimRefusal::NotReady(NotReady {
        ready_at: ts("2026-12-31T23:00:00Z"),
        local: "2027-01-01".into(),
        timezone: BERLIN.into(),
        from: ReadyFrom::Due,
    });
    let claim = |s: &mut Session, force| {
        s.claim(
            &task(s, &next),
            &claude(),
            force,
            &Actor::Agent("claude".into()),
        )
        .unwrap()
    };
    assert_eq!(claim(&mut s, false), ClaimResult::Refused(refused.clone()));
    *now.lock().unwrap() = ts("2026-12-31T22:59:00Z");
    assert_eq!(next_id(&s), None);
    assert_eq!(claim(&mut s, false), ClaimResult::Refused(refused));
    // Its day: offered and claimed.
    *now.lock().unwrap() = ts("2026-12-31T23:00:00Z");
    assert_eq!(next_id(&s), Some(next.clone()));
    assert!(matches!(claim(&mut s, false), ClaimResult::Claimed { .. }));
}

#[test]
fn r_3_3_79_force_or_a_person_takes_a_task_before_it_is_ready() {
    // R-3.3.79: `force` overrides, as for other refusals; people are not restricted (assumed
    // 2026-12-07, not confirmed).
    let now = Arc::new(Mutex::new(ts("2026-11-25T10:00:00Z")));
    let inbox = "# Inbox\n- [ ] Later @start(2026-12-01) @due(2026-12-24) @assign(agent:claude) @id(t-late)\n- [ ] Sam's later @start(2026-12-01) @assign(sam) @id(t-sams)\n";
    let mut s = berlin_session(inbox, &now);
    let r = s
        .claim(
            &task(&s, "t-late"),
            &claude(),
            false,
            &Actor::Agent("claude".into()),
        )
        .unwrap();
    assert!(
        matches!(&r, ClaimResult::Refused(ClaimRefusal::NotReady(n)) if n.from == ReadyFrom::Start && n.local == "2026-12-01"),
        "{r:?}"
    );
    let r = s
        .claim(
            &task(&s, "t-late"),
            &claude(),
            true,
            &Actor::Agent("claude".into()),
        )
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
    let sam = Claimant {
        by: Some("sam".into()),
        instance: None,
        mode: None,
    };
    assert_eq!(s.next_task("sam", &sam).map(|r| r.index), Some(1));
    let r = s
        .claim(&task(&s, "t-sams"), &sam, false, &Actor::Cli)
        .unwrap();
    assert!(matches!(r, ClaimResult::Claimed { .. }), "{r:?}");
}

#[test]
fn r_3_3_79_a_task_with_a_time_is_ready_from_that_time() {
    // "This also applies to any timings" (owner 2026-12-07): from the instant, not the day.
    let now = Arc::new(Mutex::new(ts("2026-12-07T09:00:00Z")));
    let inbox = "# Inbox\n- [ ] Call @due(2026-12-07T14:00Z) @assign(agent:claude) @id(t-call)\n";
    let s = berlin_session(inbox, &now);
    assert_eq!(next_id(&s), None);
    *now.lock().unwrap() = ts("2026-12-07T14:00:00Z");
    assert_eq!(next_id(&s).as_deref(), Some("t-call"));
}

#[test]
fn r_3_3_79_an_unknown_vault_zone_judges_in_the_session_s() {
    // R-3.3.79: the vault's `timezone` decides; one that can't be read falls back to the
    // session's zone, named in refusals.
    let s = Session::init(
        "v1",
        Arc::new(MemoryFs::new()),
        VaultConfig::new("Personal", "Nowhere/Unknown"),
        &APP,
        env(),
    )
    .unwrap()
    .with_now(now_in("Europe/Paris"));
    let clock = s.ready_clock();
    assert_eq!(clock.zone_name, "Europe/Paris");
    assert_eq!(clock.now, ts("2026-11-25T09:00:00Z"));
    let at = Arc::new(Mutex::new(ts("2026-11-25T09:00:00Z")));
    assert_eq!(berlin_session("# Inbox\n", &at).vault_zone().1, BERLIN);
}

#[test]
fn r_3_3_79_an_unknown_vault_zone_and_a_nameless_session_zone_judge_in_utc() {
    // A session zone without an IANA name (a fixed offset) is not named "UTC" while times are
    // judged in it: the clock falls back to UTC itself, so `ready_at`, `local` and `timezone`
    // agree (R-3.3.79, as R-3.3.45's `local` and `timezone`).
    let offset = jiff::tz::TimeZone::fixed(jiff::tz::offset(1));
    let at = ts("2026-12-31T12:00:00Z");
    let s = Session::init(
        "v1",
        Arc::new(MemoryFs::new()),
        VaultConfig::new("Personal", "Nowhere/Unknown"),
        &APP,
        env(),
    )
    .unwrap()
    .with_now(Box::new(move || at.to_zoned_datetime(offset.clone())));
    let (zone, name) = s.vault_zone();
    assert_eq!((zone, name.as_str()), (jiff::tz::TimeZone::UTC, "UTC"));
    let note = crate::format::ParsedNote::parse(
        vp("Inbox.md"),
        "# Inbox\n- [ ] New year @due(2027-01-01) @assign(agent:claude) @id(t-ny)\n".to_owned(),
    );
    let task: &Task = &note.tasks[0];
    let not_ready = s.ready_clock().not_ready(task).unwrap();
    assert_eq!(not_ready.timezone, "UTC");
    assert_eq!(not_ready.local, "2027-01-01");
    assert_eq!(not_ready.ready_at, ts("2027-01-01T00:00:00Z"));
}
