// SPDX-License-Identifier: AGPL-3.0-or-later
//! Agent scorecards' history side (R-3.2.42 to R-3.2.45; docs/proposals/agent-scorecards.md
//! §3.1, §3.4): the per-task lifecycle table and each agent's per-day change counts, absorbed
//! with history's daily buckets (R-3.2.39) in one pass over the records and their activity
//! (R-3.3.95), so compaction, which brings the buckets up to date first, never loses them.
//!
//! The lifecycle table keeps, per task, the events that decide what happened to it while an
//! agent had it: claims, releases, completions, reopens, cancels, removal, blockers, Outcomes and
//! the time of every other change (for "went stale"). Only tasks an agent touched, tasks with a
//! blocker event and the blockers they name are kept, so a vault of 500,000 tasks pays only for
//! the ones agents worked on. The forward-looking change metrics (undone within 14 days, lines
//! reworked within 7) are counted on the day of the agent's change, and only days whose window
//! has passed are read as settled, so a number never drops just because time passed.
//!
//! Everything here is derived: a pure function of the log as it was absorbed (with the versions
//! its records name), rebuilt when the buckets are.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use super::{Actor, AgentDetails, ChangeRecord, EventKind, TaskEvent};
use crate::format::ParsedNote;
use crate::ids::TaskId;
use crate::lint::{Code, Severity};
use crate::model::agent_of;
use crate::model::fold::fold;
use crate::paths::VaultPath;
use crate::vault::{ContentHash, FsError};

/// Reads a version's text for the scorecards: `Ok(None)` when its blob is gone for good (pruned
/// by retention), an error when it could not be read this time.
pub type ReadText<'a> = dyn FnMut(&ContentHash) -> Result<Option<String>, FsError> + 'a;

/// An undo by another actor counts against the agent's change within this many days (§Q4 (a)).
pub const UNDO_DAYS: i64 = 14;
/// A reopen by another actor counts against the agent's finished task within this many days.
pub const REOPEN_DAYS: i64 = 14;
/// Lines the agent added count as reworked when another actor removes or changes them within
/// this many days.
pub const REWORK_DAYS: i64 = 7;
/// A rate with fewer cases than this shows only its counts ("too few to say", §Q4 (a)).
pub const MIN_CASES: u32 = 5;
/// A rate with fewer cases than this shows its 95% Wilson interval beside it.
pub const RANGE_BELOW: u32 = 30;
/// "Compare on the same work": a project or tag counts when each compared agent took at least
/// this many tasks in it (§Q5 (a)).
pub const SAME_WORK_MIN: u32 = 5;
/// The normal quantile of a two-sided 95% interval.
const Z95: f64 = 1.959_963_984_540_054;

/// The lint codes a note shows on its own, warnings and errors (R-3.1.54): what "lint
/// introduced" counts. Codes that need other notes (links, projects, blockers across notes) and
/// information-only codes are left out.
pub const NOTE_LINT_CODES: [Code; 7] = [
    Code::InvalidFrontmatter,
    Code::MalformedToken,
    Code::InvalidDate,
    Code::InvalidTokenValue,
    Code::InvalidRecurrence,
    Code::DuplicateId,
    Code::ConflictCallout,
];

/// What a lifecycle event records (R-3.2.42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifeKind {
    /// Claimed, for the actor in `a` (the claim note's `by`).
    Claimed,
    /// Released, by the actor in `a`.
    Released,
    /// Its checkbox became done.
    Completed,
    /// Its checkbox became open again.
    Reopened,
    /// Its checkbox became cancelled.
    Cancelled,
    /// It was removed from its note.
    Removed,
    /// A `@blocked-by` value (in `v`) was added.
    BlockerAdded,
    /// A `@blocked-by` value (in `v`) was taken off.
    BlockerRemoved,
    /// Its Outcome appeared or changed.
    Outcome,
    /// Any other change to its lines.
    Touched,
}

/// One event of a task's lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeEvent {
    /// When (the record's time).
    #[serde(rename = "t", with = "super::timestamp_text")]
    pub time: Timestamp,
    /// What happened.
    #[serde(rename = "k")]
    pub kind: LifeKind,
    /// Who: the record's actor as history writes it, or for a claim the actor it was for.
    #[serde(rename = "a")]
    pub actor: String,
    /// For a blocker event, the blocker's id.
    #[serde(rename = "v", default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// For an agent's own event, its client and stated model (R-3.2.47).
    #[serde(rename = "d", default, skip_serializing_if = "Option::is_none")]
    pub details: Option<AgentDetails>,
}

/// One task's lifecycle: its note and title as last seen, and its events in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Life {
    /// The note it was last seen in.
    pub path: String,
    /// Its title as last seen.
    pub title: String,
    /// Its `@id`, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its events, oldest first.
    pub events: Vec<LifeEvent>,
}

/// One agent's change counts on one UTC day (R-3.2.43), per client and stated model
/// ([`card_key`], R-3.2.47).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentDay {
    /// Changes made (a compacted record counts for the changes it merged).
    pub changes: u32,
    /// Changes to notes.
    pub note_changes: u32,
    /// Of `changes`, how many another actor undid within [`UNDO_DAYS`].
    pub undone: u32,
    /// Of `note_changes`, how many left a note lint code its before-version didn't have.
    pub lint_introduced: u32,
    /// Those codes, each counted once per change.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lint_codes: BTreeMap<String, u32>,
    /// Lines added to notes (non-blank, trailing whitespace ignored, as a multiset).
    pub lines_added: u32,
    /// Of `lines_added`, how many another actor removed or changed within [`REWORK_DAYS`].
    pub lines_reworked: u32,
}

