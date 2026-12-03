// SPDX-License-Identifier: AGPL-3.0-or-later
//! The activity of a change (R-3.3.95, R-3.3.96; decision
//! 2026-11-30-activity-is-computed-per-change-from-its-two-versions-cached): what a history record
//! did to the tasks of its note, as events, from its before- and after-version, and the per-day
//! cache of those events in `.allmend/local/activity/`.
//!
//! The events are a pure function of a record and its two versions ([`events`]), so the cache is
//! derived: a line that can't be read, or that names other versions or older rules, is computed
//! again, and deleting the folder costs only time.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::{ChangeId, ChangeRecord, ClaimAction, ClaimNote};
use crate::format::ParsedNote;
use crate::merge::{NoteVersion, match_versions};
use crate::model::fold::eq_folded;
use crate::model::{KnownKey, Task, TaskStatus};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, Fs};

/// The activity cache's folder (R-3.3.96).
pub const ACTIVITY_DIR: &str = concat!(vault_dir!(), "/local/activity");

/// The version of R-3.3.95's rules. Raised whenever they change, so every cached line is
/// computed again.
pub const RULES_VERSION: u32 = 2;

/// What a change did to one task (R-3.3.95).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// The task is new in the note.
    Created,
    /// The task is gone from the note.
    Removed,
    /// Its checkbox became done.
    Completed,
    /// Its checkbox became open again.
    Reopened,
    /// Its checkbox became cancelled.
    Cancelled,
    /// Its `@status` changed; the value is the new one, or none.
    Status,
    /// An `@assign` handle was added; the value is the handle.
    Assigned,
    /// An `@assign` handle was taken off; the value is the handle.
    Unassigned,
    /// A `@blocked-by` value was added.
    BlockerAdded,
    /// A `@blocked-by` value was taken off.
    BlockerRemoved,
    /// Its `@due` changed; the value is the new one as written, or none.
    Due,
    /// Its Outcome appeared or changed.
    Outcome,
    /// Bullets were added to its `Context:` list (R-3.1.72); they are in [`TaskEvent::context`].
    Context,
    /// Its lines changed in a way no other event names.
    Edited,
    /// The record claimed it (R-3.3.79).
    Claimed,
    /// The record released it (R-3.3.79).
    Released,
}

/// One event of a change's activity (R-3.3.95).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskEvent {
    /// What happened.
    pub kind: EventKind,
    /// The task's `@id`, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// The task's title as of the version that has it.
    pub title: String,
    /// The new status, due date or the handle, by kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// For a blocker event, the `@blocked-by` value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocker: Option<String>,
    /// For a `context` event, the added bullets' texts, in written order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<String>,
}

impl TaskEvent {
    fn new(kind: EventKind, task: &Task, title: &str) -> Self {
        Self {
            kind,
            task: task.id().map(|id| id.as_str().to_owned()),
            title: title.to_owned(),
            value: None,
            blocker: None,
            context: Vec::new(),
        }
    }

    fn with_value(mut self, value: Option<&str>) -> Self {
        self.value = value.map(str::to_owned);
        self
    }

    fn with_blocker(mut self, blocker: &str) -> Self {
        self.blocker = Some(blocker.to_owned());
        self
    }

    fn with_context(mut self, context: Vec<String>) -> Self {
        self.context = context;
        self
    }
}

/// One version of the file a record changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version<'a> {
    /// The file did not exist.
    Absent,
    /// Its text.
    Text(&'a str),
    /// It existed, but can't be read (its blob is missing).
    Unknown,
}

/// The events of a change to the file at `path` from `before` to `after` (R-3.3.95), with its
/// claim note's event first.
#[must_use]
pub fn events(
    path: &VaultPath,
    before: Version<'_>,
    after: Version<'_>,
    claim: Option<&ClaimNote>,
) -> Vec<TaskEvent> {
    let (b, a) = if path.is_markdown() {
        (parse_version(path, before), parse_version(path, after))
    } else {
        (None, None)
    };
    events_between(b.as_ref(), a.as_ref(), claim)
}

