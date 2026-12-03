// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Agents page's data (R-3.3.88, R-3.10.33): every agent known in a vault with its identity,
//! claim mode, presence and the tasks it holds, waits on a person for, holds stale and is given.
//! Everything is worked out from the files, history and presence; nothing is stored.

use std::collections::BTreeMap;

use jiff::Timestamp;

use super::Session;
use super::api::{AgentCounts, AgentPresence, AgentSummary, TaskRow, WaitingDecision};
use super::error::ApiError;
use crate::history::Actor;
use crate::index::TaskRef as IndexTask;
use crate::model::TaskStatus;
use crate::model::fold::{eq_folded, fold};
use crate::query::TaskView;
use crate::vault::AgentChange;
use crate::vault::presence;

/// The most rows one section of an agent's card lists; its count says how many there are.
pub const AGENT_SECTION_LIMIT: usize = 50;

pub(super) use crate::model::agent_of;

/// Whether blocker `d` is a decision a person is to answer (R-3.6.71): open, and assigned to
/// nobody or to nobody who is an agent. The Agents page's "Waiting on you" and the activity's
/// `asks` (R-3.10.35) both read it here.
pub(super) fn asks_a_person(d: &IndexTask<'_>) -> bool {
    d.status() == TaskStatus::Open && !d.assignees().any(|a| agent_of(a).is_some())
}

/// What one agent's card is built from while the tasks are read.
#[derive(Default)]
struct Card {
    /// The spelling the agent was first seen by, in path order.
    name: String,
    working: Vec<TaskRow>,
    stale: Vec<TaskRow>,
    assigned: Vec<TaskRow>,
    /// The decisions by note and line, each with the agent's tasks waiting on it.
    waiting: BTreeMap<(String, u32), WaitingDecision>,
    counts: AgentCounts,
}

fn push(rows: &mut Vec<TaskRow>, count: &mut usize, row: impl FnOnce() -> TaskRow) {
    *count += 1;
    if rows.len() < AGENT_SECTION_LIMIT {
        rows.push(row());
    }
}

/// The agents known in a vault (R-3.3.88, R-3.10.33), worked out by [`Session::known_agents`]
/// for the Agents page and the people list alike (R-3.10.45), so the two can't disagree.
pub(super) struct KnownAgents {
    /// Each agent's spelling by its folded name.
    pub(super) names: BTreeMap<String, String>,
    /// The newest change in history of each folded name.
    pub(super) last_changes: BTreeMap<String, Timestamp>,
    /// The newest presence on this device of each folded name.
    pub(super) seen: BTreeMap<String, presence::Presence>,
}

impl Session {
    /// The agents known in this vault (R-3.3.88): `config.toml`'s tables, history's actors,
    /// this device's presence and `on_tasks` (the agents given or holding an open task), each
    /// once by folded name, spelled as config, else history (newest first), else presence,
    /// else the tasks spell it.
    ///
    /// # Errors
    /// History can't be read.
    pub(super) fn known_agents(
        &self,
        on_tasks: impl Iterator<Item = String>,
    ) -> Result<KnownAgents, ApiError> {
        let config = self.config();
        // Every spelling by its folded name, newest change first, and the newest change.
        let mut changed: Vec<(String, Timestamp)> =
            self.vault.history().agents()?.into_iter().collect();
        changed.sort_by(|(a, a_at), (b, b_at)| b_at.cmp(a_at).then_with(|| a.cmp(b)));
        let mut last_changes: BTreeMap<String, Timestamp> = BTreeMap::new();
        for (name, at) in &changed {
            last_changes.entry(fold(name)).or_insert(*at);
        }
        // The newest presence of each folded name.
        let mut seen: BTreeMap<String, presence::Presence> = BTreeMap::new();
        for p in presence::list(self.vault.fs().as_ref()) {
            let key = fold(&p.name);
            if seen.get(&key).is_none_or(|q| q.last_seen < p.last_seen) {
                seen.insert(key, p);
            }
        }
        // Each agent's spelling: config, then history, then presence, then its tasks.
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        let spellings = config
            .agent_names()
            .map(str::to_owned)
            .chain(changed.into_iter().map(|(n, _)| n))
            .chain(seen.values().map(|p| p.name.clone()))
            .chain(on_tasks);
        for name in spellings.filter(|n| Actor::agent(n).is_ok()) {
            names.entry(fold(&name)).or_insert(name);
        }
        Ok(KnownAgents {
            names,
            last_changes,
            seen,
        })
    }

