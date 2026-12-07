// SPDX-License-Identifier: AGPL-3.0-or-later
//! When a task is *ready* for an agent (R-3.3.79;
//! docs/decisions/2026-12-07-agents-claim-take-next-and-complete-a-task-only-from-its-sta.md):
//! from its start, `@start`, else its due, `@due` (owner 2026-12-07). A date without a time is
//! ready from the start of that day in the vault's timezone, a time from that instant ("This also
//! applies to any timings", owner 2026-12-07); a floating time (no zone) is read in the vault's
//! timezone. A task with neither is always ready, and an overdue one is ready.
//!
//! Pure: the zone and the moment are given, so the rule is the same on every device.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::OpError;
use super::set::{NoteSet, TaskRef};
use crate::model::{DateValue, Task, TaskStatus};

/// Which of a task's values it is ready from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadyFrom {
    /// Its `@start`.
    Start,
    /// Its `@due` (it has no valid `@start`).
    Due,
}

impl ReadyFrom {
    /// The token's name, as the guide and refusals say it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Due => "due",
        }
    }
}

/// A task that is not ready yet, as a refusal reports it (R-3.3.79): `ready_at` the instant
/// (RFC 3339 in UTC), `local` the value it is ready from as shown in `timezone` (a date stays a
/// date, `2027-01-01`; a time is the local date and time, `2027-01-01T09:00`), and `from`
/// which value that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotReady {
    /// The instant it is ready from.
    pub ready_at: Timestamp,
    /// The value as shown in `timezone`.
    pub local: String,
    /// The zone `local` is in: the vault's.
    pub timezone: String,
    /// The value it is ready from.
    pub from: ReadyFrom,
}

/// The instant `value` makes a task ready from, in `zone`: a date from the start of that day,
/// a floating time as a local time in `zone`, an instant as itself. `None` when the instant
/// cannot be represented (the task is then treated as ready).
#[must_use]
pub fn ready_instant(value: &DateValue, zone: &TimeZone) -> Option<Timestamp> {
    match value {
        // Local midnight, or the first instant of the day where a clock change skips midnight.
        DateValue::Date(d) => d
            .to_zoned_datetime(zone.clone())
            .and_then(|z| z.start_of_day())
            .ok()
            .map(|z| z.timestamp()),
        DateValue::Floating(dt) => zone.to_zoned_datetime(*dt).ok().map(|z| z.timestamp()),
        DateValue::Utc(_) | DateValue::Fixed(..) => value.instant(),
    }
}

/// When `task` becomes ready (R-3.3.79): the instant its `@start`, else its `@due`, names in
/// `zone` ([`ready_instant`]), with which value it is and the value; `None` when it has neither
/// (or the instant cannot be represented): always ready.
#[must_use]
pub fn ready_at(task: &Task, zone: &TimeZone) -> Option<(Timestamp, ReadyFrom, DateValue)> {
    let (from, value) = match (task.start(), task.due()) {
        (Some(start), _) => (ReadyFrom::Start, start),
        (None, Some(due)) => (ReadyFrom::Due, due),
        (None, None) => return None,
    };
    Some((ready_instant(&value, zone)?, from, value))
}

/// The vault's zone and the moment a readiness is judged at, taken once so a check inside a
/// write's retries is pure.
#[derive(Debug, Clone)]
pub struct ReadyClock {
    /// The vault's timezone.
    pub zone: TimeZone,
    /// Its name, as refusals give it.
    pub zone_name: String,
    /// Now.
    pub now: Timestamp,
}

impl ReadyClock {
    /// Whether `task` is ready now: it has no start or due, or that moment has come.
    #[must_use]
    pub fn is_ready(&self, task: &Task) -> bool {
        self.not_ready(task).is_none()
    }

    /// Why `task` is not ready now, or `None` when it is.
    #[must_use]
    pub fn not_ready(&self, task: &Task) -> Option<NotReady> {
        let (at, from, value) = ready_at(task, &self.zone)?;
        (at > self.now).then(|| NotReady {
            ready_at: at,
            local: value.shown_in(&self.zone).to_string(),
            timezone: self.zone_name.clone(),
            from,
        })
    }
}

/// Refuses an agent's completion of the task at `r` while it is open and not ready
/// ([`ReadyClock::not_ready`]; R-3.3.79, assumed 2026-12-07, not confirmed): the loop breaker for
/// an agent that completes a repeating task's next occurrence without claiming it. A task
/// already done or cancelled passes (completing it again only writes an Outcome, R-3.3.80).
///
/// # Errors
/// [`OpError::NotReady`]; a missing task.
pub fn require_ready(set: &NoteSet<'_>, r: &TaskRef, clock: &ReadyClock) -> Result<(), OpError> {
    let (_, task) = set.task(r)?;
    match clock.not_ready(task) {
        Some(n) if task.status == TaskStatus::Open => Err(OpError::NotReady(Box::new(n))),
        _ => Ok(()),
    }
}

impl std::fmt::Display for NotReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the task isn't ready until {} ({}, its {} date): an agent claims and completes a task only from its start date, else its due date (force overrides this)",
            self.local,
            self.timezone,
            self.from.as_str()
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
#[path = "ready_tests.rs"]
mod tests;