impl AgentDay {
    /// Adds `other`'s counts.
    pub fn add(&mut self, other: &Self) {
        for (a, b) in [
            (&mut self.changes, other.changes),
            (&mut self.note_changes, other.note_changes),
            (&mut self.undone, other.undone),
            (&mut self.lint_introduced, other.lint_introduced),
            (&mut self.lines_added, other.lines_added),
            (&mut self.lines_reworked, other.lines_reworked),
        ] {
            *a = a.saturating_add(b);
        }
        for (code, n) in &other.lint_codes {
            let c = self.lint_codes.entry(code.clone()).or_default();
            *c = c.saturating_add(*n);
        }
    }
}

/// Lines an agent's change added to a note, still waiting out [`REWORK_DAYS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    /// The agent, folded, with its client and model ([`card_key`]).
    pub agent: String,
    /// The change's UTC day.
    pub day: Date,
    /// The change's time.
    #[serde(with = "super::timestamp_text")]
    pub time: Timestamp,
    /// The lines not yet removed, by hash, with how many of each.
    pub lines: BTreeMap<u64, u32>,
}

/// The scorecards' tables, kept with the daily buckets (R-3.2.42, R-3.2.43).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scorecards {
    /// Per task: its `@id`, or for a task without one its note and title.
    pub tasks: BTreeMap<String, Life>,
    /// Per UTC day, per agent (folded name) with its client and stated model ([`card_key`]).
    pub days: BTreeMap<Date, BTreeMap<String, AgentDay>>,
    /// Each agent's name as its newest change spells it, by folded name.
    pub names: BTreeMap<String, String>,
    /// Per note, the agents' added lines still within [`REWORK_DAYS`], oldest first.
    pub pending: BTreeMap<String, Vec<Added>>,
    /// The UTC day of the record `pending` was last pruned at, across all notes (once a day, so
    /// lines of a note nobody changes again don't stay for good).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pruned: Option<Date>,
    /// What was counted of each note's newest version, so the note's next change, whose
    /// before-version it is, doesn't read and count it again.
    #[serde(skip)]
    pub seen: Seen,
}

/// What [`Scorecards::lines`] counts of one version of a note.
#[derive(Debug)]
pub struct Facts {
    /// Its lines ([`line_set`]).
    lines: HashMap<u64, u32>,
    /// Its note lint codes ([`note_lint_codes`]), when they were needed.
    lint: Option<BTreeMap<&'static str, u32>>,
}

/// Per note, its newest version's hash and [`Facts`]: a cache, derived from the versions, so it
/// is neither kept on disk nor part of the tables' equality.
#[derive(Debug, Clone, Default)]
pub struct Seen(HashMap<String, (ContentHash, Arc<Facts>)>);

impl PartialEq for Seen {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Seen {}

/// The before and after [`Facts`] of a change.
type Pair = (Arc<Facts>, Arc<Facts>);

/// The folded name of the agent an actor or handle names (`agent:Claude` → `claude`).
#[must_use]
pub fn agent_key(actor: &str) -> Option<String> {
    agent_of(actor).map(fold)
}

/// The separator of a day-count key's parts ([`card_key`]).
const CARD_SEP: char = '\u{1f}';

/// A day-count key (R-3.2.47): the agent's folded name, and when any of its details is known,
/// its stated model, its client and the client's version, each after [`CARD_SEP`]. A key of an
/// agent without details is its name alone, as before models were recorded.
#[must_use]
pub fn card_key(agent: &str, details: Option<&AgentDetails>) -> String {
    let Some(d) = details.filter(|d| !d.is_empty()) else {
        return agent.to_owned();
    };
    let part = |p: &Option<String>| p.as_deref().unwrap_or("").replace(CARD_SEP, " ");
    format!(
        "{agent}{CARD_SEP}{}{CARD_SEP}{}{CARD_SEP}{}",
        part(&d.model),
        part(&d.client),
        part(&d.client_version)
    )
}

/// A day-count key's agent and details, the inverse of [`card_key`].
#[must_use]
pub fn split_card_key(key: &str) -> (&str, Option<AgentDetails>) {
    let mut parts = key.split(CARD_SEP);
    let agent = parts.next().unwrap_or_default();
    let mut next = || parts.next().filter(|p| !p.is_empty()).map(str::to_owned);
    let (model, client, client_version) = (next(), next(), next());
    (
        agent,
        AgentDetails {
            client,
            client_version,
            model,
        }
        .non_empty(),
    )
}

/// The agent a day-count key ([`card_key`]) is of.
fn agent_of_card(key: &str) -> &str {
    key.split(CARD_SEP).next().unwrap_or_default()
}

/// A blocker value as a task key: its id, trimmed; `None` when it is no task id.
#[must_use]
pub fn blocker_key(value: &str) -> Option<String> {
    TaskId::parse(value.trim())
        .ok()
        .map(|id| id.as_str().to_owned())
}

fn days(n: i64) -> SignedDuration {
    SignedDuration::from_hours(24 * n)
}

fn utc_day(t: Timestamp) -> Date {
    t.to_zoned_datetime(TimeZone::UTC).date()
}

/// FNV-1a, 64 bits: a line's hash, stable across builds (the table is kept on disk).
fn line_hash(line: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in line.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// A text's lines as R-3.3.81 counts them (`overwrite::counted_lines`), as a multiset of
/// hashes.
fn line_set(text: &str) -> HashMap<u64, u32> {
    let mut out = HashMap::new();
    for line in super::overwrite::counted_lines(text) {
        *out.entry(line_hash(line)).or_insert(0) += 1;
    }
    out
}

/// What `b` has more often than `a`.
fn more_in(a: &HashMap<u64, u32>, b: &HashMap<u64, u32>) -> BTreeMap<u64, u32> {
    b.iter()
        .filter_map(|(h, n)| {
            let more = n.saturating_sub(a.get(h).copied().unwrap_or(0));
            (more > 0).then_some((*h, more))
        })
        .collect()
}

/// The note lint codes ([`NOTE_LINT_CODES`]) of a note's text, each with how often it occurs.
#[must_use]
pub fn note_lint_codes(path: &VaultPath, text: &str) -> BTreeMap<&'static str, u32> {
    let note = ParsedNote::parse(path.clone(), text);
    let inbox = VaultPath::new("Inbox.md").unwrap_or_else(|_| path.clone());
    let notes = [note];
    let set = crate::ops::NoteSet::new(&notes, inbox);
    let mut out = BTreeMap::new();
    for d in crate::lint::lint(&set, &[]) {
        if NOTE_LINT_CODES.contains(&d.code) && d.severity != Severity::Info {
            *out.entry(d.code.as_str()).or_insert(0) += 1;
        }
    }
    out
}

/// The separator of a key's note and title, for a task without an `@id`.
const KEY_SEP: char = '\u{1f}';

/// A task's key in the lifecycle table: its `@id`, else its note and title.
#[must_use]
pub fn task_key_of(path: &str, title: &str, id: Option<&str>) -> String {
    id.map_or_else(|| format!("{path}{KEY_SEP}{title}"), str::to_owned)
}

/// What a task key ([`task_key_of`]) names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOf<'a> {
    /// A task by its `@id`.
    Id(&'a str),
    /// A task without one, by its note and title.
    Place {
        /// The note.
        path: &'a str,
        /// The title.
        title: &'a str,
    },
}

/// Reads a task key back ([`task_key_of`]).
#[must_use]
pub fn split_key(key: &str) -> KeyOf<'_> {
    match key.split_once(KEY_SEP) {
        Some((path, title)) => KeyOf::Place { path, title },
        None => KeyOf::Id(key),
    }
}