    /// The agents given or holding an open task, each spelled as on the task: the agents
    /// [`Session::agent_cards`] makes cards for, without building them.
    pub(super) fn task_agents(&self) -> Vec<String> {
        let mut out = Vec::new();
        for t in self.index.tasks() {
            if t.status() != TaskStatus::Open {
                continue;
            }
            out.extend(t.assignees().filter_map(agent_of).map(str::to_owned));
            if let Some(hold) = self.hold_by(t.note_path(), t.position()) {
                out.extend(
                    hold.by
                        .iter()
                        .filter_map(|h| agent_of(h))
                        .map(str::to_owned),
                );
            }
        }
        out
    }
}

impl Session {
    /// Every agent known in this vault (R-3.3.88, R-3.10.33): those `config.toml` has an
    /// `[agents.<name>]` table for, those assigned to a task (`agent:<name>`), those history has
    /// a change by, and those with presence on this device; each once, its name's case folded
    /// as claims fold it (`agent:Claude` is `agent:claude`, review question vault-core-session#2):
    /// spelled as `config.toml` spells it, else as its newest change in history does, else as
    /// its presence, else as its first task in path order. The ones with activity (presence or a
    /// change) come first, the most recent first, then the rest by name.
    ///
    /// Each gives its tasks: **working** (open tasks it holds, R-3.3.79), **stale** (those whose
    /// hold is stale), **waiting** (the open decisions its open tasks, given to it or held by
    /// it, are blocked by: a blocker assigned to nobody or to no agent, R-3.6.71, each with the
    /// tasks waiting on it) and **assigned** (open tasks given to it that it doesn't hold and
    /// that wait on no decision). Each list holds at most [`AGENT_SECTION_LIMIT`] rows, in path
    /// order; `counts` says how many there are.
    ///
    /// # Errors
    /// History can't be read.
    pub fn list_agents(&self) -> Result<Vec<AgentSummary>, ApiError> {
        let config = self.config();
        let mut cards = self.agent_cards();
        let KnownAgents {
            names,
            last_changes,
            mut seen,
        } = self.known_agents(cards.values().map(|c| c.name.clone()))?;
        let mut out: Vec<(Option<Timestamp>, AgentSummary)> = names
            .into_iter()
            .map(|(key, name)| {
                let card = cards.remove(&key).unwrap_or_default();
                // Presence of a name the folder listing didn't find (storage that isn't a
                // local folder still answers a read by name).
                let here = seen.remove(&key).or_else(|| {
                    presence::read(self.vault.fs().as_ref(), &name)
                        .ok()
                        .flatten()
                });
                let mut counts = card.counts;
                counts.waiting = card.waiting.len();
                let last_change = last_changes.get(&key).copied();
                let active = here.as_ref().map(|p| p.last_seen).max(last_change);
                let summary = AgentSummary {
                    vault: self.id.clone(),
                    label: config.agent_label(&name).map(str::to_owned),
                    color: config.agent_color(&name),
                    color_set: config.agent_color_set(&name),
                    claim: config.claim_mode(&name),
                    configured: config.agent_names().any(|n| eq_folded(n, &name)),
                    presence: here.map(|p| AgentPresence {
                        last_seen: p.last_seen.to_string(),
                        client: p.client,
                        read_only: p.read_only,
                        mount: p.mount.map(|m| m.as_str().to_owned()),
                    }),
                    last_change: last_change.map(|t| t.to_string()),
                    working: card.working,
                    stale: card.stale,
                    waiting: card
                        .waiting
                        .into_values()
                        .take(AGENT_SECTION_LIMIT)
                        .collect(),
                    assigned: card.assigned,
                    counts,
                    name,
                };
                (active, summary)
            })
            .collect();
        // The most recent activity first; equal activity (none, say) by name.
        out.sort_by(|(a_at, a), (b_at, b)| b_at.cmp(a_at).then_with(|| a.name.cmp(&b.name)));
        Ok(out.into_iter().map(|(_, s)| s).collect())
    }