/// The events between two parsed versions (`None`: can't be read, or not a note), the claim's
/// first; what [`events`] and the cache both compute with.
fn events_between(
    before: Option<&NoteVersion<'_>>,
    after: Option<&NoteVersion<'_>>,
    claim: Option<&ClaimNote>,
) -> Vec<TaskEvent> {
    let mut out = Vec::new();
    let pair = before.zip(after);
    if let Some(note) = claim {
        let id = note.task.as_str();
        let title = pair
            .and_then(|(b, a)| {
                [a.note(), b.note()]
                    .into_iter()
                    .find_map(|n| {
                        n.tasks
                            .iter()
                            .find(|t| t.id().is_some_and(|i| i.as_str() == id))
                    })
                    .map(|t| t.title.clone())
            })
            .unwrap_or_default();
        out.push(TaskEvent {
            kind: match note.action {
                ClaimAction::Claim => EventKind::Claimed,
                ClaimAction::Release => EventKind::Released,
            },
            task: Some(id.to_owned()),
            title,
            value: None,
            blocker: None,
            context: Vec::new(),
        });
    }
    let Some((b, a)) = pair else {
        return out;
    };
    let matched = match_versions(b, a);
    let (bn, an) = (b.note(), a.note());
    let mut seen = vec![false; bn.tasks.len()];
    for (i, task) in an.tasks.iter().enumerate() {
        match matched.get(i).copied().flatten() {
            Some(j) => {
                seen[j] = true;
                changed(
                    Side {
                        note: bn,
                        src: b.src(),
                        index: j,
                    },
                    Side {
                        note: an,
                        src: a.src(),
                        index: i,
                    },
                    &mut out,
                );
            }
            None => created(an, i, task, &mut out),
        }
    }
    for (j, task) in bn.tasks.iter().enumerate() {
        if !seen[j] {
            out.push(TaskEvent::new(EventKind::Removed, task, &task.title));
        }
    }
    out
}

/// One task in one version of a note.
#[derive(Clone, Copy)]
struct Side<'a> {
    note: &'a ParsedNote,
    src: &'a str,
    index: usize,
}

impl<'a> Side<'a> {
    fn task(self) -> &'a Task {
        &self.note.tasks[self.index]
    }

    /// The task line's text, without its terminator.
    fn line(self) -> &'a str {
        let at = usize::try_from(self.task().location.line)
            .ok()
            .and_then(|n| self.note.lines().get(n.wrapping_sub(1)));
        at.and_then(|l| self.src.get(l.start..l.content_end))
            .unwrap_or_default()
    }

    fn description(self) -> impl Iterator<Item = &'a str> {
        self.task().description.iter().map(|d| d.text.as_str())
    }

    fn outcome(self) -> Option<String> {
        self.note.outcome(self.index).map(|o| o.text)
    }

    /// The task's `Context:` entries (R-3.1.72), none without a list.
    fn context(self) -> Vec<String> {
        self.note
            .context(self.index)
            .map_or_else(Vec::new, |c| c.entries())
    }
}

/// The task's `@due` as written, trimmed: the first one with a value.
fn due(task: &Task) -> Option<&str> {
    task.tokens_with(KnownKey::Due.as_str())
        .filter_map(|t| t.value.as_deref().map(str::trim))
        .find(|v| !v.is_empty())
}

/// Whether two `@assign` handles name the same assignee: an agent's name in any letter case
/// (R-3.3.88), anyone else exactly.
fn same_handle(a: &str, b: &str) -> bool {
    match (agent_name(a), agent_name(b)) {
        (Some(x), Some(y)) => eq_folded(x, y),
        (None, None) => a == b,
        _ => false,
    }
}

/// The agent an `agent:` handle names, the prefix in any letter case.
fn agent_name(handle: &str) -> Option<&str> {
    let (prefix, name) = (handle.get(..6)?, handle.get(6..)?);
    prefix.eq_ignore_ascii_case("agent:").then_some(name)
}

/// The events of a task the after-version added: `created`, then what it carries.
fn created(note: &ParsedNote, index: usize, task: &Task, out: &mut Vec<TaskEvent>) {
    let title = task.title.as_str();
    out.push(TaskEvent::new(EventKind::Created, task, title));
    match task.status {
        TaskStatus::Done => out.push(TaskEvent::new(EventKind::Completed, task, title)),
        TaskStatus::Cancelled => out.push(TaskEvent::new(EventKind::Cancelled, task, title)),
        TaskStatus::Open => {}
    }
    for a in task.assignees() {
        out.push(TaskEvent::new(EventKind::Assigned, task, title).with_value(Some(a)));
    }
    for b in task.blocked_by() {
        out.push(TaskEvent::new(EventKind::BlockerAdded, task, title).with_blocker(b));
    }
    if let Some(d) = due(task) {
        out.push(TaskEvent::new(EventKind::Due, task, title).with_value(Some(d)));
    }
    if note.outcome(index).is_some() {
        out.push(TaskEvent::new(EventKind::Outcome, task, title));
    }
    let context = note.context(index).map_or_else(Vec::new, |c| c.entries());
    if !context.is_empty() {
        out.push(TaskEvent::new(EventKind::Context, task, title).with_context(context));
    }
}