/// The task key of an event in a note.
fn task_key(path: &VaultPath, e: &TaskEvent) -> String {
    task_key_of(path.as_str(), &e.title, e.task.as_deref())
}

/// The lifecycle kind of an activity event.
fn life_kind(kind: EventKind) -> LifeKind {
    match kind {
        EventKind::Claimed => LifeKind::Claimed,
        EventKind::Released => LifeKind::Released,
        EventKind::Completed => LifeKind::Completed,
        EventKind::Reopened => LifeKind::Reopened,
        EventKind::Cancelled => LifeKind::Cancelled,
        EventKind::Removed => LifeKind::Removed,
        EventKind::BlockerAdded => LifeKind::BlockerAdded,
        EventKind::BlockerRemoved => LifeKind::BlockerRemoved,
        EventKind::Outcome => LifeKind::Outcome,
        _ => LifeKind::Touched,
    }
}

/// What an undo's scorecards need of the change it undid: its actor, the actor's details and
/// its time.
pub type Undone = (Actor, Option<AgentDetails>, Timestamp);

/// One record as [`Scorecards::absorb_record`] takes it.
pub struct Absorbed<'a> {
    /// The record.
    pub record: &'a ChangeRecord,
    /// Its activity (R-3.3.95).
    pub events: &'a [TaskEvent],
    /// Whether its note's tasks are no tasks of the vault (a template's or a procedure's).
    pub hidden: bool,
    /// The change it undid, if it is an undo and that change is known.
    pub undone: Option<Undone>,
}

impl Scorecards {
    /// Adds one record (R-3.2.42, R-3.2.43). `read` gives a version's text; it is asked only
    /// for an agent's change to a note and for another actor's change to a note with lines an
    /// agent added in the last [`REWORK_DAYS`], and before anything is changed.
    ///
    /// # Errors
    /// A version that could not be read this time: nothing of the record is absorbed, so it is
    /// absorbed again on the next call. (A version that is gone for good counts no lines.)
    pub fn absorb_record(
        &mut self,
        a: &Absorbed<'_>,
        read: &mut ReadText<'_>,
    ) -> Result<(), FsError> {
        let r = a.record;
        let actor = r.actor.to_string();
        let agent = match &r.actor {
            Actor::Agent(name) => Some(fold(name)),
            _ => None,
        };
        let texts = self.facts_for(r, agent.as_deref(), read)?;
        if let (Actor::Agent(name), Some(key)) = (&r.actor, &agent) {
            self.names.insert(key.clone(), name.clone());
        }
        let day = utc_day(r.time);
        if self.pruned.is_none_or(|d| d < day) {
            self.prune(r.time);
            self.pruned = Some(day);
        }
        let card = agent.as_deref().map(|a| card_key(a, r.agent.as_deref()));
        if let Some(card) = &card {
            let d = self
                .days
                .entry(day)
                .or_default()
                .entry(card.clone())
                .or_default();
            d.changes = d.changes.saturating_add(r.merged.max(1));
            if r.path.is_markdown() {
                d.note_changes = d.note_changes.saturating_add(1);
            }
        }
        self.undo(a, agent.as_deref());
        self.lines(r, agent.as_deref().zip(card.as_deref()), day, texts);
        if !a.hidden {
            self.task_events(r, a.events, &actor, agent.is_some());
        }
        Ok(())
    }

    /// Drops the added lines of every note whose [`REWORK_DAYS`] have passed by `now`: they can
    /// no longer count for anything.
    fn prune(&mut self, now: Timestamp) {
        self.pending.retain(|_, list| {
            list.retain(|e| now.duration_since(e.time) <= days(REWORK_DAYS));
            !list.is_empty()
        });
    }

