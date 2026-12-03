// SPDX-License-Identifier: AGPL-3.0-or-later
//! The changes feed: history grouped by actor and time window (docs/spec/06-ux.md "Changes
//! feed"; R-3.3.10), e.g. "Claude (laptop): 6 edits in 3 files, 10:42".

use std::collections::{BTreeSet, HashMap};

use jiff::{SignedDuration, Timestamp};

use crate::paths::VaultPath;

use super::{Actor, ChangeId, ChangeRecord};

/// One entry of the changes feed: an actor's changes with no gap longer than the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedGroup {
    /// Who made the changes.
    pub actor: Actor,
    /// The first change's time.
    pub start: Timestamp,
    /// The last change's time.
    pub end: Timestamp,
    /// The changes, oldest first.
    pub changes: Vec<ChangeId>,
    /// The files they touched, in path order.
    pub files: Vec<VaultPath>,
}

/// Groups `records` into feed entries (R-3.3.10): a change joins its actor's latest entry when
/// it is at most `window` after that entry's last change, even if other actors made changes in
/// between; otherwise it starts a new entry. Entries come newest first (by their last change,
/// then by actor).
#[must_use]
pub fn group_feed(records: &[ChangeRecord], window: SignedDuration) -> Vec<FeedGroup> {
    let mut sorted: Vec<&ChangeRecord> = records.iter().collect();
    sorted.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| a.id.cmp(&b.id)));
    let mut groups: Vec<(FeedGroup, BTreeSet<VaultPath>)> = Vec::new();
    let mut open: HashMap<Actor, usize> = HashMap::new();
    for record in sorted {
        let joined = open
            .get(&record.actor)
            .copied()
            .filter(|&i| record.time.duration_since(groups[i].0.end) <= window);
        let index = joined.unwrap_or_else(|| {
            groups.push((
                FeedGroup {
                    actor: record.actor.clone(),
                    start: record.time,
                    end: record.time,
                    changes: Vec::new(),
                    files: Vec::new(),
                },
                BTreeSet::new(),
            ));
            open.insert(record.actor.clone(), groups.len() - 1);
            groups.len() - 1
        });
        let (group, files) = &mut groups[index];
        group.end = record.time;
        group.changes.push(record.id.clone());
        files.insert(record.path.clone());
        if let Some(from) = &record.from {
            files.insert(from.clone());
        }
    }
    let mut out: Vec<FeedGroup> = groups
        .into_iter()
        .map(|(mut group, files)| {
            group.files = files.into_iter().collect();
            group
        })
        .collect();
    out.sort_by(|a, b| b.end.cmp(&a.end).then_with(|| a.actor.cmp(&b.actor)));
    out
}