/// The events of a task both versions have.
fn changed(before: Side<'_>, after: Side<'_>, out: &mut Vec<TaskEvent>) {
    // A task whose line and description are as they were can't have changed (every field below
    // is read from them): most tasks of a change, skipped without reading a field.
    let same_lines = before.line() == after.line() && before.description().eq(after.description());
    if same_lines {
        return;
    }
    let (b, a) = (before.task(), after.task());
    let title = a.title.as_str();
    let start = out.len();
    if b.status != a.status {
        let kind = match a.status {
            TaskStatus::Done => EventKind::Completed,
            TaskStatus::Open => EventKind::Reopened,
            TaskStatus::Cancelled => EventKind::Cancelled,
        };
        out.push(TaskEvent::new(kind, a, title));
    }
    // Statuses are the same name in any letter case (R-3.1.65).
    let same_status = match (b.status_token(), a.status_token()) {
        (Some(x), Some(y)) => eq_folded(x, y),
        (x, y) => x == y,
    };
    if !same_status {
        out.push(TaskEvent::new(EventKind::Status, a, title).with_value(a.status_token()));
    }
    let (ba, aa) = (b.assignees(), a.assignees());
    for h in aa.iter().filter(|h| !ba.iter().any(|x| same_handle(x, h))) {
        out.push(TaskEvent::new(EventKind::Assigned, a, title).with_value(Some(h)));
    }
    for h in ba.iter().filter(|h| !aa.iter().any(|x| same_handle(x, h))) {
        out.push(TaskEvent::new(EventKind::Unassigned, a, title).with_value(Some(h)));
    }
    let (bb, ab) = (b.blocked_by(), a.blocked_by());
    for x in ab.iter().filter(|x| !bb.contains(x)) {
        out.push(TaskEvent::new(EventKind::BlockerAdded, a, title).with_blocker(x));
    }
    for x in bb.iter().filter(|x| !ab.contains(x)) {
        out.push(TaskEvent::new(EventKind::BlockerRemoved, a, title).with_blocker(x));
    }
    if due(b) != due(a) {
        out.push(TaskEvent::new(EventKind::Due, a, title).with_value(due(a)));
    }
    let outcome = after.outcome();
    if outcome.is_some() && outcome != before.outcome() {
        out.push(TaskEvent::new(EventKind::Outcome, a, title));
    }
    let had = before.context();
    let added: Vec<String> = after
        .context()
        .into_iter()
        .filter(|e| !had.contains(e))
        .collect();
    if !added.is_empty() {
        out.push(TaskEvent::new(EventKind::Context, a, title).with_context(added));
    }
    if out.len() == start {
        out.push(TaskEvent::new(EventKind::Edited, a, title));
    }
}

/// The UTC day of a record's time, as its cache file names it.
fn day_of(record: &ChangeRecord) -> String {
    record.time.strftime("%Y-%m-%d").to_string()
}

/// The cache file of `day`.
fn day_path(day: &str) -> Option<VaultPath> {
    VaultPath::new(&format!("{ACTIVITY_DIR}/{day}.jsonl")).ok()
}

/// One line of a day's cache file (R-3.3.96).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CacheLine {
    id: ChangeId,
    before: Option<ContentHash>,
    after: Option<ContentHash>,
    v: u32,
    events: Vec<TaskEvent>,
}

/// What a cache line is for: the record and its two versions.
type Key = (ChangeId, Option<ContentHash>, Option<ContentHash>);

fn key_of(record: &ChangeRecord) -> Key {
    (record.id.clone(), record.before, record.after)
}

/// The days' cache files read in this process, by day.
#[derive(Debug, Default)]
pub(super) struct ActivityCache {
    days: Mutex<HashMap<String, HashMap<Key, Vec<TaskEvent>>>>,
}

impl ActivityCache {
    fn days(&self) -> MutexGuard<'_, HashMap<String, HashMap<Key, Vec<TaskEvent>>>> {
        self.days.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The activity of each of `records`, in order (R-3.3.95), from the cache where it holds a
    /// line for the record's versions and the current rules, else computed from the versions
    /// `read` gives (`None`: the blob can't be read) and appended to the day's file. Errors
    /// reading or writing the cache only cost time.
    pub(super) fn activity(
        &self,
        fs: &dyn Fs,
        records: &[ChangeRecord],
        read: &mut dyn FnMut(&ContentHash) -> Option<String>,
    ) -> Vec<Vec<TaskEvent>> {
        let mut days = self.days();
        let mut out: Vec<Option<Vec<TaskEvent>>> = records
            .iter()
            .map(|r| {
                let day = day_of(r);
                days.entry(day.clone())
                    .or_insert_with(|| read_day(fs, &day))
                    .get(&key_of(r))
                    .cloned()
            })
            .collect();
        let missing: Vec<usize> = (0..records.len()).filter(|&i| out[i].is_none()).collect();
        let mut fresh: HashMap<String, String> = HashMap::new();
        for (i, events, cacheable) in compute_missing(records, &missing, read) {
            let record = &records[i];
            if !cacheable {
                // A version that couldn't be read this time may read later: not cached, so the
                // cache stays what computing again from history gives (R-3.3.95, R-3.3.96).
                out[i] = Some(events);
                continue;
            }
            let line = CacheLine {
                id: record.id.clone(),
                before: record.before,
                after: record.after,
                v: RULES_VERSION,
                events,
            };
            let day = day_of(record);
            if let Ok(mut text) = serde_json::to_string(&line) {
                text.push('\n');
                fresh.entry(day.clone()).or_default().push_str(&text);
            }
            days.entry(day)
                .or_default()
                .insert(key_of(record), line.events.clone());
            out[i] = Some(line.events);
        }
        drop(days);
        for (day, text) in fresh {
            if let Some(path) = day_path(&day) {
                // The cache is derived: a failed write costs a recomputation later, nothing else.
                let _ = fs.append(&path, text.as_bytes());
            }
        }
        out.into_iter().map(Option::unwrap_or_default).collect()
    }
}