    /// Every agent's tasks, by its folded name (assigned to it or held by it, in any case),
    /// in one pass over the open tasks; each card keeps the spelling it was first seen by.
    fn agent_cards(&self) -> BTreeMap<String, Card> {
        let mut cards: BTreeMap<String, Card> = BTreeMap::new();
        let now = self.now_zoned();
        for t in self.index.tasks() {
            if t.status() != TaskStatus::Open {
                continue;
            }
            let given: Vec<&str> = t.assignees().filter_map(agent_of).collect();
            let hold = self.hold(t.note_path(), t.position());
            let holders: Vec<&str> = hold
                .iter()
                .flat_map(|h| h.by.iter())
                .filter_map(|h| agent_of(h))
                .collect();
            if given.is_empty() && holders.is_empty() {
                continue;
            }
            let row = || self.row_at(&t, &now);
            let stale = hold.as_ref().is_some_and(|h| h.stale);
            let decisions = self.decisions_of(&t);
            // Each agent once, by its folded name, spelled as first seen (given, then held).
            let mut theirs: Vec<(String, &str)> = given
                .iter()
                .chain(&holders)
                .map(|n| (fold(n), *n))
                .collect();
            theirs.sort_by(|(a, _), (b, _)| a.cmp(b));
            theirs.dedup_by(|(a, _), (b, _)| a == b);
            for (key, name) in theirs {
                let holds = holders.iter().any(|h| eq_folded(h, name));
                let card = cards.entry(key).or_insert_with(|| Card {
                    name: name.to_owned(),
                    ..Card::default()
                });
                if holds && stale {
                    push(&mut card.stale, &mut card.counts.stale, row);
                } else if holds {
                    push(&mut card.working, &mut card.counts.working, row);
                }
                for d in &decisions {
                    let key = (d.note_path().to_string(), d.line());
                    let entry = card.waiting.entry(key).or_insert_with(|| WaitingDecision {
                        decision: self.row_at(d, &now),
                        waiting: Vec::new(),
                    });
                    if entry.waiting.len() < AGENT_SECTION_LIMIT {
                        entry.waiting.push(row());
                    }
                }
                if !holds && decisions.is_empty() && given.iter().any(|g| eq_folded(g, name)) {
                    push(&mut card.assigned, &mut card.counts.assigned, row);
                }
            }
        }
        cards
    }

    /// The open blockers of `t` a person is to answer (R-3.6.71): each `@blocked-by` that
    /// resolves to an open task assigned to nobody, or to nobody who is an agent; each once.
    fn decisions_of<'a>(&'a self, t: &IndexTask<'a>) -> Vec<IndexTask<'a>> {
        let mut out: Vec<IndexTask<'a>> = Vec::new();
        for b in t.blockers() {
            let Some(d) = self.index.resolve_blocker(&b.id) else {
                continue;
            };
            if !asks_a_person(&d) {
                continue;
            }
            if !out
                .iter()
                .any(|o| o.note_path() == d.note_path() && o.position() == d.position())
            {
                out.push(d);
            }
        }
        out
    }

    /// Changes agent `name`'s `label`, `color` or `claim` in `config.toml` as `actor` (R-3.3.88,
    /// R-3.10.33): a minimal edit of its `[agents.<name>]` table, recorded in history, after
    /// which this session reads the vault with the new settings.
    ///
    /// # Errors
    /// `invalid` for a name that is no agent name, a label that is no display name, or a config
    /// file the edit can't take; `conflict` when another program kept changing the file;
    /// storage errors.
    pub fn set_agent(
        &mut self,
        name: &str,
        change: &AgentChange,
        actor: &Actor,
    ) -> Result<(), ApiError> {
        let edited = self.vault.edit_agent(name, change, actor);
        // The edit takes in the file as it is now, which another program may have changed in
        // other keys too, and a failed edit may still have read it: the index follows either way.
        self.sync_index_config();
        edited?;
        Ok(())
    }

    /// Takes in `config.toml` again when another program changed it (R-3.3.88): a refresh
    /// sees a claim mode, name or colour set elsewhere. A file that can't be read or isn't valid
    /// keeps the settings read last; the next open reports it.
    pub(super) fn refresh_config(&mut self) {
        // Not this refresh's error: the settings read last stay, see the doc comment.
        if let Ok(true) = self.vault.refresh_config() {
            self.sync_index_config();
        }
    }

    /// Gives the index the vault's current name and statuses (R-3.3.88), so the index's status
    /// spelling, its status groups and its `vault:` term agree with [`Session::config`].
    pub(super) fn sync_index_config(&mut self) {
        self.index.set_config(super::index_config(&self.config()));
    }
}
