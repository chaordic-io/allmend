// SPDX-License-Identifier: AGPL-3.0-or-later
//! The read log in the session's shapes (R-3.3.97, R-3.10.36): the per-device switch, "Forget
//! what agents read", and the reads grouped for the Agents timeline.

use std::collections::BTreeMap;

use jiff::Timestamp;

use super::Session;
use super::agents::agent_of;
use super::api::{AgentReads, ReadItem, ReadsFilter};
use super::error::ApiError;
use crate::ids::TaskId;
use crate::model::fold::eq_folded;
use crate::query::TaskView;
use crate::vault::reads;

impl Session {
    /// Whether the read log is on on this device (R-3.3.97, R-3.6.90).
    #[must_use]
    pub fn reads_enabled(&self) -> bool {
        reads::enabled(self.vault.fs().as_ref())
    }

    /// Turns the read log on or off on this device (R-3.6.90).
    ///
    /// # Errors
    /// Storage errors.
    pub fn set_reads_enabled(&self, on: bool) -> Result<(), ApiError> {
        Ok(reads::set_enabled(self.vault.fs().as_ref(), on)?)
    }

    /// Forgets every read on this device ("Forget what agents read", R-3.6.90); how many reads
    /// were forgotten.
    ///
    /// # Errors
    /// Storage errors.
    pub fn forget_reads(&self) -> Result<usize, ApiError> {
        Ok(reads::forget(self.vault.fs().as_ref())?)
    }

    /// The reads of the last 30 days grouped for the Agents timeline (R-3.10.36): per actor, task
    /// and UTC day, newest first, each group's reads oldest first; `task_title` the task's title
    /// in the vault now.
    ///
    /// # Errors
    /// `invalid` for a bad `since`.
    pub fn agent_reads(&self, filter: &ReadsFilter) -> Result<Vec<AgentReads>, ApiError> {
        let since = filter
            .since
            .as_deref()
            .map(|s| {
                s.parse::<Timestamp>()
                    .map_err(|e| ApiError::invalid(e.to_string()))
            })
            .transpose()?;
        let now = self.vault.clock().now();
        let mut groups: BTreeMap<(String, String, Option<String>), Vec<reads::Read>> =
            BTreeMap::new();
        for r in reads::recent(self.vault.fs().as_ref(), now) {
            if since.is_some_and(|s| r.time < s) {
                continue;
            }
            if let Some(actor) = &filter.actor
                && !same_actor(actor, &r.actor)
            {
                continue;
            }
            groups
                .entry((reads::day_of(r.time), r.actor.clone(), r.task.clone()))
                .or_default()
                .push(r);
        }
        let mut out: Vec<(Timestamp, AgentReads)> = groups
            .into_iter()
            .map(|((day, actor, task), mut list)| {
                list.sort_by_key(|r| r.time);
                let newest = list.last().map_or(Timestamp::MIN, |r| r.time);
                let task_title = task
                    .as_deref()
                    .and_then(|t| TaskId::parse(t).ok())
                    .and_then(|id| self.index.task_by_id(&id))
                    .map(|t| t.title().to_owned());
                let group = AgentReads {
                    vault: self.id.clone(),
                    actor,
                    task,
                    task_title,
                    day,
                    reads: list
                        .into_iter()
                        .map(|r| ReadItem {
                            time: r.time.to_string(),
                            kind: r.kind,
                            path: r.path,
                            id: r.id,
                        })
                        .collect(),
                };
                (newest, group)
            })
            .collect();
        out.sort_by_key(|(newest, _)| std::cmp::Reverse(*newest));
        Ok(out.into_iter().map(|(_, g)| g).collect())
    }
}

/// Whether two actor strings name the same actor: an agent's name in any letter case
/// (R-3.3.88), anyone else exactly.
fn same_actor(a: &str, b: &str) -> bool {
    match (agent_of(a), agent_of(b)) {
        (Some(x), Some(y)) => eq_folded(x, y),
        _ => a == b,
    }
}
