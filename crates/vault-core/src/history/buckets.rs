// SPDX-License-Identifier: AGPL-3.0-or-later
//! History's daily buckets (R-3.2.39; docs/proposals/insights.md §3.1, §3.5): per UTC day and
//! actor, how many changes were made and what they did to tasks (created, completed, reopened,
//! cancelled, removed, claimed, released, an Outcome given) and how many of the actor's changes
//! someone else undid, so the people-and-agents stats read a few thousand counters instead of
//! every record and its versions.
//!
//! The buckets are derived: a pure function of the log as it was absorbed, kept in
//! `.allmend/local/insights/buckets.json` (device-local, never synced) and brought up to date
//! with the records added since. Compaction merges a day's records into one per file (R-3.3.12),
//! which loses what happened inside the day, so it brings the buckets up to date first (when
//! there are any). A file that can't be read, or of another version, is computed again from
//! history as it is now.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::activity::RULES_VERSION;
use super::scorecard::{Absorbed, ReadText, Scorecards, Undone};
use super::{ChangeId, ChangeRecord, EventKind, TaskEvent};
use crate::paths::VaultPath;
use crate::vault::FsError;

/// Where the buckets are kept (device-local, R-3.2.39).
pub const BUCKETS_PATH: &str = concat!(vault_dir!(), "/local/insights/buckets.json");

/// The version of the buckets' rules: raised when they change, so a file of another version is
/// computed again.
pub const BUCKETS_VERSION: u32 = 3;

/// What one actor did on one day (R-3.2.39).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayCounts {
    /// Changes made (a compacted record counts for the changes it merged).
    pub changes: u32,
    /// Tasks created.
    pub created: u32,
    /// Tasks completed.
    pub completed: u32,
    /// Tasks reopened.
    pub reopened: u32,
    /// Tasks cancelled.
    pub cancelled: u32,
    /// Tasks removed from their note.
    pub removed: u32,
    /// Tasks claimed (R-3.3.79).
    pub claimed: u32,
    /// Claims released.
    pub released: u32,
    /// Outcomes written or changed (R-3.1.71).
    pub outcomes: u32,
    /// The actor's changes that another actor undid that day.
    pub undone_by_others: u32,
}

impl DayCounts {
    /// Adds `other`'s counts.
    pub fn add(&mut self, other: &Self) {
        let pairs = [
            (&mut self.changes, other.changes),
            (&mut self.created, other.created),
            (&mut self.completed, other.completed),
            (&mut self.reopened, other.reopened),
            (&mut self.cancelled, other.cancelled),
            (&mut self.removed, other.removed),
            (&mut self.claimed, other.claimed),
            (&mut self.released, other.released),
            (&mut self.outcomes, other.outcomes),
            (&mut self.undone_by_others, other.undone_by_others),
        ];
        for (a, b) in pairs {
            *a = a.saturating_add(b);
        }
    }

    fn event(&mut self, kind: EventKind) {
        let slot = match kind {
            EventKind::Created => &mut self.created,
            EventKind::Completed => &mut self.completed,
            EventKind::Reopened => &mut self.reopened,
            EventKind::Cancelled => &mut self.cancelled,
            EventKind::Removed => &mut self.removed,
            EventKind::Claimed => &mut self.claimed,
            EventKind::Released => &mut self.released,
            EventKind::Outcome => &mut self.outcomes,
            _ => return,
        };
        *slot = slot.saturating_add(1);
    }
}

/// The last record absorbed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Its id.
    pub id: ChangeId,
    /// Its time.
    pub time: Timestamp,
}