    /// The before and after [`Facts`] [`Scorecards::lines`] needs for `r`, read before anything
    /// else is changed; `None` when it needs none or a version is gone for good.
    fn facts_for(
        &mut self,
        r: &ChangeRecord,
        agent: Option<&str>,
        read: &mut ReadText<'_>,
    ) -> Result<Option<Pair>, FsError> {
        if !r.path.is_markdown() {
            return Ok(None);
        }
        let fresh = |p: &str| {
            self.pending.get(p).is_some_and(|list| {
                list.iter()
                    .any(|e| r.time.duration_since(e.time) <= days(REWORK_DAYS))
            })
        };
        let waiting = fresh(r.path.as_str()) || r.from.as_ref().is_some_and(|f| fresh(f.as_str()));
        if agent.is_none() && !waiting {
            return Ok(None);
        }
        let lint = agent.is_some();
        let was = r.from.as_ref().unwrap_or(&r.path).as_str();
        let before = self.facts(was, r, r.before.as_ref(), lint, read)?;
        let after = self.facts(r.path.as_str(), r, r.after.as_ref(), lint, read)?;
        Ok(before.zip(after))
    }

    /// The [`Facts`] of version `hash` of the note at `path` (none: an empty note), from
    /// [`Scorecards::seen`] when it holds them.
    fn facts(
        &self,
        path: &str,
        r: &ChangeRecord,
        hash: Option<&ContentHash>,
        lint: bool,
        read: &mut ReadText<'_>,
    ) -> Result<Option<Arc<Facts>>, FsError> {
        let text = match hash {
            None => String::new(),
            Some(h) => {
                if let Some((seen, facts)) = self.seen.0.get(path)
                    && seen == h
                    && (facts.lint.is_some() || !lint)
                {
                    return Ok(Some(Arc::clone(facts)));
                }
                match read(h)? {
                    Some(t) => t,
                    None => return Ok(None),
                }
            }
        };
        Ok(Some(Arc::new(Facts {
            lines: line_set(&text),
            lint: lint.then(|| note_lint_codes(&r.path, &text)),
        })))
    }

    /// An undo by another actor within [`UNDO_DAYS`] of the agent's change, counted on that
    /// change's day.
    fn undo(&mut self, a: &Absorbed<'_>, by: Option<&str>) {
        let Some((Actor::Agent(name), details, time)) = &a.undone else {
            return;
        };
        let undone = fold(name);
        if by == Some(undone.as_str()) || a.record.time.duration_since(*time) > days(UNDO_DAYS) {
            return;
        }
        // Counted against the model that made the change (R-3.2.47).
        let d = self
            .days
            .entry(utc_day(*time))
            .or_default()
            .entry(card_key(&undone, details.as_ref()))
            .or_default();
        d.undone = d.undone.saturating_add(1);
    }

    /// Lines added by an agent, lint it introduced, and lines others removed (R-3.2.43).
    /// `agent` is the record's agent, folded, with its day-count key ([`card_key`]).
    fn lines(
        &mut self,
        r: &ChangeRecord,
        agent: Option<(&str, &str)>,
        day: Date,
        texts: Option<Pair>,
    ) {
        let (agent, card) = (agent.map(|a| a.0), agent.map(|a| a.1));
        if !r.path.is_markdown() {
            return;
        }
        // A rename carries the lines still waiting along.
        if let Some(from) = &r.from
            && let Some(moved) = self.pending.remove(from.as_str())
        {
            self.pending
                .entry(r.path.as_str().to_owned())
                .or_default()
                .extend(moved);
        }
        let path = r.path.as_str().to_owned();
        if let Some(list) = self.pending.get_mut(&path) {
            list.retain(|e| r.time.duration_since(e.time) <= days(REWORK_DAYS));
            if list.is_empty() {
                self.pending.remove(&path);
            }
        }
        if let Some(from) = &r.from {
            self.seen.0.remove(from.as_str());
        }
        let waiting = self.pending.contains_key(&path);
        let Some((before, after)) = texts else {
            return;
        };
        if let Some(h) = r.after {
            self.seen.0.insert(path.clone(), (h, Arc::clone(&after)));
        }
        let (b, af) = (&before.lines, &after.lines);
        if waiting {
            let mut removed = more_in(af, b);
            let mut reworked: Vec<(Date, String, u32)> = Vec::new();
            if let Some(list) = self.pending.get_mut(&path) {
                // Newest first, as overwrite detection attributes lines (R-3.3.81).
                for e in list.iter_mut().rev() {
                    if removed.is_empty() {
                        break;
                    }
                    let mut hits = 0u32;
                    for (h, left) in &mut e.lines {
                        if let Some(gone) = removed.get_mut(h) {
                            let m = (*left).min(*gone);
                            *left -= m;
                            *gone -= m;
                            hits = hits.saturating_add(m);
                        }
                    }
                    e.lines.retain(|_, n| *n > 0);
                    // An undo's removed lines are the undo, counted as undone, not rework
                    // (R-3.2.43; product owner, 2026-12-02).
                    if hits > 0 && agent != Some(agent_of_card(&e.agent)) && r.undoes.is_none() {
                        reworked.push((e.day, e.agent.clone(), hits));
                    }
                    removed.retain(|_, n| *n > 0);
                }
                list.retain(|e| !e.lines.is_empty());
                if list.is_empty() {
                    self.pending.remove(&path);
                }
            }
            for (d, who, n) in reworked {
                let c = self.days.entry(d).or_default().entry(who).or_default();
                c.lines_reworked = c.lines_reworked.saturating_add(n);
            }
        }
        let Some(card) = card else {
            return;
        };
        let added = more_in(b, af);
        let count: u32 = added.values().copied().fold(0, u32::saturating_add);
        let empty = BTreeMap::new();
        let had = before.lint.as_ref().unwrap_or(&empty);
        let has = after.lint.as_ref().unwrap_or(&empty);
        let new: Vec<&str> = has
            .iter()
            .filter(|(c, n)| **n > had.get(*c).copied().unwrap_or(0))
            .map(|(c, _)| *c)
            .collect();
        let d = self
            .days
            .entry(day)
            .or_default()
            .entry(card.to_owned())
            .or_default();
        d.lines_added = d.lines_added.saturating_add(count);
        if !new.is_empty() {
            d.lint_introduced = d.lint_introduced.saturating_add(1);
            for c in new {
                let n = d.lint_codes.entry(c.to_owned()).or_default();
                *n = n.saturating_add(1);
            }
        }
        if count > 0 {
            self.pending.entry(path).or_default().push(Added {
                agent: card.to_owned(),
                day,
                time: r.time,
                lines: added,
            });
        }
    }

