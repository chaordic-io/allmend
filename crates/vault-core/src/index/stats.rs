// SPDX-License-Identifier: AGPL-3.0-or-later
//! Task counters (R-3.2.38; docs/proposals/insights.md §3.1, §3.4): how many of the vault's tasks
//! are open, done and cancelled, the open ones by due date and the done ones by `@done` date,
//! kept as each file's facts come and go (as the other derived tables, R-3.2.19), so a stats
//! panel answers without walking every task.
//!
//! The day a value falls on depends on the viewer's zone (R-3.2.5), so each value is filed under
//! a key within a day of every viewer's day: a date or a floating time under its written date, an
//! instant under its UTC date (a written offset can be up to ±23:59, but a viewer's zone is within
//! ±14 hours of UTC). A lookup reads the keys a day either side of its range and places each value
//! on the viewer's day.

use std::collections::{BTreeMap, HashMap};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::Index;
use super::record::TaskRecord;
use crate::model::{DateValue, TaskStatus};

/// Values by their [`key`].
type ByDate = BTreeMap<Date, HashMap<DateValue, u32>>;

/// The counters, over the tasks of the vault (a template's or a procedure's count for nothing,
/// R-3.1.75, R-3.1.77).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TaskCounters {
    open: u32,
    done: u32,
    cancelled: u32,
    /// Open tasks by `@due`.
    due_open: ByDate,
    /// Done tasks by `@done`.
    done_on: ByDate,
}

/// The date `value` is filed under: an instant's UTC date, otherwise the date as written.
fn key(value: &DateValue) -> Date {
    value.local_date(&TimeZone::UTC)
}

fn put(map: &mut ByDate, value: DateValue, add: bool) {
    let date = key(&value);
    let day = map.entry(date).or_default();
    let n = day.entry(value).or_insert(0);
    *n = if add {
        n.saturating_add(1)
    } else {
        n.saturating_sub(1)
    };
    if *n == 0 {
        day.remove(&value);
    }
    if day.is_empty() {
        map.remove(&date);
    }
}

fn step(n: &mut u32, add: bool) {
    *n = if add {
        n.saturating_add(1)
    } else {
        n.saturating_sub(1)
    };
}

impl TaskCounters {
    /// Counts (`add`) or uncounts one task.
    pub fn apply(&mut self, t: &TaskRecord, add: bool) {
        match t.status {
            TaskStatus::Open => {
                step(&mut self.open, add);
                if let Some(due) = t.due {
                    put(&mut self.due_open, due, add);
                }
            }
            TaskStatus::Done => {
                step(&mut self.done, add);
                if let Some(done) = t.done {
                    put(&mut self.done_on, done, add);
                }
            }
            TaskStatus::Cancelled => step(&mut self.cancelled, add),
        }
    }
}

/// The vault's tasks by status (R-3.2.38).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskTotals {
    /// Open tasks.
    pub open: u32,
    /// Done tasks.
    pub done: u32,
    /// Cancelled tasks.
    pub cancelled: u32,
    /// Open tasks due before today in the viewer's zone (R-3.2.5).
    pub overdue: u32,
}

/// The values in `map` whose day in `zone` is within `from..=to`, with their counts.
fn in_days(
    map: &ByDate,
    from: Date,
    to: Date,
    zone: &TimeZone,
) -> impl Iterator<Item = (Date, u32)> {
    // A viewer's day is within a day of a value's key (see [`key`]).
    let lo = from.yesterday().unwrap_or(from);
    let hi = to.tomorrow().unwrap_or(to);
    map.range(lo..=hi)
        .flat_map(|(_, values)| values.iter())
        .map(move |(v, n)| (v.local_date(zone), *n))
        .filter(move |(d, _)| (from..=to).contains(d))
}

impl Index {
    /// The vault's tasks by status, and the open ones overdue on `today` in `zone` (R-3.2.38).
    #[must_use]
    pub fn task_totals(&self, today: Date, zone: &TimeZone) -> TaskTotals {
        let c = &self.derived.counters;
        let overdue = today.yesterday().map_or(0, |last| {
            in_days(&c.due_open, Date::MIN, last, zone)
                .map(|(_, n)| n)
                .fold(0, u32::saturating_add)
        });
        TaskTotals {
            open: c.open,
            done: c.done,
            cancelled: c.cancelled,
            overdue,
        }
    }

    /// How many tasks were done on each day from `from` to `to` in `zone`, by their `@done`
    /// (R-3.2.38): every day of the range, in order, a day with none as 0. A done task without
    /// `@done` is on no day.
    #[must_use]
    pub fn done_per_day(&self, from: Date, to: Date, zone: &TimeZone) -> Vec<(Date, u32)> {
        let mut days: BTreeMap<Date, u32> = BTreeMap::new();
        let mut d = from;
        while d <= to {
            days.insert(d, 0);
            match d.tomorrow() {
                Ok(next) => d = next,
                Err(_) => break,
            }
        }
        for (day, n) in in_days(&self.derived.counters.done_on, from, to, zone) {
            if let Some(slot) = days.get_mut(&day) {
                *slot = slot.saturating_add(n);
            }
        }
        days.into_iter().collect()
    }
}
