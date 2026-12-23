// SPDX-License-Identifier: AGPL-3.0-or-later
//! History retention (docs/decisions/2026-11-25-merge-winner-rules-and-history-retention.md;
//! R-3.3.12): every change for 30 days, then daily snapshots.

use std::collections::HashMap;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::paths::VaultPath;

use super::{Actor, ChangeOp, ChangeRecord, MergeNote};

/// How long history keeps every change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    /// Changes younger than this are kept one by one.
    pub full: SignedDuration,
}

impl Default for Retention {
    /// 30 days (the decision above).
    fn default() -> Self {
        Self {
            full: SignedDuration::from_hours(30 * 24),
        }
    }
}

/// What a compaction did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompactReport {
    /// Records before.
    pub records_before: usize,
    /// Records after.
    pub records_after: usize,
    /// Blobs removed because no record refers to them any more.
    pub blobs_removed: usize,
    /// Lines this version cannot read (written by a newer one, or damaged), kept as they are.
    pub unreadable_kept: usize,
}

/// The records compaction keeps (R-3.3.12), in log order (R-3.3.9: log order is write order,
/// whatever the records' times say):
/// - every record at or after `now - retention.full`, unchanged;
/// - of the older ones, per file and UTC day, the content changes between two renames of that
///   file are merged into one record from the first one's `before` to the last one's `after`
///   (the file's state at the end of the day), carrying the last one's id, time and actor, how
///   many records it replaces and every merge note of the records it replaces, at the last
///   one's place in the log, with every co-author of the records it replaces (but its own
///   actor) and their live session when they all share one (R-3.6.177); a merged record that ends where it started is dropped, unless the
///   records it replaces carry merge notes: then it is kept with the same before and after,
///   carrying the notes (R-3.4.24). A run of a
///   file's changes also ends at a recent record of the file or at a change dated another day
///   (a clock that stepped), so each record's `before` stays the previous record's `after`;
/// - renames, records with a claim note (R-3.3.79: it says who holds the task), records with
///   conflict callouts (R-3.4.24: each entry's local text belongs to the merge that wrote it, and
///   the newest record with a callout's quote is the one that tells its local text, R-3.6.24),
///   and records with fields this version does not know (written by a newer one, in the record
///   or in its merge note), are kept as they are and end the file's run.
///
/// Dropping a run can bring two runs of one day together, so this repeats until nothing
/// changes: a second compaction then changes nothing either.
#[must_use]
pub fn compact_records(
    records: &[ChangeRecord],
    now: Timestamp,
    retention: &Retention,
) -> Vec<ChangeRecord> {
    compact_indexed(records, now, retention)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

/// [`compact_records`], each kept record with the index in `records` of the place it keeps.
pub(super) fn compact_indexed(
    records: &[ChangeRecord],
    now: Timestamp,
    retention: &Retention,
) -> Vec<(usize, ChangeRecord)> {
    let cutoff = now.checked_sub(retention.full).unwrap_or(Timestamp::MIN);
    let indexed: Vec<(usize, ChangeRecord)> = records.iter().cloned().enumerate().collect();
    let mut kept = compact_once(&indexed, cutoff);
    // Each pass that changes something removes records, so this ends.
    loop {
        let before = kept.len();
        kept = compact_once(&kept, cutoff);
        if kept.len() == before {
            return kept;
        }
    }
}

/// One pass of [`compact_records`] with records before `cutoff` old; each record carries its
/// place in the original log.
fn compact_once(
    records: &[(usize, ChangeRecord)],
    cutoff: Timestamp,
) -> Vec<(usize, ChangeRecord)> {
    // Runs of old content changes of one file, by their position in `records`.
    let mut runs: Vec<Vec<usize>> = Vec::new();
    // Per file, the day and index of the run its next old content change may join.
    let mut open: HashMap<VaultPath, (jiff::civil::Date, usize)> = HashMap::new();
    let mut kept: Vec<(usize, ChangeRecord)> = Vec::new();
    for (pos, (at, record)) in records.iter().enumerate() {
        // A claim's record stays as it is: its note says who holds the task (R-3.3.79).
        if record.time >= cutoff
            || record.op == ChangeOp::Rename
            || record.claim.is_some()
            || !record.conflicts.is_empty()
            || !record.extra.is_empty()
            || record.merge.as_ref().is_some_and(|m| !m.extra.is_empty())
        {
            for p in [Some(&record.path), record.from.as_ref()]
                .into_iter()
                .flatten()
            {
                open.remove(p);
            }
            kept.push((*at, record.clone()));
            continue;
        }
        let day = record.time.to_zoned_datetime(TimeZone::UTC).date();
        match open.get(&record.path) {
            Some(&(d, run)) if d == day => runs[run].push(pos),
            _ => {
                open.insert(record.path.clone(), (day, runs.len()));
                runs.push(vec![pos]);
            }
        }
    }
    for run in &runs {
        let (Some(&first), Some(&last)) = (run.first(), run.last()) else {
            continue;
        };
        let (at, last_record) = &records[last];
        if run.len() == 1 {
            kept.push((*at, last_record.clone()));
            continue;
        }
        let first_record = &records[first].1;
        let mut note = MergeNote::default();
        for r in run.iter().filter_map(|&i| records[i].1.merge.as_ref()) {
            note.extend(r);
        }
        // A run that ends where it started is dropped, unless a merge note would go with it: then
        // it is kept as one record with the same before and after, so the losing values are
        // never lost (R-3.4.24).
        if first_record.before == last_record.after && note.is_empty() {
            continue;
        }
        let mut merged = last_record.clone();
        merged.before = first_record.before;
        merged.op = ChangeOp::between(merged.before.as_ref(), merged.after.as_ref());
        merged.undoes = None;
        merged.restores = None;
        merged.merged = run.iter().map(|&i| records[i].1.merged.max(1)).sum::<u32>();
        merged.merge = (!note.is_empty()).then(|| Box::new(note));
        // Everyone whose typing went into the run stays named; its session stays when the
        // whole run was one session's (R-3.6.177).
        let replaced = || run.iter().map(|&i| &records[i].1);
        let session = last_record
            .session
            .clone()
            .filter(|s| replaced().all(|r| r.session.as_ref() == Some(s)));
        let mut coauthors: Vec<Actor> = replaced()
            .flat_map(|r| r.coauthors.iter().cloned())
            .filter(|c| *c != merged.actor)
            .collect();
        coauthors.sort();
        coauthors.dedup();
        merged.coauthors = coauthors;
        merged.session = session;
        kept.push((*at, merged));
    }
    kept.sort_by_key(|&(at, _)| at);
    kept
}