    /// The record's task events into the lifecycle table: for a task already kept, a task an
    /// agent changed or claimed, a task with a blocker event, and the blockers named.
    fn task_events(&mut self, r: &ChangeRecord, events: &[TaskEvent], actor: &str, by_agent: bool) {
        for e in events {
            let key = task_key(&r.path, e);
            let kind = life_kind(e.kind);
            let who = match (kind, &r.claim) {
                (LifeKind::Claimed | LifeKind::Released, Some(note)) => {
                    note.by.clone().unwrap_or_else(|| actor.to_owned())
                }
                _ => actor.to_owned(),
            };
            let claim_for_agent =
                matches!(kind, LifeKind::Claimed | LifeKind::Released) && agent_key(&who).is_some();
            let blocker = matches!(kind, LifeKind::BlockerAdded | LifeKind::BlockerRemoved);
            let keep = self.tasks.contains_key(&key)
                || (by_agent && e.task.is_some())
                || (by_agent && kind == LifeKind::Completed)
                || claim_for_agent
                || (blocker && e.task.is_some());
            if !keep {
                continue;
            }
            let value = if blocker {
                e.blocker.as_deref().and_then(blocker_key)
            } else {
                None
            };
            if kind == LifeKind::BlockerAdded
                && let Some(b) = &value
            {
                self.tasks.entry(b.clone()).or_insert_with(|| Life {
                    path: String::new(),
                    title: String::new(),
                    id: Some(b.clone()),
                    events: Vec::new(),
                });
            }
            let life = self.tasks.entry(key).or_insert_with(|| Life {
                path: String::new(),
                title: String::new(),
                id: e.task.clone(),
                events: Vec::new(),
            });
            r.path.as_str().clone_into(&mut life.path);
            if !e.title.is_empty() {
                e.title.clone_into(&mut life.title);
            }
            // One "touched" per record and actor is enough to tell the gaps between changes.
            let repeat = kind == LifeKind::Touched
                && life.events.last().is_some_and(|l| {
                    l.time == r.time && l.kind == LifeKind::Touched && l.actor == who
                });
            if !repeat {
                // The details describe the record's own actor, not an agent a claim was for.
                let details = r
                    .agent
                    .as_deref()
                    .filter(|_| by_agent && who == actor)
                    .cloned();
                life.events.push(LifeEvent {
                    time: r.time,
                    kind,
                    actor: who,
                    value,
                    details,
                });
            }
        }
    }

    /// Each agent's counts from `from` to `to` (UTC days, inclusive), with the counts of the
    /// days settled by `now` for a window of `settle` days: (all, settled).
    #[must_use]
    pub fn agent_days(
        &self,
        from: Date,
        to: Date,
        now: Timestamp,
        settle: i64,
    ) -> BTreeMap<&str, (AgentDay, AgentDay)> {
        let mut out: BTreeMap<&str, (AgentDay, AgentDay)> = BTreeMap::new();
        for (day, agents) in self.days.range(from..=to) {
            let settled = day_settled(*day, now, settle);
            for (agent, counts) in agents {
                let e = out.entry(agent.as_str()).or_default();
                e.0.add(counts);
                if settled {
                    e.1.add(counts);
                }
            }
        }
        out
    }
}

/// Whether a UTC day's window of `settle` days has passed by `now`: its end plus the window.
#[must_use]
pub fn day_settled(day: Date, now: Timestamp, settle: i64) -> bool {
    day.tomorrow()
        .ok()
        .and_then(|d| {
            d.to_datetime(jiff::civil::Time::midnight())
                .to_zoned_datetime(TimeZone::UTC)
                .ok()
        })
        .is_some_and(|z| {
            z.timestamp()
                .checked_add(days(settle))
                .is_ok_and(|t| t <= now)
        })
}

/// A proportion with its count and its 95% Wilson score interval (Wilson 1927; Brown et al.
/// 2001, "Interval Estimation for a Binomial Proportion"), and how it is to be shown (R-3.2.44).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    /// The cases that count.
    pub hits: u32,
    /// All cases.
    pub n: u32,
    /// `hits ÷ n`; none without cases.
    pub rate: Option<f64>,
    /// The interval's lower bound; none without cases.
    pub low: Option<f64>,
    /// Its upper bound; none without cases.
    pub high: Option<f64>,
    /// How it is shown: `few` (counts only, "too few to say"), `range` (with the interval) or
    /// `rate`.
    pub show: RateShow,
}

/// How a [`Rate`] is shown (R-3.2.44).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateShow {
    /// Fewer than [`MIN_CASES`] cases: counts only.
    Few,
    /// Fewer than [`RANGE_BELOW`]: with the interval.
    Range,
    /// The rate alone.
    Rate,
}

