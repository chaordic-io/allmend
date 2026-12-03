// SPDX-License-Identifier: AGPL-3.0-or-later
//! An agent's activity by local day (R-3.10.37): what the Agents page's day and week sentences,
//! its bars and its live notices count (R-3.6.91, R-3.6.93, R-3.6.94).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};

use super::Session;
use super::api::{ActivityCounts, AgentActivity, DayActivity};
use super::error::ApiError;
use crate::history::{Actor, ChangeFilter, EventKind};
use crate::model::fold::fold;

/// How many local days `agent_activity` gives, today included.
pub const ACTIVITY_DAYS: i8 = 7;

/// One agent's tallies while the records are read.
#[derive(Default)]
struct Tally {
    /// Its name as its newest change spells it, and that change's time.
    name: (Timestamp, String),
    /// Per local day: completed, created, the notes touched, the blockers that ask.
    days: BTreeMap<Date, (usize, usize, BTreeSet<String>, BTreeSet<String>)>,
}

impl Session {
    /// Each agent's activity over the 7 local days ending today and since the start of this
    /// week (R-3.10.37), from the activity cache; agents with no change in that time are left
    /// out, the rest in name order.
    ///
    /// # Errors
    /// Storage errors reading history.
    pub fn agent_activity(&self) -> Result<Vec<AgentActivity>, ApiError> {
        let now = self.now_zoned();
        let zone = now.time_zone().clone();
        let today = now.date();
        let first = today
            .checked_sub((i32::from(ACTIVITY_DAYS) - 1).days())
            .unwrap_or(today);
        let week_start = self.vault.config().week_start;
        // This week's first day: the latest `week_start` on or before today.
        let back = today.weekday().since(week_start);
        // At most 6 days back, so the week always falls within the 7 days from `first`.
        let week = today.checked_sub(i32::from(back).days()).unwrap_or(today);
        let since = first
            .to_datetime(jiff::civil::Time::midnight())
            .to_zoned_datetime(zone.clone())
            .map_or(Timestamp::MIN, |z| z.timestamp());
        let history = self.vault.history();
        let records: Vec<_> = history
            .list(&ChangeFilter {
                since: Some(since),
                ..ChangeFilter::default()
            })?
            .into_iter()
            .filter(|r| matches!(r.actor, Actor::Agent(_)))
            .collect();
        let events = history.activity(&records);
        let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
        for (record, events) in records.iter().zip(events) {
            let Actor::Agent(name) = &record.actor else {
                continue;
            };
            let tally = tallies.entry(fold(name)).or_default();
            if tally.name.1.is_empty() || record.time >= tally.name.0 {
                tally.name = (record.time, name.clone());
            }
            let day = record.time.to_zoned_datetime(zone.clone()).date();
            let entry = tally.days.entry(day).or_default();
            // One note per record, under its path after the change; a rename's old path is the
            // same note, and attachments and other files are not notes.
            if record.path.is_markdown() {
                entry.2.insert(record.path.as_str().to_owned());
            }
            for e in events {
                match e.kind {
                    EventKind::Completed => entry.0 += 1,
                    EventKind::Created => entry.1 += 1,
                    EventKind::BlockerAdded => {
                        let blocker = e.blocker.clone();
                        if self.activity_event(e).asks
                            && let Some(b) = blocker
                        {
                            entry.3.insert(b);
                        }
                    }
                    _ => {}
                }
            }
        }
        let counts = |d: Option<&(usize, usize, BTreeSet<String>, BTreeSet<String>)>| {
            d.map_or_else(ActivityCounts::default, |(c, n, e, a)| ActivityCounts {
                completed: *c,
                created: *n,
                edited: e.len(),
                asked: a.len(),
            })
        };
        let mut out: Vec<AgentActivity> = tallies
            .into_values()
            .map(|t| {
                let days = (0..ACTIVITY_DAYS)
                    .filter_map(|i| first.checked_add(i32::from(i).days()).ok())
                    .map(|day| DayActivity {
                        day: day.to_string(),
                        counts: counts(t.days.get(&day)),
                    })
                    .collect();
                // `edited` is per day, so the week adds the days up; `asked` is the distinct
                // blockers over the whole week.
                let mut week_counts = ActivityCounts::default();
                let mut week_asked: BTreeSet<&String> = BTreeSet::new();
                for (_, d) in t.days.range(week..=today) {
                    week_counts.completed += d.0;
                    week_counts.created += d.1;
                    week_counts.edited += d.2.len();
                    week_asked.extend(d.3.iter());
                }
                week_counts.asked = week_asked.len();
                AgentActivity {
                    vault: self.id.clone(),
                    name: t.name.1,
                    days,
                    week: week_counts,
                }
            })
            .filter(|a| {
                let any = |c: &ActivityCounts| c.completed + c.created + c.edited + c.asked > 0;
                a.days.iter().any(|d| any(&d.counts)) || any(&a.week)
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }
}