/// The events of `records[i]` for each `i` of `missing`, and whether they may be cached: not
/// when a note's version couldn't be read. Each note's records are computed in time order, so a
/// version parsed as one change's after-version is the next one's before-version without parsing
/// it again (consecutive changes of a note share a version).
fn compute_missing(
    records: &[ChangeRecord],
    missing: &[usize],
    read: &mut dyn FnMut(&ContentHash) -> Option<String>,
) -> Vec<(usize, Vec<TaskEvent>, bool)> {
    let mut by_path: HashMap<&VaultPath, Vec<usize>> = HashMap::new();
    for &i in missing {
        by_path.entry(&records[i].path).or_default().push(i);
    }
    let mut out = Vec::with_capacity(missing.len());
    for (path, mut list) in by_path {
        list.sort_by(|&x, &y| {
            let (a, b) = (&records[x], &records[y]);
            a.time.cmp(&b.time).then_with(|| a.id.cmp(&b.id))
        });
        let markdown = path.is_markdown();
        // The texts first, owned here, so the parsed versions can borrow them.
        let mut text = |hash: Option<&ContentHash>| match hash {
            None => Read::Absent,
            Some(_) if !markdown => Read::Unknown,
            Some(h) => read(h).map_or(Read::Unknown, Read::Text),
        };
        let texts: Vec<(Read, Read)> = list
            .iter()
            .map(|&i| {
                (
                    text(records[i].before.as_ref()),
                    text(records[i].after.as_ref()),
                )
            })
            .collect();
        let mut prev: Option<(Option<&ContentHash>, NoteVersion<'_>)> = None;
        for (&i, (before, after)) in list.iter().zip(&texts) {
            let r = &records[i];
            let before = match prev.take() {
                Some((hash, v)) if hash == r.before.as_ref() => Some(v),
                _ => parse_version(path, before.as_version()),
            };
            let after = parse_version(path, after.as_version());
            // A note's version is unknown only when its blob couldn't be read.
            let cacheable = !markdown || (before.is_some() && after.is_some());
            out.push((
                i,
                events_between(before.as_ref(), after.as_ref(), r.claim.as_deref()),
                cacheable,
            ));
            prev = after.map(|v| (r.after.as_ref(), v));
        }
    }
    out
}

/// A version as read from history: the owned counterpart of [`Version`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// The file did not exist.
    Absent,
    /// Its text.
    Text(String),
    /// Its blob can't be read, or the file is no note.
    Unknown,
}

impl Read {
    /// Borrowed, as [`events`] takes it.
    #[must_use]
    pub fn as_version(&self) -> Version<'_> {
        match self {
            Self::Absent => Version::Absent,
            Self::Text(t) => Version::Text(t),
            Self::Unknown => Version::Unknown,
        }
    }
}

/// A version parsed: absent is the empty note; unreadable is `None`.
fn parse_version<'a>(path: &VaultPath, v: Version<'a>) -> Option<NoteVersion<'a>> {
    match v {
        Version::Absent => Some(NoteVersion::new(path, "")),
        Version::Text(text) => Some(NoteVersion::new(path, text)),
        Version::Unknown => None,
    }
}

/// The lines of a day's file that count (R-3.3.96): readable, and of the current rules.
fn read_day(fs: &dyn Fs, day: &str) -> HashMap<Key, Vec<TaskEvent>> {
    let mut out = HashMap::new();
    let Some(bytes) = day_path(day).and_then(|p| fs.read(&p).ok().flatten()) else {
        return out;
    };
    for line in bytes.split(|&b| b == b'\n') {
        if let Ok(l) = serde_json::from_slice::<CacheLine>(line)
            && l.v == RULES_VERSION
        {
            out.insert((l.id, l.before, l.after), l.events);
        }
    }
    out
}

#[cfg(test)]
mod tests;