impl Rate {
    /// `hits` of `n` (hits above `n` are taken as `n`).
    #[must_use]
    pub fn of(hits: u32, n: u32) -> Self {
        let hits = hits.min(n);
        let show = if n < MIN_CASES {
            RateShow::Few
        } else if n < RANGE_BELOW {
            RateShow::Range
        } else {
            RateShow::Rate
        };
        if n == 0 {
            return Self {
                hits,
                n,
                rate: None,
                low: None,
                high: None,
                show,
            };
        }
        let (low, high) = wilson(hits, n);
        Self {
            hits,
            n,
            rate: Some(f64::from(hits) / f64::from(n)),
            low: Some(low),
            high: Some(high),
            show,
        }
    }
}

/// The 95% Wilson score interval of `hits` of `n` (`n` > 0), clamped to 0..=1.
#[must_use]
pub fn wilson(hits: u32, n: u32) -> (f64, f64) {
    let n = f64::from(n);
    let p = f64::from(hits) / n;
    let z2 = Z95 * Z95;
    let denom = 1.0 + z2 / n;
    let centre = (p + z2 / (2.0 * n)) / denom;
    let half = Z95 / denom * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    // The bounds contain p exactly at the ends (0 and 1), where rounding could step past it.
    let low = if hits == 0 {
        0.0
    } else {
        (centre - half).max(0.0).min(p)
    };
    let high = if (p - 1.0).abs() < f64::EPSILON {
        1.0
    } else {
        (centre + half).min(1.0).max(p)
    };
    (low, high)
}

/// Durations' median and 80th percentile (nearest rank), in whole minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spread {
    /// How many durations.
    pub n: u32,
    /// The median.
    pub median_minutes: i64,
    /// The 80th percentile.
    pub p80_minutes: i64,
}

impl Spread {
    /// The spread of `values`; none without any.
    #[must_use]
    pub fn of(mut values: Vec<SignedDuration>) -> Option<Self> {
        if values.is_empty() {
            return None;
        }
        values.sort_unstable();
        let rank = |p: usize| {
            let i = (p * values.len()).div_ceil(100).max(1) - 1;
            values[i.min(values.len() - 1)].as_secs() / 60
        };
        Some(Self {
            n: u32::try_from(values.len()).unwrap_or(u32::MAX),
            median_minutes: rank(50),
            p80_minutes: rank(80),
        })
    }
}

/// How an agent's taking of a task ended (R-3.2.42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
    /// The agent completed it.
    Finished,
    /// Released, cancelled, removed, or completed or cancelled by someone else.
    HandedBack,
    /// Counts as closed with a done or cancelled task above it (R-3.2.41), by the index's rule.
    ClosedWithParent,
    /// None of these yet.
    Open,
}

/// One question an agent asked on a task it took: a blocker it added that a person is to
/// answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    /// When it was asked.
    pub asked: Timestamp,
    /// When the blocker was completed or cancelled, if it was.
    pub answered: Option<Timestamp>,
}

/// One agent's taking of one task, as worked out from its lifecycle (R-3.2.42).
#[allow(clippy::struct_excessive_bools)] // independent facts of one taking, each counted apart
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taking {
    /// The agent (folded).
    pub agent: String,
    /// Its client and stated model when it took the task: those of its first claim, or of its
    /// completion when it never claimed it (R-3.2.47; assumed 2026-12-02, not confirmed).
    pub details: Option<AgentDetails>,
    /// The task's key in the table.
    pub key: String,
    /// When it took the task: its first claim, or its completion if it never claimed it.
    pub taken: Timestamp,
    /// It completed the task without claiming it.
    pub unclaimed: bool,
    /// How it ended.
    pub fate: Fate,
    /// When it finished it.
    pub finished: Option<Timestamp>,
    /// Handed back because another actor released it.
    pub released_by_other: bool,
    /// Handed back because another actor completed or cancelled it.
    pub closed_by_other: bool,
    /// Held and unchanged for the stale time at some point (R-3.3.79).
    pub went_stale: bool,
    /// Claim to done, for a claimed task it finished.
    pub claim_to_done: Option<SignedDuration>,
    /// The part of claim to done it was blocked by a task a person is to answer.
    pub waiting: SignedDuration,
    /// Questions asked on it.
    pub questions: Vec<Question>,
    /// For a finished task: whether another actor reopened it within [`REOPEN_DAYS`]; `None`
    /// while that window is open (pending) or for an unfinished one.
    pub reopened: Option<bool>,
    /// For a finished task: whether another actor reopened it so far within [`REOPEN_DAYS`]
    /// (a fact even while the window is open; it never turns false again).
    pub reopened_so_far: bool,
    /// For a finished task that an open task was blocked by: whether it had an Outcome.
    pub outcome: Option<bool>,
    /// Another app (`external`) changed it while the agent held it.
    pub external: bool,
}

/// What [`Scorecards::takings`] reads from the vault as it is now.
pub struct Lookups<'a> {
    /// Whether a blocker (by id) is a question for a person: `Some(true)` when it is assigned
    /// to nobody or to no agent, `Some(false)` when to an agent, `None` when no task has the id.
    pub asks: &'a dyn Fn(&str) -> Option<bool>,
    /// Whether a task (by key) is open by its checkbox but closed with a task above it
    /// (R-3.2.41, the index's rule).
    pub closed_with_parent: &'a dyn Fn(&str) -> bool,
}

