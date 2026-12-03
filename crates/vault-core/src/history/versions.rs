// SPDX-License-Identifier: AGPL-3.0-or-later
//! A note's versions as the History panel lists them (R-3.10.41; docs/proposals/version-history.md
//! §Q-a, answer 2 (a)): every change history keeps of the note, newest first, a run of changes by
//! one actor with no gap longer than the window shown as one entry that opens to its changes.

use std::ops::Range;

use jiff::SignedDuration;

use super::{Actor, ChangeRecord};

/// How far apart one actor's changes to a note may be to make one entry: the Changes feed's
/// window (R-3.6.23), 15 minutes.
pub const VERSION_WINDOW: SignedDuration = SignedDuration::from_mins(15);

/// Whether `a` and `b` are the same author for an entry: an agent in any letter case of its name,
/// as the feed's filter folds it (R-3.10.7), anyone else exactly.
#[must_use]
pub fn same_author(a: &Actor, b: &Actor) -> bool {
    match (a, b) {
        (Actor::Agent(x), Actor::Agent(y)) => crate::model::fold::eq_folded(x, y),
        _ => a == b,
    }
}

/// The entries of a note's records, given newest first (R-3.10.41): each a range of `records`,
/// in order, holding consecutive records by the same author ([`same_author`]) each at most
/// `window` older than the one before it. A change by anyone else ends the run, so every entry
/// is one stretch of the note's timeline and the entries never interleave. Every record is in
/// exactly one entry.
#[must_use]
pub fn version_runs(records: &[ChangeRecord], window: SignedDuration) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (i, record) in records.iter().enumerate() {
        let joins = i > 0 && {
            let newer = &records[i - 1];
            same_author(&newer.actor, &record.actor)
                && newer.time.duration_since(record.time).abs() <= window
        };
        match runs.last_mut() {
            Some(run) if joins => run.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    runs
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::history::ChangeRecord;
    use crate::paths::VaultPath;
    use crate::vault::ContentHash;
    use jiff::Timestamp;
    use proptest::prelude::*;

    fn record(n: u64, secs: i64, actor: Actor) -> ChangeRecord {
        let time = Timestamp::from_second(1_800_000_000 + secs).unwrap();
        ChangeRecord::test_write(
            time,
            n,
            actor,
            VaultPath::new("Plan.md").unwrap(),
            None,
            ContentHash::of(n.to_string().as_bytes()),
        )
    }

    fn actor(i: u8) -> Actor {
        match i % 4 {
            0 => Actor::App,
            1 => Actor::Agent("claude".into()),
            2 => Actor::Agent("Claude".into()),
            _ => Actor::External,
        }
    }

    #[test]
    fn r_3_10_41_a_sitting_is_one_entry_and_another_author_ends_it() {
        // §Q-a 2 (a): the editor saves 800 ms after typing stops, so one sitting is many
        // changes; they are one entry. Claude in between splits the app's two sittings.
        let app = Actor::App;
        let claude = Actor::Agent("claude".into());
        let newest_first = [
            record(5, 3000, app.clone()),
            record(4, 2900, app.clone()),
            record(3, 2000, claude.clone()),
            record(2, 1000, app.clone()),
            record(1, 999, app.clone()),
            // More than 15 minutes before the next: its own entry.
            record(0, 0, app),
        ];
        assert_eq!(
            version_runs(&newest_first, VERSION_WINDOW),
            vec![0..2, 2..3, 3..5, 5..6]
        );
        assert_eq!(
            version_runs(&[], VERSION_WINDOW),
            Vec::<Range<usize>>::new()
        );
    }

    proptest! {
        #[test]
        fn r_3_10_41_entries_cover_every_version_in_order(
            steps in prop::collection::vec((0u8..4, 0i64..2000), 0..40),
        ) {
            // R-3.10.41, §Q-a 2 (a): the entries partition the versions in time order; within
            // one, one author and no gap over the window; two entries next to each other are
            // another author or a longer gap.
            let mut secs = 1_000_000;
            let records: Vec<ChangeRecord> = steps
                .iter()
                .enumerate()
                .map(|(n, (who, gap))| {
                    secs -= gap;
                    record(n as u64, secs, actor(*who))
                })
                .collect();
            let runs = version_runs(&records, VERSION_WINDOW);
            let mut next = 0;
            for run in &runs {
                prop_assert_eq!(run.start, next);
                prop_assert!(run.end > run.start);
                next = run.end;
                for i in run.start + 1..run.end {
                    prop_assert!(same_author(&records[i - 1].actor, &records[i].actor));
                    prop_assert!(records[i - 1].time >= records[i].time);
                    prop_assert!(records[i - 1].time.duration_since(records[i].time) <= VERSION_WINDOW);
                }
            }
            prop_assert_eq!(next, records.len());
            for pair in runs.windows(2) {
                let (newer, older) = (&records[pair[0].end - 1], &records[pair[1].start]);
                prop_assert!(
                    !same_author(&newer.actor, &older.actor)
                        || newer.time.duration_since(older.time) > VERSION_WINDOW
                );
            }
        }
    }
}