/// The buckets, as kept in [`BUCKETS_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Buckets {
    /// [`BUCKETS_VERSION`].
    pub version: u32,
    /// The activity rules the events were counted under ([`RULES_VERSION`]).
    pub rules: u32,
    /// The last record absorbed, if any.
    pub through: Option<Mark>,
    /// The templates folder the last absorb ran under (R-3.1.75), so compaction's catch-up
    /// leaves the same notes' task events out (with the procedures, R-3.1.77, read from each
    /// note's front matter).
    #[serde(default)]
    pub templates: String,
    /// Per UTC day, per actor (as history writes it: `agent:claude`, `user:sam`, `app`).
    pub days: BTreeMap<Date, BTreeMap<String, DayCounts>>,
    /// The agent scorecards' lifecycle table and per-agent day counts (R-3.2.42, R-3.2.43),
    /// absorbed in the same pass, so compaction's catch-up keeps them too.
    #[serde(default)]
    pub scorecards: Scorecards,
}

impl Default for Buckets {
    fn default() -> Self {
        Self {
            version: BUCKETS_VERSION,
            rules: RULES_VERSION,
            through: None,
            templates: String::new(),
            days: BTreeMap::new(),
            scorecards: Scorecards::default(),
        }
    }
}

impl Buckets {
    /// The buckets in `bytes`, if they are readable and of this version and rules.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice::<Self>(bytes)
            .ok()
            .filter(|b| b.version == BUCKETS_VERSION && b.rules == RULES_VERSION)
    }

    /// The bytes to keep.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// Where absorbing starts in `records` (the log, oldest first): after the last record
    /// absorbed, found by id (compaction keeps the last record of each day and file under its
    /// id); if it is gone, after the records no newer than it.
    #[must_use]
    pub fn start_in(&self, records: &[ChangeRecord], position: Option<usize>) -> usize {
        match (&self.through, position) {
            (None, _) => 0,
            (Some(_), Some(at)) => at + 1,
            (Some(mark), None) => records
                .iter()
                .rposition(|r| r.time <= mark.time)
                .map_or(0, |i| i + 1),
        }
    }

    /// Adds `records` (each with its events, in order) to the buckets. `record_of` names the
    /// actor, details and time of an undone change; `hidden` says whether a note's tasks are no tasks of
    /// the vault (a template's or a procedure's, R-3.1.75, R-3.1.77), whose task events count
    /// for nothing; `read` gives a version's text for the scorecards' line and lint counts
    /// (R-3.2.43). Returns whether anything was added.
    ///
    /// # Errors
    /// A version `read` could not read this time: the records before it are absorbed (and
    /// [`Buckets::through`] marks the last of them), it and the rest are not, so a later call
    /// absorbs them.
    pub fn absorb(
        &mut self,
        records: &[ChangeRecord],
        events: &[Vec<TaskEvent>],
        record_of: &dyn Fn(&ChangeId) -> Option<Undone>,
        hidden: &dyn Fn(&VaultPath) -> bool,
        read: &mut ReadText<'_>,
    ) -> Result<bool, FsError> {
        let mut done = 0;
        let mut failed = None;
        for (r, evs) in records.iter().zip(events) {
            let hides = hidden(&r.path);
            let undone = r.undoes.as_ref().and_then(record_of);
            // The scorecards read first and change nothing when a read fails.
            if let Err(e) = self.scorecards.absorb_record(
                &Absorbed {
                    record: r,
                    events: evs,
                    hidden: hides,
                    undone: undone.clone(),
                },
                read,
            ) {
                failed = Some(e);
                break;
            }
            let day = r.time.to_zoned_datetime(TimeZone::UTC).date();
            let actor = r.actor.to_string();
            let bucket = self.days.entry(day).or_default();
            let counts = bucket.entry(actor.clone()).or_default();
            counts.changes = counts.changes.saturating_add(r.merged.max(1));
            if !hides {
                for e in evs {
                    counts.event(e.kind);
                }
            }
            if let Some((undone, _, _)) = &undone {
                let undone = undone.to_string();
                if undone != actor {
                    let c = bucket.entry(undone).or_default();
                    c.undone_by_others = c.undone_by_others.saturating_add(1);
                }
            }
            done += 1;
        }
        if let Some(last) = records[..done].last() {
            self.through = Some(Mark {
                id: last.id.clone(),
                time: last.time,
            });
        }
        match failed {
            Some(e) => Err(e),
            None => Ok(done > 0),
        }
    }

    /// The counts from `from` to `to` (UTC days, inclusive), per day and actor.
    pub fn range(
        &self,
        from: Date,
        to: Date,
    ) -> impl Iterator<Item = (Date, &str, &DayCounts)> + '_ {
        self.days
            .range(from..=to)
            .flat_map(|(d, actors)| actors.iter().map(move |(a, c)| (*d, a.as_str(), c)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::history::Actor;
    use crate::vault::ContentHash;
    use proptest::prelude::*;

    fn record(seq: u64, hours: i64, actor: Actor, path: &str) -> ChangeRecord {
        let time = Timestamp::constant(1_795_600_000, 0)
            .checked_add(jiff::SignedDuration::from_hours(hours))
            .unwrap();
        ChangeRecord::test_write(
            time,
            seq,
            actor,
            VaultPath::new(path).unwrap(),
            None,
            ContentHash::of(seq.to_string().as_bytes()),
        )
    }

    fn event(kind: EventKind) -> TaskEvent {
        TaskEvent {
            kind,
            task: None,
            title: String::new(),
            value: None,
            blocker: None,
            context: Vec::new(),
        }
    }

    const KINDS: &[EventKind] = &[
        EventKind::Created,
        EventKind::Completed,
        EventKind::Reopened,
        EventKind::Cancelled,
        EventKind::Removed,
        EventKind::Claimed,
        EventKind::Released,
        EventKind::Outcome,
        EventKind::Edited,
    ];

    fn arb_history() -> impl Strategy<Value = (Vec<ChangeRecord>, Vec<Vec<TaskEvent>>)> {
        let actor = prop::sample::select(vec![
            Actor::App,
            Actor::Agent("claude".into()),
            Actor::User("sam".into()),
        ]);
        let one = (
            actor,
            0i64..96,
            prop::sample::select(vec!["a.md", "templates/t.md", "b.md"]),
            prop::collection::vec(prop::sample::select(KINDS.to_vec()), 0..4),
            prop::option::of(0usize..40),
        );
        prop::collection::vec(one, 0..40).prop_map(|items| {
            let mut records: Vec<ChangeRecord> = Vec::new();
            let mut events = Vec::new();
            let mut hours = 0;
            for (i, (actor, step, path, kinds, undo)) in items.into_iter().enumerate() {
                hours += step;
                let mut r = record(i as u64, hours, actor, path);
                r.undoes = undo
                    .filter(|&u| u < records.len())
                    .map(|u| records[u].id.clone());
                records.push(r);
                events.push(kinds.into_iter().map(event).collect());
            }
            (records, events)
        })
    }

    fn actor_in(records: &[ChangeRecord]) -> impl Fn(&ChangeId) -> Option<Undone> + '_ {
        |id| {
            records
                .iter()
                .find(|r| &r.id == id)
                .map(|r| (r.actor.clone(), r.agent.as_deref().cloned(), r.time))
        }
    }

    #[allow(clippy::unnecessary_wraps)] // the shape `Buckets::absorb` reads versions in
    fn no_text(_: &ContentHash) -> Result<Option<String>, FsError> {
        Ok(None)
    }

    fn hidden(p: &VaultPath) -> bool {
        p.as_str().starts_with("templates/")
    }

    proptest! {
        /// R-3.2.39: absorbing a history in any number of steps, each from where the last
        /// ended, gives the buckets one absorb of the whole history gives, and every count is
        /// a recount of the records.
        #[test]
        fn r_3_2_39_buckets_absorbed_in_steps_equal_one_absorb(
            (records, events) in arb_history(),
            cuts in prop::collection::vec(0usize..40, 0..5),
        ) {
            let actor_of = actor_in(&records);
            let mut whole = Buckets::default();
            whole.absorb(&records, &events, &actor_of, &hidden, &mut no_text).unwrap();
            let mut stepped = Buckets::default();
            let mut cuts: Vec<usize> = cuts.into_iter().map(|c| c.min(records.len())).collect();
            cuts.push(records.len());
            cuts.sort_unstable();
            for cut in cuts {
                let at = stepped
                    .through
                    .as_ref()
                    .and_then(|m| records.iter().position(|r| r.id == m.id));
                let start = stepped.start_in(&records, at);
                if start < cut {
                    stepped.absorb(&records[start..cut], &events[start..cut], &actor_of, &hidden, &mut no_text).unwrap();
                }
            }
            prop_assert_eq!(&stepped, &whole);
            // Recount: completions outside templates, and changes, per actor.
            let mut completed: BTreeMap<String, u32> = BTreeMap::new();
            let mut changes: BTreeMap<String, u32> = BTreeMap::new();
            for (r, evs) in records.iter().zip(&events) {
                *changes.entry(r.actor.to_string()).or_default() += 1;
                if !hidden(&r.path) {
                    *completed.entry(r.actor.to_string()).or_default() +=
                        u32::try_from(evs.iter().filter(|e| e.kind == EventKind::Completed).count()).unwrap();
                }
            }
            let mut got_completed: BTreeMap<String, u32> = BTreeMap::new();
            let mut got_changes: BTreeMap<String, u32> = BTreeMap::new();
            for (_, a, c) in whole.range(Date::MIN, Date::MAX) {
                *got_completed.entry(a.to_owned()).or_default() += c.completed;
                if c.changes > 0 {
                    *got_changes.entry(a.to_owned()).or_default() += c.changes;
                }
            }
            got_completed.retain(|_, n| *n > 0);
            completed.retain(|_, n| *n > 0);
            prop_assert_eq!(got_completed, completed);
            prop_assert_eq!(got_changes, changes);
            // The bytes kept read back the same.
            prop_assert_eq!(Buckets::from_bytes(&whole.to_bytes()), Some(whole));
        }
    }

    #[test]
    fn r_3_2_39_a_mark_lost_to_compaction_resumes_after_its_time() {
        // R-3.2.39: when the last absorbed record is no longer in the log (merged away), absorbing
        // resumes after the records no newer than it.
        let records = vec![
            record(1, 0, Actor::App, "a.md"),
            record(2, 1, Actor::App, "a.md"),
            record(3, 2, Actor::App, "a.md"),
        ];
        let b = Buckets {
            through: Some(Mark {
                id: ChangeId::new(records[1].time, 99),
                time: records[1].time,
            }),
            ..Buckets::default()
        };
        assert_eq!(b.start_in(&records, None), 2);
        assert_eq!(b.start_in(&records, Some(0)), 1);
        assert_eq!(Buckets::default().start_in(&records, None), 0);
    }

    #[test]
    fn r_3_2_39_buckets_of_another_version_are_computed_again() {
        let mut b = Buckets::default();
        assert!(Buckets::from_bytes(&b.to_bytes()).is_some());
        b.version += 1;
        assert!(Buckets::from_bytes(&b.to_bytes()).is_none());
        let mut b = Buckets::default();
        b.rules += 1;
        assert!(Buckets::from_bytes(&b.to_bytes()).is_none());
        assert!(Buckets::from_bytes(b"not json").is_none());
    }

    #[test]
    fn r_3_2_39_an_undo_by_the_same_actor_is_not_counted() {
        let first = record(1, 0, Actor::App, "a.md");
        let mut own = record(2, 1, Actor::App, "a.md");
        own.undoes = Some(first.id.clone());
        let mut other = record(3, 2, Actor::Agent("claude".into()), "a.md");
        other.undoes = Some(first.id.clone());
        let records = vec![first, own, other];
        let mut b = Buckets::default();
        let events = vec![Vec::new(); 3];
        assert!(
            b.absorb(
                &records,
                &events,
                &actor_in(&records),
                &hidden,
                &mut no_text
            )
            .unwrap()
        );
        let app: u32 = b
            .range(Date::MIN, Date::MAX)
            .filter(|(_, a, _)| *a == "app")
            .map(|(_, _, c)| c.undone_by_others)
            .sum();
        assert_eq!(app, 1);
        assert!(
            !b.absorb(&[], &[], &actor_in(&records), &hidden, &mut no_text)
                .unwrap()
        );
    }
}