/// For each blocker id, the tasks it was added to: (task key, added, removed).
type Blocking<'a> = HashMap<&'a str, Vec<(&'a str, Timestamp, Option<Timestamp>)>>;

/// One task's state while an agent's taking is walked.
#[allow(clippy::struct_excessive_bools)] // independent facts gathered on one walk, not one state
struct Walk {
    fate: Fate,
    held: bool,
    finished: Option<Timestamp>,
    /// The completing event's position in the task's events.
    finished_at: usize,
    released_by: Option<String>,
    closed_by_other: bool,
    last_change: Option<Timestamp>,
    went_stale: bool,
    external: bool,
    /// Removed from its note and not seen again (a move removes it and adds it elsewhere).
    removed: bool,
    questions: Vec<Question>,
}

impl Walk {
    /// One event of the task, from the agent's point of view (`mine`: the event's actor is the
    /// agent).
    fn step(&mut self, i: usize, e: &LifeEvent, mine: bool, stale: SignedDuration) {
        if self.held {
            if let Some(last) = self.last_change
                && e.time.duration_since(last) >= stale
            {
                self.went_stale = true;
            }
            self.last_change = Some(e.time);
            if e.actor == "external" {
                self.external = true;
            }
        }
        if e.kind != LifeKind::Removed {
            self.removed = false;
        }
        match e.kind {
            LifeKind::Claimed if mine => {
                if !self.held {
                    self.held = true;
                    self.last_change = Some(e.time);
                    self.released_by = None;
                }
            }
            // Someone else holds it now: the agent's claim had ended.
            LifeKind::Claimed => self.held = false,
            LifeKind::Released if self.held => {
                self.held = false;
                self.released_by = Some(e.actor.clone());
            }
            LifeKind::Completed if mine => {
                self.fate = Fate::Finished;
                self.finished = Some(e.time);
                self.finished_at = i;
            }
            LifeKind::Completed | LifeKind::Cancelled => {
                self.fate = Fate::HandedBack;
                self.closed_by_other = !mine;
            }
            LifeKind::Removed => self.removed = true,
            _ => {}
        }
    }

    /// The fate of a walk that ran out of events while open: handed back when removed or
    /// released, closed with its parent by the index's rule, else still open; and stale by now.
    fn end(&mut self, now: SignedDuration, stale: SignedDuration, closed_with_parent: bool) {
        if self.fate != Fate::Open {
            return;
        }
        if self.removed || (!self.held && self.released_by.is_some()) {
            self.fate = Fate::HandedBack;
            return;
        }
        if self.held && now >= stale {
            self.went_stale = true;
        }
        if closed_with_parent {
            self.fate = Fate::ClosedWithParent;
        }
    }
}

impl Scorecards {
    /// Every agent's takings of tasks, taken from `from` to `now` (R-3.2.42), in key order and
    /// agent order. `stale` is the vault's `claim_stale_minutes` (R-3.3.79).
    #[must_use]
    pub fn takings(
        &self,
        from: Timestamp,
        now: Timestamp,
        stale: SignedDuration,
        look: &Lookups<'_>,
    ) -> Vec<Taking> {
        self.takings_of(None, from, now, stale, look)
    }

    /// [`Scorecards::takings`] of one agent (folded), or of every agent.
    #[must_use]
    pub fn takings_of(
        &self,
        only: Option<&str>,
        from: Timestamp,
        now: Timestamp,
        stale: SignedDuration,
        look: &Lookups<'_>,
    ) -> Vec<Taking> {
        let mut out = Vec::new();
        let blocking = self.blocked_by_index();
        for (key, life) in &self.tasks {
            let mut first: BTreeMap<String, (Timestamp, bool, Option<&AgentDetails>)> =
                BTreeMap::new();
            for e in &life.events {
                let claimed = e.kind == LifeKind::Claimed;
                if (claimed || e.kind == LifeKind::Completed)
                    && let Some(agent) = agent_key(&e.actor)
                {
                    first
                        .entry(agent)
                        .or_insert((e.time, !claimed, e.details.as_ref()));
                }
            }
            for (agent, (taken, unclaimed, details)) in first {
                if taken < from || taken > now || only.is_some_and(|o| o != agent) {
                    continue;
                }
                let w = self.walk(key, life, &agent, taken, now, stale, look);
                let mut taking = self.taking(
                    key,
                    life,
                    agent,
                    (taken, unclaimed),
                    now,
                    w,
                    look,
                    &blocking,
                );
                taking.details = details.cloned();
                out.push(taking);
            }
        }
        out
    }

    /// For each blocker id, the tasks it was added to.
    fn blocked_by_index(&self) -> Blocking<'_> {
        let mut out: Blocking<'_> = HashMap::new();
        for (key, life) in &self.tasks {
            for (i, e) in life.events.iter().enumerate() {
                if e.kind != LifeKind::BlockerAdded {
                    continue;
                }
                let Some(v) = e.value.as_deref() else {
                    continue;
                };
                let removed = life.events[i + 1..]
                    .iter()
                    .find(|x| x.kind == LifeKind::BlockerRemoved && x.value.as_deref() == Some(v))
                    .map(|x| x.time);
                out.entry(v)
                    .or_default()
                    .push((key.as_str(), e.time, removed));
            }
        }
        out
    }

    /// Whether the task `key` was open (by its own checkbox) at `at`.
    fn open_at(&self, key: &str, at: Timestamp) -> bool {
        self.tasks.get(key).is_none_or(|l| {
            l.events
                .iter()
                .rev()
                .filter(|e| e.time <= at)
                .find_map(|e| match e.kind {
                    LifeKind::Completed | LifeKind::Cancelled => Some(false),
                    LifeKind::Reopened => Some(true),
                    _ => None,
                })
                .unwrap_or(true)
        })
    }

    /// When the task `key` was first completed or cancelled at or after `at`.
    fn closed_after(&self, key: &str, at: Timestamp) -> Option<Timestamp> {
        self.tasks.get(key).and_then(|l| {
            l.events
                .iter()
                .find(|e| {
                    e.time >= at && matches!(e.kind, LifeKind::Completed | LifeKind::Cancelled)
                })
                .map(|e| e.time)
        })
    }

    /// Walks the task's events from the taking on, as `agent` sees them (R-3.2.42).
    #[allow(clippy::too_many_arguments)] // one taking's inputs, worked out once by `takings`
    fn walk(
        &self,
        key: &str,
        life: &Life,
        agent: &str,
        taken: Timestamp,
        now: Timestamp,
        stale: SignedDuration,
        look: &Lookups<'_>,
    ) -> Walk {
        let mut w = Walk {
            fate: Fate::Open,
            held: false,
            finished: None,
            finished_at: life.events.len(),
            released_by: None,
            closed_by_other: false,
            last_change: None,
            went_stale: false,
            external: false,
            removed: false,
            questions: Vec::new(),
        };
        for (i, e) in life
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| e.time >= taken)
        {
            if w.fate != Fate::Open {
                break;
            }
            let mine = agent_key(&e.actor).as_deref() == Some(agent);
            w.step(i, e, mine, stale);
            if mine
                && e.kind == LifeKind::BlockerAdded
                && let Some(v) = e.value.as_deref()
                && (look.asks)(v) == Some(true)
            {
                w.questions.push(Question {
                    asked: e.time,
                    answered: self.closed_after(v, e.time),
                });
            }
        }
        let quiet = w
            .last_change
            .map_or(SignedDuration::ZERO, |last| now.duration_since(last));
        let closed = w.fate == Fate::Open && (look.closed_with_parent)(key);
        w.end(quiet, stale, closed);
        w
    }

    #[allow(clippy::too_many_arguments)] // one taking's inputs, worked out once by `takings`
    fn taking(
        &self,
        key: &str,
        life: &Life,
        agent: String,
        (taken, unclaimed): (Timestamp, bool),
        now: Timestamp,
        w: Walk,
        look: &Lookups<'_>,
        blocking: &Blocking<'_>,
    ) -> Taking {
        let me = agent.clone();
        let is_agent = |a: &str| agent_key(a).as_deref() == Some(me.as_str());
        let finished_at = w.finished_at;
        let claim_to_done = match (w.finished, unclaimed) {
            (Some(f), false) => Some(f.duration_since(taken)),
            _ => None,
        };
        let waiting = w
            .finished
            .filter(|_| !unclaimed)
            .map_or(SignedDuration::ZERO, |end| {
                self.waiting(life, taken, end, look)
            });
        let reopened_so_far = w.finished.is_some_and(|f| {
            let until = f.checked_add(days(REOPEN_DAYS)).unwrap_or(f);
            life.events[finished_at..].iter().any(|e| {
                e.kind == LifeKind::Reopened
                    && e.time >= f
                    && e.time <= until
                    && !is_agent(&e.actor)
            })
        });
        let reopened = w.finished.and_then(|f| {
            let until = f.checked_add(days(REOPEN_DAYS)).ok()?;
            if until > now {
                return None;
            }
            // The events after the completion, in log order (an undo can share its instant).
            Some(life.events[finished_at..].iter().any(|e| {
                e.kind == LifeKind::Reopened
                    && e.time >= f
                    && e.time <= until
                    && !is_agent(&e.actor)
            }))
        });
        let outcome = w.finished.and_then(|f| {
            let id = life.id.as_deref()?;
            let blocks_open = blocking.get(id).is_some_and(|list| {
                list.iter().any(|(k, added, removed)| {
                    *added <= f && removed.is_none_or(|r| r > f) && self.open_at(k, f)
                })
            });
            blocks_open.then(|| {
                life.events
                    .iter()
                    .any(|e| e.kind == LifeKind::Outcome && e.time <= f && e.time >= taken)
            })
        });
        Taking {
            agent,
            details: None,
            key: key.to_owned(),
            taken,
            unclaimed,
            fate: w.fate,
            finished: w.finished,
            released_by_other: w.fate == Fate::HandedBack
                && w.released_by.as_deref().is_some_and(|b| !is_agent(b)),
            closed_by_other: w.closed_by_other,
            went_stale: w.went_stale,
            claim_to_done,
            waiting,
            questions: w.questions,
            reopened,
            reopened_so_far,
            outcome,
            external: w.external,
        }
    }

    /// The time from `start` to `end` the task was blocked by a question for a person: the
    /// union of each such blocker's span (from its adding to its removal, its completion or
    /// `end`).
    fn waiting(
        &self,
        life: &Life,
        start: Timestamp,
        end: Timestamp,
        look: &Lookups<'_>,
    ) -> SignedDuration {
        let mut spans: Vec<(Timestamp, Timestamp)> = Vec::new();
        // Every question for a person added while it was held counts, whoever added it.
        let adds: Vec<(Timestamp, &str)> = life
            .events
            .iter()
            .filter(|e| e.kind == LifeKind::BlockerAdded && e.time >= start && e.time < end)
            .filter_map(|e| e.value.as_deref().map(|v| (e.time, v)))
            .filter(|(_, v)| (look.asks)(v) == Some(true))
            .collect();
        for (at, v) in adds {
            let removed = life
                .events
                .iter()
                .find(|e| {
                    e.kind == LifeKind::BlockerRemoved
                        && e.time >= at
                        && e.value.as_deref() == Some(v)
                })
                .map(|e| e.time);
            let closed = self.closed_after(v, at);
            let stop = [removed, closed, Some(end)]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(end);
            if stop > at {
                spans.push((at, stop));
            }
        }
        spans.sort_unstable();
        let mut total = SignedDuration::ZERO;
        let mut cur: Option<(Timestamp, Timestamp)> = None;
        for (a, b) in spans {
            cur = match cur {
                Some((x, y)) if a <= y => Some((x, y.max(b))),
                Some((x, y)) => {
                    total = total.saturating_add(y.duration_since(x));
                    Some((a, b))
                }
                None => Some((a, b)),
            };
        }
        if let Some((x, y)) = cur {
            total = total.saturating_add(y.duration_since(x));
        }
        total
    }
}

#[cfg(test)]
pub(crate) mod tests;
