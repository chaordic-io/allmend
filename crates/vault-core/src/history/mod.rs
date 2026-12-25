// SPDX-License-Identifier: AGPL-3.0-or-later
//! The local change history: who changed which file, with the content before and after
//! (R-3.3.9 to R-3.3.12; docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md).
//!
//! History lives in `.allmend/local/history/` (never synced): `log.jsonl`, one JSON record per
//! change, appended under the vault's write lock, and `blobs/<sha256>`, the contents by hash.
//! The vault's write path ([`crate::vault::Vault`]) appends; this module reads, filters, groups
//! the records into the changes feed ([`feed`]) and compacts them ([`compact`]).

pub mod activity;
pub mod actor;
pub mod buckets;
pub mod compact;
pub mod feed;
pub mod overwrite;
pub mod scorecard;
pub mod tail;
pub mod versions;

pub use activity::{EventKind, TaskEvent};
pub use actor::{Actor, ActorError, ActorKind, AgentDetails, ModelError};
pub use buckets::{BUCKETS_PATH, Buckets, DayCounts};
pub use compact::{CompactReport, Retention, compact_records};
pub use feed::{FeedGroup, group_feed};
pub use overwrite::Overwritten;
pub use versions::{VERSION_WINDOW, same_author, version_runs};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::merge::{ConflictInfo, DroppedDuplicate, FieldResolution, MergeResult};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, Fs, FsError};

/// The history folder.
pub const HISTORY_DIR: &str = concat!(vault_dir!(), "/local/history");

/// The change log.
pub const LOG_PATH: &str = concat!(vault_dir!(), "/local/history/log.jsonl");

/// When compaction was last considered (R-3.3.12): an RFC 3339 time.
pub const COMPACTED_PATH: &str = concat!(vault_dir!(), "/local/history/compacted");

/// The blobs a compaction found no record refers to and has not removed yet (one hash per
/// line), written before it rewrites the log, so a removal that fails or never runs (the
/// process ends) is done by the next compaction (R-3.3.12).
pub const UNREFERENCED_PATH: &str = concat!(vault_dir!(), "/local/history/unreferenced");

/// How often [`History::compact_if_due`] considers compacting.
pub const COMPACT_EVERY: jiff::SignedDuration = jiff::SignedDuration::from_hours(24);

/// The folder of content blobs, each named by its SHA-256.
pub const BLOBS_DIR: &str = concat!(vault_dir!(), "/local/history/blobs");

/// A change's id: `c-`, 12 hex digits of the Unix time in milliseconds, then 10 random hex
/// digits, so ids sort roughly by time and two processes never pick the same one (R-3.3.9).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChangeId(String);

/// Why a string is not a change id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a change id")]
pub struct ChangeIdError(pub String);

impl ChangeId {
    /// A new id for a change at `time`, with `random` bits.
    #[must_use]
    pub fn new(time: Timestamp, random: u64) -> Self {
        let millis = u64::try_from(time.as_millisecond()).unwrap_or(0) & 0xffff_ffff_ffff;
        Self(format!("c-{millis:012x}{:010x}", random & 0xff_ffff_ffff))
    }

    /// Validates `s` as a change id: `c-` and 22 lowercase hex digits.
    ///
    /// # Errors
    /// The string has another form.
    pub fn parse(s: &str) -> Result<Self, ChangeIdError> {
        let ok = s.strip_prefix("c-").is_some_and(|body| {
            body.len() == 22
                && body
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(ChangeIdError(s.to_owned()))
        }
    }

    /// The id as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ChangeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for ChangeId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ChangeId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// What a change did to its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeOp {
    /// The file did not exist before.
    Create,
    /// The file's content changed.
    Modify,
    /// The file was removed.
    Delete,
    /// The file moved from [`ChangeRecord::from`] to [`ChangeRecord::path`], content unchanged.
    Rename,
}

impl ChangeOp {
    /// The op a content change from `before` to `after` is.
    #[must_use]
    pub fn between(before: Option<&ContentHash>, after: Option<&ContentHash>) -> Self {
        match (before, after) {
            (None, _) => Self::Create,
            (Some(_), None) => Self::Delete,
            (Some(_), Some(_)) => Self::Modify,
        }
    }
}

/// One change, as one line of `log.jsonl` (R-3.3.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRecord {
    /// The change's id.
    pub id: ChangeId,
    /// When it was made.
    #[serde(with = "timestamp_text")]
    pub time: Timestamp,
    /// Who made it.
    pub actor: Actor,
    /// What it did.
    pub op: ChangeOp,
    /// The file (for a rename, the new path).
    pub path: VaultPath,
    /// For a rename, the old path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<VaultPath>,
    /// The content's hash before (`None`: the file did not exist).
    pub before: Option<ContentHash>,
    /// The content's hash after (`None`: the file was removed).
    pub after: Option<ContentHash>,
    /// The change this one undid, if it is an undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes: Option<ChangeId>,
    /// The version (a record of this note) this change brought back, if it is a restore
    /// (R-3.3.9, R-3.10.41).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restores: Option<ChangeId>,
    /// How many changes compaction merged into this record (0: an original record).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub merged: u32,
    /// For a sync merge's write: the losing field values and the dropped recurrence
    /// duplicates (R-3.4.6, R-3.4.12; docs/decisions/2026-11-27-the-sync-merge-records-its-losing-values-in-history.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<Box<MergeNote>>,
    /// For a sync merge's write: each conflict callout it wrote, with the local text the
    /// callout stands against, so "Keep theirs" knows what to replace (R-3.4.24, R-3.6.24). A
    /// field of the record itself, not of `merge`: a version that does not know it keeps it in
    /// `extra` and never compacts the record, where a field inside `merge` would be dropped by
    /// its rewrite (R-3.3.12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<ConflictInfo>,
    /// For a claim or a release (R-3.10.30): the task, who claimed it for whom, and the
    /// instance, which only history keeps, never the task line (R-3.3.79).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<Box<ClaimNote>>,
    /// For an agent's write through the write path: its MCP client, the client's version and
    /// the model it stated (R-3.3.111; assumed 2026-12-02, not confirmed: the shape).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Box<AgentDetails>>,
    /// For a live co-editing session's write: everyone else whose typing went into it
    /// (`user:` actors, sorted), so the Changes feed names them beside the writer
    /// (R-3.6.177; docs/proposals/app-sync.md §Q16 (a)).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coauthors: Vec<Actor>,
    /// For a live co-editing session's write: the session's id, the same in every write of
    /// one session (whoever wrote it), so the Changes feed undoes a session as a whole
    /// (R-3.6.177, R-3.10.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Fields this version does not know (written by a newer one), kept as they are so a
    /// rewrite of the log never drops them (R-3.3.12).
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// The longest session id ([`Coauthorship::session`]).
pub const MAX_SESSION_ID: usize = 128;

/// The most co-authors one change names ([`Coauthorship::coauthors`]).
pub const MAX_COAUTHORS: usize = 64;

/// Who else wrote a change in a live co-editing session, and the session it was written in
/// (R-3.6.177; docs/proposals/app-sync.md §Q16 (a)): what a session's write records beside its
/// actor ([`ChangeRecord::coauthors`], [`ChangeRecord::session`]) and what its push carries.
/// Beside a session's people, a device's change that carries a held local agent's text merged
/// under it names that agent, `agent:<name>`, with no session (R-3.9.14, R-3.4.36): sessions
/// stay people-only, and an agent's own change names no agent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Coauthorship {
    /// The others whose typing went into the change: `user:` actors, and `agent:` ones whose
    /// text a merge took in, sorted, each once.
    pub coauthors: Vec<Actor>,
    /// The session's id.
    pub session: Option<String>,
}

/// Why a [`Coauthorship`] is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CoauthorshipError {
    /// A live session's co-author that is not a person (`user:<id>`), from
    /// [`Coauthorship::new`]: agents and devices never join a session.
    #[error("a co-author in a live session is a person, user:<id>; agents never join a session")]
    NotAPerson,
    /// A co-author that is neither a person (`user:<id>`) nor an agent (`agent:<name>`), from
    /// [`Coauthorship::with_agents`]: devices, the app and other programs are never co-authors.
    #[error("a co-author is a person, user:<id>, or an agent a merge took in, agent:<name>")]
    NotAPersonOrAgent,
    /// An agent named as a co-author of an agent's change: only a person's or a device's change
    /// names the agent whose text it carries (R-3.9.14).
    #[error("an agent's change names no agent as its co-author")]
    AgentOnAgent,
    /// More co-authors than [`MAX_COAUTHORS`].
    #[error("at most 64 co-authors")]
    TooMany,
    /// People as co-authors without the session they wrote in.
    #[error("co-authors who are people need the session they wrote in")]
    NoSession,
    /// A session id that is not 1 to 128 of `A-Z a-z 0-9 . _ : -`.
    #[error("a session id is 1 to 128 of A-Z, a-z, 0-9, '.', '_', ':' and '-'")]
    BadSession,
}

impl Coauthorship {
    /// A live session's credit: `coauthors`, people only (sorted, each once, `actor` left out:
    /// the writer is never their own co-author), in `session` (R-3.6.177).
    ///
    /// # Errors
    /// [`CoauthorshipError`]: a co-author that is not a person, too many, co-authors without
    /// a session, or a session id of another form.
    pub fn new(
        actor: Option<&Actor>,
        coauthors: Vec<Actor>,
        session: Option<String>,
    ) -> Result<Self, CoauthorshipError> {
        if coauthors
            .iter()
            .any(|c| !matches!(c, Actor::User(_)) && Some(c) != actor)
        {
            return Err(CoauthorshipError::NotAPerson);
        }
        Self::with_agents(actor, coauthors, session)
    }

    /// The credit a change may carry (R-3.6.177, R-3.9.14): a session's people, as
    /// [`Coauthorship::new`] has them, and beside them the agents whose text a merge took in,
    /// `agent:<name>`, which need no session (a device's change that carries a held agent's
    /// text merged under it, R-3.4.36). Sorted, people first, each once, `actor` left out.
    /// Sessions stay people-only: a live session's write is made with [`Coauthorship::new`].
    ///
    /// # Errors
    /// [`CoauthorshipError`]: a co-author that is neither a person nor an agent, an agent named
    /// on an agent's change, too many, people without a session, or a session id of another
    /// form.
    pub fn with_agents(
        actor: Option<&Actor>,
        mut coauthors: Vec<Actor>,
        session: Option<String>,
    ) -> Result<Self, CoauthorshipError> {
        coauthors.sort();
        coauthors.dedup();
        coauthors.retain(|c| Some(c) != actor);
        if coauthors
            .iter()
            .any(|c| !matches!(c, Actor::User(_) | Actor::Agent(_)))
        {
            return Err(CoauthorshipError::NotAPersonOrAgent);
        }
        if matches!(actor, Some(Actor::Agent(_)))
            && coauthors.iter().any(|c| matches!(c, Actor::Agent(_)))
        {
            return Err(CoauthorshipError::AgentOnAgent);
        }
        if coauthors.len() > MAX_COAUTHORS {
            return Err(CoauthorshipError::TooMany);
        }
        if coauthors.iter().any(|c| matches!(c, Actor::User(_))) && session.is_none() {
            return Err(CoauthorshipError::NoSession);
        }
        if session.as_deref().is_some_and(|s| !valid_session_id(s)) {
            return Err(CoauthorshipError::BadSession);
        }
        Ok(Self { coauthors, session })
    }

    /// Whether it names no co-author and no session (a write outside any session).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.coauthors.is_empty() && self.session.is_none()
    }

    /// What `record` carries.
    #[must_use]
    pub fn of(record: &ChangeRecord) -> Self {
        Self {
            coauthors: record.coauthors.clone(),
            session: record.session.clone(),
        }
    }
}

/// Whether `id` is a session id: 1 to [`MAX_SESSION_ID`] of `A-Z a-z 0-9 . _ : -` (the
/// characters of a client change id, R-3.9.13, so it travels in a push as it is).
#[must_use]
pub fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_SESSION_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:_-".contains(&b))
}

/// Whether a [`ClaimNote`] records a claim or its release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaimAction {
    /// The task was claimed.
    Claim,
    /// The claim was released.
    Release,
}

/// What a claim or a release wrote into history (R-3.3.79, R-3.10.30): the instance of an
/// agent exists only here, so a re-claim by the same instance is told from one by another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimNote {
    /// The task's `@id`.
    pub task: crate::ids::TaskId,
    /// Claim or release.
    pub action: ClaimAction,
    /// For a claim, whom it was for (`agent:claude`, `sam`); `None` for a person without a
    /// handle (the local app). For a release, who released it, the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The agent's instance (from `--instance`, else one per session).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// For a claim: whether it added `by` to the task's `@assign` (the `unassigned` mode, a
    /// person taking a task), so a release takes off only what the claim put on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub assigned: bool,
}

/// What a sync merge decided that the merged file no longer shows (R-3.4.6, R-3.4.12, E13): the
/// task fields a winner rule decided, with the losing values, and the recurrence duplicates it
/// dropped, with their text. The conflict callouts it wrote are the record's own
/// [`ChangeRecord::conflicts`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeNote {
    /// The fields a winner rule decided.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolutions: Vec<FieldResolution>,
    /// The duplicates dropped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped_duplicates: Vec<DroppedDuplicate>,
    /// Fields this version does not know (written by a newer one), kept as they are; a record
    /// whose note has any is never compacted (R-3.3.12).
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl MergeNote {
    /// What a merge's history record keeps of `merged` (R-3.4.24).
    #[must_use]
    pub fn of(merged: &MergeResult) -> Self {
        Self {
            resolutions: merged.resolutions.clone(),
            dropped_duplicates: merged.dropped_duplicates.clone(),
            extra: BTreeMap::new(),
        }
    }

    /// Whether the merge decided nothing worth recording.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.resolutions.is_empty() && self.dropped_duplicates.is_empty() && self.extra.is_empty()
    }

    /// Adds `other`'s decisions after these (compaction, R-3.3.12).
    pub fn extend(&mut self, other: &Self) {
        self.resolutions.extend(other.resolutions.iter().cloned());
        self.dropped_duplicates
            .extend(other.dropped_duplicates.iter().cloned());
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if passes a reference
fn is_zero(n: &u32) -> bool {
    *n == 0
}

mod timestamp_text {
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(t: &Timestamp, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(t)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Timestamp, D::Error> {
        let text = String::deserialize(d)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
impl ChangeRecord {
    /// For tests: `actor`'s whole-note write of `path` from `before` to `after` at `time`, the
    /// `seq`th of that instant.
    pub(crate) fn test_write(
        time: Timestamp,
        seq: u64,
        actor: Actor,
        path: VaultPath,
        before: Option<ContentHash>,
        after: ContentHash,
    ) -> Self {
        Self {
            id: ChangeId::new(time, seq),
            time,
            actor,
            op: ChangeOp::between(before.as_ref(), Some(&after)),
            path,
            from: None,
            before,
            after: Some(after),
            undoes: None,
            restores: None,
            merged: 0,
            merge: None,
            conflicts: Vec::new(),
            claim: None,
            agent: None,
            coauthors: Vec::new(),
            session: None,
            extra: BTreeMap::new(),
        }
    }
}

impl ChangeRecord {
    /// The record as one log line, ending in `\n` (R-3.3.9).
    #[must_use]
    pub fn to_line(&self) -> String {
        // Serialising plain data with string keys cannot fail.
        let mut line = serde_json::to_string(self).unwrap_or_default();
        line.push('\n');
        line
    }

    /// Whether the change touched `path` (as its file or a rename's old path).
    #[must_use]
    pub fn touches(&self, path: &VaultPath) -> bool {
        self.path == *path || self.from.as_ref() == Some(path)
    }
}

/// The records in a log's bytes, how many bytes were complete lines, and how many complete lines
/// could not be read (R-3.3.9). A last line without `\n` is still being written and is left for
/// the next read.
#[must_use]
pub fn parse_log(bytes: &[u8]) -> (Vec<ChangeRecord>, usize, usize) {
    let (lines, consumed) = parse_lines(bytes);
    let mut records = Vec::new();
    let mut corrupt = 0;
    for line in lines {
        match line {
            LogLine::Record(record) => records.push(*record),
            LogLine::Unreadable(_) => corrupt += 1,
        }
    }
    (records, consumed, corrupt)
}

/// One complete, non-blank line of the log.
enum LogLine<'a> {
    /// A record this version reads.
    Record(Box<ChangeRecord>),
    /// A line it cannot read (a newer version's record, or damage), without its `\n`.
    Unreadable(&'a [u8]),
}

/// The complete lines of a log's bytes, and how many bytes they took.
fn parse_lines(bytes: &[u8]) -> (Vec<LogLine<'_>>, usize) {
    let mut lines = Vec::new();
    let mut consumed = 0;
    while let Some(len) = bytes[consumed..].iter().position(|&b| b == b'\n') {
        let line = &bytes[consumed..consumed + len];
        consumed += len + 1;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        lines.push(match serde_json::from_slice::<ChangeRecord>(line) {
            Ok(record) => LogLine::Record(Box::new(record)),
            Err(_) => LogLine::Unreadable(line),
        });
    }
    (lines, consumed)
}

/// The content hashes an unreadable line names as `before` or `after`, as far as it is JSON, so
/// compaction keeps the blobs a newer version's record needs.
fn hashes_named(line: &[u8]) -> Vec<ContentHash> {
    let Ok(serde_json::Value::Object(fields)) = serde_json::from_slice(line) else {
        return Vec::new();
    };
    ["before", "after"]
        .into_iter()
        .filter_map(|k| fields.get(k)?.as_str()?.parse().ok())
        .collect()
}

/// What [`History::claims_after`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimsRead {
    /// The tasks the claim notes read name.
    pub tasks: Vec<crate::ids::TaskId>,
    /// How many records there are.
    pub seen: usize,
    /// The newest record's id.
    pub last: Option<ChangeId>,
}

/// Where the note a record wrote is now ([`History::note_now`], R-3.3.79, R-3.10.32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteNow {
    /// At this path: the record's own, or the one the note was renamed or moved to since.
    At(VaultPath),
    /// A later record removed it, and nothing wrote the note again since.
    Deleted,
}

/// Where the note at `path` as of `records[at]` is now ([`History::note_now`]): one forward
/// pass over the records after it. Shared with [`overwrite::OverwriteScan::note_now`], which
/// reads a log it indexed once.
fn note_now_from(records: &[ChangeRecord], at: usize, path: &VaultPath) -> NoteNow {
    let mut name = path;
    let mut deleted = records[at].after.is_none();
    let mut since = false;
    for record in &records[at + 1..] {
        if !deleted && record.from.as_ref() == Some(name) {
            name = &record.path;
        } else if record.path == *name {
            since = true;
            if record.from.is_some() {
                // Another file moved onto the path the removed note had.
                deleted = true;
                break;
            }
            deleted = record.after.is_none();
        }
    }
    if deleted && since {
        NoteNow::Deleted
    } else {
        NoteNow::At(name.clone())
    }
}

/// Which records [`History::list`] returns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeFilter {
    /// Only changes at or after this time.
    pub since: Option<Timestamp>,
    /// Only changes by this actor.
    pub actor: Option<Actor>,
    /// Only changes that touched this path.
    pub path: Option<VaultPath>,
}

impl ChangeFilter {
    /// Whether `record` passes the filter. An agent is every spelling of its name, its case
    /// folded as claims fold it (`agent:Claude` is `agent:claude`, R-3.3.88; review question
    /// vault-core-session#2, assumed 2026-11-30, not confirmed); any other actor matches exactly.
    #[must_use]
    pub fn matches(&self, record: &ChangeRecord) -> bool {
        self.since.is_none_or(|t| record.time >= t)
            && self
                .actor
                .as_ref()
                .is_none_or(|a| match (a, &record.actor) {
                    (Actor::Agent(want), Actor::Agent(got)) => {
                        crate::model::fold::eq_folded(want, got)
                    }
                    _ => record.actor == *a,
                })
            && self.path.as_ref().is_none_or(|p| record.touches(p))
    }
}

#[derive(Debug, Default)]
struct LogState {
    records: Vec<ChangeRecord>,
    /// Bytes of the log read so far (complete lines only).
    offset: u64,
    /// The last complete line read, to notice when another process rewrote the log.
    tail: Vec<u8>,
    corrupt: usize,
    /// The newest known content hash per path (`None`: removed).
    latest: HashMap<VaultPath, Option<ContentHash>>,
    /// Each change's position in `records` (the first, should an id repeat), so a lookup by id
    /// is not a scan of the whole log.
    by_id: HashMap<ChangeId, usize>,
    /// The position of the last record touching each path (its `path` or `from`).
    last_touching: HashMap<VaultPath, usize>,
    /// Every agent that made a change, with the time of its newest one ([`History::agents`]),
    /// kept as records come in, so the Agents listing after each change reads no whole log.
    agents: BTreeMap<String, Timestamp>,
}

impl LogState {
    fn absorb(&mut self, records: Vec<ChangeRecord>) {
        for (i, record) in records.iter().enumerate() {
            let at = self.records.len() + i;
            if let Some(from) = &record.from {
                self.latest.insert(from.clone(), None);
                self.last_touching.insert(from.clone(), at);
            }
            self.latest.insert(record.path.clone(), record.after);
            self.last_touching.insert(record.path.clone(), at);
            self.by_id.entry(record.id.clone()).or_insert(at);
            if let Actor::Agent(name) = &record.actor {
                let newest = self.agents.entry(name.clone()).or_insert(record.time);
                *newest = (*newest).max(record.time);
            }
        }
        self.records.extend(records);
    }
}

/// How many records the buckets absorb at a time (their versions' texts are held per part).
const ABSORB_PART: usize = 5_000;
/// [`BUCKETS_PATH`] is written again once this many records were absorbed since it last was
/// (and on the first absorb after reading it, and before compaction): it is derived, so what
/// is not yet written is absorbed again from the log by the next process.
const SAVE_EVERY: usize = 200;
/// How many calls of [`History::buckets`] may find a version's blob unreadable before it is
/// taken as gone for good (no text, as a pruned blob) and absorbing goes on past its record: a
/// blob that never becomes readable (wrong permissions, a placeholder that never downloads, a
/// bad sector) must not hold the stats back for good.
const READ_ATTEMPTS: u32 = 3;

/// The buckets as held in memory: shared with the callers (copied only when absorbing while a
/// caller still holds them), with how many records were absorbed since they were last written,
/// and how many calls in a row found each version unreadable that held absorbing back.
struct HeldBuckets {
    buckets: Arc<Buckets>,
    unsaved: usize,
    saved: bool,
    read_failures: HashMap<ContentHash, u32>,
}

/// Counts one more call that could not read each of `failed` (versions the buckets wait for):
/// a version that reaches [`READ_ATTEMPTS`] is taken as gone from then on, logged once as a
/// warning (a degraded store, E9; the hash names no file and no content). Counts of versions
/// that were read this time are dropped, so only calls in a row count.
fn count_read_failures(counts: &mut HashMap<ContentHash, u32>, failed: &HashSet<ContentHash>) {
    counts.retain(|hash, n| failed.contains(hash) || *n >= READ_ATTEMPTS);
    for hash in failed {
        let n = counts.entry(*hash).or_insert(0);
        *n = n.saturating_add(1);
        if *n == READ_ATTEMPTS {
            tracing::warn!(
                version = %hash,
                attempts = READ_ATTEMPTS,
                "a history version could not be read, the stats count it as gone"
            );
        }
    }
}

/// The history of one vault: reads the log incrementally and keeps the blobs (R-3.3.9).
pub struct History {
    fs: Arc<dyn Fs>,
    state: Mutex<LogState>,
    activity: activity::ActivityCache,
    /// The daily buckets as last brought up to date (R-3.2.39), once read.
    buckets: Mutex<Option<HeldBuckets>>,
}

impl fmt::Debug for History {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("History").finish_non_exhaustive()
    }
}

fn fixed(path: &str) -> VaultPath {
    // The history paths are constants that are valid vault paths.
    VaultPath::new(path).unwrap_or_else(|_| unreachable!())
}

/// The log's path.
#[must_use]
pub fn log_path() -> VaultPath {
    fixed(LOG_PATH)
}

/// A blob's path.
#[must_use]
pub fn blob_path(hash: &ContentHash) -> VaultPath {
    fixed(&format!("{BLOBS_DIR}/{hash}"))
}

impl History {
    /// The history kept on `fs`. Nothing is read until it is first needed.
    #[must_use]
    pub fn new(fs: Arc<dyn Fs>) -> Self {
        Self {
            fs,
            state: Mutex::new(LogState::default()),
            activity: activity::ActivityCache::default(),
            buckets: Mutex::new(None),
        }
    }

    fn state(&self) -> MutexGuard<'_, LogState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads what was appended to the log since the last read, by any process. If another
    /// process rewrote the log (compaction), reads it again from the start.
    ///
    /// # Errors
    /// Storage errors.
    pub fn refresh(&self) -> Result<(), FsError> {
        if self.refresh_log()? {
            // Another process may have compacted the log past the buckets held here; it brought
            // [`BUCKETS_PATH`] up to date first, so read them from there again (R-3.2.39).
            *self.buckets.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        Ok(())
    }

    /// [`History::refresh`] of the log alone; whether the log was rewritten or removed since it
    /// was last read.
    fn refresh_log(&self) -> Result<bool, FsError> {
        let mut state = self.state();
        let tail_len = state.tail.len() as u64;
        let start = state.offset.saturating_sub(tail_len);
        let Some(bytes) = self.fs.read_from(&log_path(), start)? else {
            let had = state.offset > 0;
            *state = LogState::default();
            return Ok(had);
        };
        let (rest, base) = if bytes.starts_with(&state.tail) {
            (&bytes[state.tail.len()..], state.offset)
        } else {
            // Rewritten underneath us: start over.
            *state = LogState::default();
            return self.reload(state).map(|()| true);
        };
        let (records, consumed, corrupt) = parse_log(rest);
        if consumed > 0 {
            state.tail = last_line(&rest[..consumed]).to_vec();
        }
        state.offset = base + consumed as u64;
        state.corrupt += corrupt;
        state.absorb(records);
        Ok(false)
    }

    fn reload(&self, mut state: MutexGuard<'_, LogState>) -> Result<(), FsError> {
        let bytes = self.fs.read(&log_path())?.unwrap_or_default();
        let (records, consumed, corrupt) = parse_log(&bytes);
        state.tail = last_line(&bytes[..consumed]).to_vec();
        state.offset = consumed as u64;
        state.corrupt = corrupt;
        state.absorb(records);
        Ok(())
    }

    /// Every record, oldest first, after a [`History::refresh`].
    ///
    /// # Errors
    /// Storage errors.
    pub fn records(&self) -> Result<Vec<ChangeRecord>, FsError> {
        self.refresh()?;
        Ok(self.state().records.clone())
    }

    /// The activity of each of `records`, in order (R-3.3.95, R-3.3.96): from the cache in
    /// `.allmend/local/activity/` where it holds, else computed from the records' versions and
    /// cached, each version read once. A version whose blob can't be read gives no task events;
    /// nothing here fails.
    #[must_use]
    pub fn activity(&self, records: &[ChangeRecord]) -> Vec<Vec<TaskEvent>> {
        let mut read: HashMap<ContentHash, Option<String>> = HashMap::new();
        self.activity_reading(records, &mut |hash| {
            read.entry(*hash)
                .or_insert_with(|| self.text_of(hash))
                .clone()
        })
    }

    /// [`History::activity`], reading versions through `read` (the Changes feed's page shares
    /// one scan, so each version is read once, R-3.3.81).
    #[must_use]
    pub fn activity_reading(
        &self,
        records: &[ChangeRecord],
        read: &mut dyn FnMut(&ContentHash) -> Option<String>,
    ) -> Vec<Vec<TaskEvent>> {
        self.activity.activity(self.fs.as_ref(), records, read)
    }

    /// The text of version `hash`, decoded as the overwrite scan decodes it; `None` when its
    /// blob can't be read.
    fn text_of(&self, hash: &ContentHash) -> Option<String> {
        self.text_result(hash).ok().flatten()
    }

    /// [`History::text_of`], telling a blob that is gone (`Ok(None)`) from one that could not
    /// be read this time (an error).
    fn text_result(&self, hash: &ContentHash) -> Result<Option<String>, FsError> {
        Ok(self
            .blob(hash)?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
    }

    /// [`History::text_result`] through `texts`, which keeps what was read (never an error).
    fn text_kept(
        &self,
        texts: &mut HashMap<ContentHash, Option<String>>,
        hash: &ContentHash,
    ) -> Result<Option<String>, FsError> {
        if let Some(t) = texts.get(hash) {
            return Ok(t.clone());
        }
        let t = self.text_result(hash)?;
        texts.insert(*hash, t.clone());
        Ok(t)
    }

    /// [`History::text_kept`] for the buckets: a version `failures` counts [`READ_ATTEMPTS`]
    /// calls for is gone (`Ok(None)`), and one that can't be read this time is added to
    /// `failed`.
    fn text_held(
        &self,
        texts: &mut HashMap<ContentHash, Option<String>>,
        failures: &HashMap<ContentHash, u32>,
        failed: &mut HashSet<ContentHash>,
        hash: &ContentHash,
    ) -> Result<Option<String>, FsError> {
        if failures.get(hash).is_some_and(|&n| n >= READ_ATTEMPTS) {
            return Ok(None);
        }
        self.text_kept(texts, hash).inspect_err(|_| {
            failed.insert(*hash);
        })
    }

    /// The daily buckets (R-3.2.39), brought up to date with the records added since they were
    /// last: their events counted, except in the notes `hidden` names (a template's or a
    /// procedure's, R-3.1.75, R-3.1.77; `templates` is the templates folder they are found by),
    /// and written to [`BUCKETS_PATH`] now and then ([`SAVE_EVERY`]). A failed write leaves
    /// them in memory only: they are derived, and a later call writes them again. A version
    /// that can't be read this time stops the absorbing at its record, which the next call
    /// tries again; after [`READ_ATTEMPTS`] calls that could not read it, it counts as gone
    /// (no text) and absorbing goes on past it, with one warning logged.
    ///
    /// # Errors
    /// Storage errors reading the log.
    pub fn buckets(
        &self,
        templates: &str,
        hidden: &dyn Fn(&VaultPath) -> bool,
    ) -> Result<Arc<Buckets>, FsError> {
        self.buckets_saving(templates, hidden, false)
    }

    /// [`History::buckets`]; `save` writes [`BUCKETS_PATH`] whenever anything absorbed is not
    /// written yet.
    fn buckets_saving(
        &self,
        templates: &str,
        hidden: &dyn Fn(&VaultPath) -> bool,
        save: bool,
    ) -> Result<Arc<Buckets>, FsError> {
        self.refresh()?;
        let mut held = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let HeldBuckets {
            buckets: mut b,
            mut unsaved,
            mut saved,
            mut read_failures,
        } = match held.take() {
            Some(h) => h,
            None => HeldBuckets {
                buckets: Arc::new(
                    self.fs
                        .read(&fixed(BUCKETS_PATH))?
                        .and_then(|bytes| Buckets::from_bytes(&bytes))
                        .unwrap_or_default(),
                ),
                unsaved: 0,
                saved: false,
                read_failures: HashMap::new(),
            },
        };
        let new: Vec<ChangeRecord> = {
            let state = self.state();
            let at = b
                .through
                .as_ref()
                .and_then(|m| state.by_id.get(&m.id).copied());
            let start = b.start_in(&state.records, at);
            state.records.get(start..).unwrap_or_default().to_vec()
        };
        if b.templates != templates {
            templates.clone_into(&mut Arc::make_mut(&mut b).templates);
        }
        let mut absorbed = 0;
        if !new.is_empty() {
            let record_of = |id: &ChangeId| {
                let state = self.state();
                state
                    .by_id
                    .get(id)
                    .and_then(|&i| state.records.get(i))
                    .map(|r| (r.actor.clone(), r.agent.as_deref().cloned(), r.time))
            };
            let bm = Arc::make_mut(&mut b);
            // In parts, so a rebuild of a long history holds one part's texts at a time.
            let mut failed: HashSet<ContentHash> = HashSet::new();
            for part in new.chunks(ABSORB_PART) {
                let mut texts: HashMap<ContentHash, Option<String>> = HashMap::new();
                let events = self.activity_reading(part, &mut |hash| {
                    self.text_held(&mut texts, &read_failures, &mut failed, hash)
                        .unwrap_or(None)
                });
                // A record whose versions could not be read this time, and those after it, wait
                // for the next call.
                let upto = part
                    .iter()
                    .position(|r| {
                        [r.before, r.after]
                            .iter()
                            .flatten()
                            .any(|h| failed.contains(h))
                    })
                    .unwrap_or(part.len());
                let before = bm.through.clone();
                let result = bm.absorb(
                    &part[..upto],
                    &events[..upto],
                    &record_of,
                    hidden,
                    &mut |hash| self.text_held(&mut texts, &read_failures, &mut failed, hash),
                );
                absorbed += match &bm.through {
                    Some(m) if Some(m) != before.as_ref() => {
                        part.iter().position(|r| r.id == m.id).map_or(0, |i| i + 1)
                    }
                    _ => 0,
                };
                if result.is_err() || upto < part.len() {
                    break;
                }
            }
            count_read_failures(&mut read_failures, &failed);
        }
        unsaved += absorbed;
        let due = (absorbed > 0 && (!saved || unsaved >= SAVE_EVERY)) || (save && unsaved > 0);
        if due
            && self
                .fs
                .write_atomic(&fixed(BUCKETS_PATH), &b.to_bytes())
                .is_ok()
        {
            unsaved = 0;
            saved = true;
        }
        *held = Some(HeldBuckets {
            buckets: Arc::clone(&b),
            unsaved,
            saved,
            read_failures,
        });
        Ok(b)
    }

    /// Brings kept buckets up to date before compaction merges the records (R-3.2.39): only
    /// when there are any, in memory or in [`BUCKETS_PATH`], so a vault whose stats were never
    /// asked for pays nothing.
    fn finish_buckets(&self) -> Result<(), FsError> {
        let kept = self
            .buckets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|h| h.buckets.templates.clone());
        let templates = match kept {
            Some(t) => t,
            None => match self
                .fs
                .read(&fixed(BUCKETS_PATH))?
                .and_then(|bytes| Buckets::from_bytes(&bytes))
            {
                Some(b) => b.templates,
                None => return Ok(()),
            },
        };
        // The notes the session hides (`Index::tasks_hidden`): under the templates folder, or a
        // procedure by the note's front matter as it is now; a note that is gone, and a file that
        // is not markdown (an attachment, which the index never holds), by its path only, so an
        // attachment is never read.
        let seen: Mutex<HashMap<VaultPath, bool>> = Mutex::new(HashMap::new());
        let hidden = |p: &VaultPath| {
            if !p.is_markdown() {
                return crate::index::hides_tasks_of(&templates, p, None);
            }
            let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            *seen.entry(p.clone()).or_insert_with(|| {
                let note_type = self.fs.read(p).ok().flatten().and_then(|bytes| {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    crate::format::ParsedNote::parse(p.clone(), text)
                        .note()
                        .note_type
                });
                crate::index::hides_tasks_of(&templates, p, note_type.as_deref())
            })
        };
        self.buckets_saving(&templates, &hidden, true).map(|_| ())
    }

    /// Every agent that made a change, with the time of its newest one (R-3.3.88), after a
    /// [`History::refresh`]: kept as the records are read, so no pass over the log.
    ///
    /// # Errors
    /// Storage errors.
    pub fn agents(&self) -> Result<BTreeMap<String, Timestamp>, FsError> {
        self.refresh()?;
        Ok(self.state().agents.clone())
    }

    /// How many records `counted` holds for, after a [`History::refresh`]: one pass over the
    /// records, none of them copied.
    ///
    /// # Errors
    /// Storage errors.
    pub fn count(&self, counted: impl Fn(&ChangeRecord) -> bool) -> Result<usize, FsError> {
        self.refresh()?;
        Ok(self.state().records.iter().filter(|r| counted(r)).count())
    }

    /// The records that pass `filter`, oldest first (R-3.3.10).
    ///
    /// # Errors
    /// Storage errors.
    pub fn list(&self, filter: &ChangeFilter) -> Result<Vec<ChangeRecord>, FsError> {
        self.refresh()?;
        Ok(self
            .state()
            .records
            .iter()
            .filter(|r| filter.matches(r))
            .cloned()
            .collect())
    }

    /// The records of the note now at `path`, oldest first (R-3.3.79): those of `path` and,
    /// across each rename or move of the note as a whole, those of the path it had before. A
    /// record that moved the file at that path elsewhere ends the look back: what came before
    /// it is another note's. With `before`, only the records before the one with that id, of
    /// the note at `path` then (none when no record has it).
    ///
    /// # Errors
    /// Storage errors.
    pub fn note_lineage(
        &self,
        path: &VaultPath,
        before: Option<&ChangeId>,
    ) -> Result<Vec<ChangeRecord>, FsError> {
        self.refresh()?;
        let state = self.state();
        let records = match before {
            Some(id) => match state.records.iter().position(|r| &r.id == id) {
                Some(at) => &state.records[..at],
                None => &[],
            },
            None => &state.records[..],
        };
        let mut name = path;
        let mut lineage = Vec::new();
        for record in records.iter().rev() {
            if record.path == *name {
                lineage.push(record.clone());
                if let Some(from) = &record.from {
                    name = from;
                }
            } else if record.from.as_ref() == Some(name) {
                break;
            }
        }
        lineage.reverse();
        Ok(lineage)
    }

    /// Where the note at `path` as of the record `after` is now (R-3.3.79, R-3.10.32): the
    /// reverse of [`History::note_lineage`], so the note now at the path this returns has
    /// `after` in its lineage. Each later rename or move of the note as a whole carries it on
    /// to the new path; a later delete of it ends it ([`NoteNow::Deleted`]) unless a later
    /// write at that path writes it again, and so does another file moved onto its path (that
    /// is another note's). A note `after` itself removed is [`NoteNow::At`] its path while
    /// nothing took it since. With no record `after`, the note is at `path`.
    ///
    /// # Errors
    /// Storage errors.
    pub fn note_now(&self, path: &VaultPath, after: &ChangeId) -> Result<NoteNow, FsError> {
        self.refresh()?;
        let state = self.state();
        let Some(at) = state.records.iter().position(|r| &r.id == after) else {
            return Ok(NoteNow::At(path.clone()));
        };
        Ok(note_now_from(&state.records, at, path))
    }

    /// The tasks named by the claim notes (R-3.3.79) of the records after the first `from`,
    /// when the record before them is still `last` (the log was not rewritten since a caller
    /// read that far), with the id of the newest record; `None` when it is not, and the caller
    /// starts again from 0. Call [`History::refresh`] first.
    #[must_use]
    pub fn claims_after(&self, from: usize, last: Option<&ChangeId>) -> Option<ClaimsRead> {
        let state = self.state();
        let records = &state.records;
        let before = from
            .checked_sub(1)
            .and_then(|i| records.get(i))
            .map(|r| &r.id);
        if before != last {
            return None;
        }
        let tasks = records
            .get(from..)?
            .iter()
            .filter_map(|r| r.claim.as_ref().map(|c| c.task.clone()))
            .collect();
        Some(ClaimsRead {
            tasks,
            seen: records.len(),
            last: records.last().map(|r| r.id.clone()),
        })
    }

    /// The record with this id.
    ///
    /// # Errors
    /// Storage errors.
    pub fn get(&self, id: &ChangeId) -> Result<Option<ChangeRecord>, FsError> {
        self.refresh()?;
        let state = self.state();
        Ok(state
            .by_id
            .get(id)
            .and_then(|&i| state.records.get(i))
            .cloned())
    }

    /// The newest record touching `path` (as its path or the path it moved from), from what
    /// was read so far: call [`History::refresh`] first for other processes' records.
    #[must_use]
    pub fn last_touching(&self, path: &VaultPath) -> Option<ChangeRecord> {
        let state = self.state();
        state
            .last_touching
            .get(path)
            .and_then(|&i| state.records.get(i))
            .cloned()
    }

    /// The time of [`History::last_touching`]'s record, without copying the record.
    #[must_use]
    pub fn last_touching_time(&self, path: &VaultPath) -> Option<Timestamp> {
        let state = self.state();
        state
            .last_touching
            .get(path)
            .and_then(|&i| state.records.get(i))
            .map(|r| r.time)
    }

    /// The newest recorded hash of `path`: `None` if history has no record of it, `Some(None)`
    /// if its last record removed it. Call [`History::refresh`] first for other processes'
    /// records.
    #[must_use]
    pub fn latest(&self, path: &VaultPath) -> Option<Option<ContentHash>> {
        self.state().latest.get(path).copied()
    }

    /// Every path history knows to exist now, after a [`History::refresh`].
    #[must_use]
    pub fn known_paths(&self) -> Vec<VaultPath> {
        let mut paths: Vec<VaultPath> = self
            .state()
            .latest
            .iter()
            .filter(|(_, hash)| hash.is_some())
            .map(|(path, _)| path.clone())
            .collect();
        paths.sort();
        paths
    }

    /// Every path history has a record of, removed ones too, after a [`History::refresh`]:
    /// what [`crate::vault::Vault::observe_all`] reports besides the files on disk (R-3.3.13).
    #[must_use]
    pub fn recorded_paths(&self) -> Vec<VaultPath> {
        let mut paths: Vec<VaultPath> = self.state().latest.keys().cloned().collect();
        paths.sort();
        paths
    }

    /// How many complete log lines could not be read (R-3.3.9).
    #[must_use]
    pub fn corrupt_lines(&self) -> usize {
        self.state().corrupt
    }

    /// Stores `content` as a blob (once per hash) and returns its hash.
    ///
    /// # Errors
    /// Storage errors.
    pub fn store_blob(&self, content: &[u8]) -> Result<ContentHash, FsError> {
        let hash = ContentHash::of(content);
        let path = blob_path(&hash);
        if self.fs.hash(&path)? != Some(hash) {
            self.fs.write_atomic(&path, content)?;
        }
        Ok(hash)
    }

    /// The blob with this hash, if history still has it.
    ///
    /// # Errors
    /// Storage errors.
    pub fn blob(&self, hash: &ContentHash) -> Result<Option<Vec<u8>>, FsError> {
        self.fs.read(&blob_path(hash))
    }

    /// Appends a record. The caller holds the vault's write lock ([`Fs::with_lock`]), so the log
    /// order is the order of the writes (R-3.3.9).
    ///
    /// # Errors
    /// Storage errors.
    pub fn append(&self, record: &ChangeRecord) -> Result<(), FsError> {
        self.fs.append(&log_path(), record.to_line().as_bytes())
    }

    /// Compacts ([`History::compact`]) when it is due (R-3.3.12): at most once per
    /// [`COMPACT_EVERY`], and only when the oldest record is older than `retention.full`.
    /// Returns what it did, `None` when it was not due. Each time it looks it notes the time
    /// in [`COMPACTED_PATH`], so opening a vault reads the whole log at most once a day for it.
    ///
    /// # Errors
    /// Storage errors.
    pub fn compact_if_due(
        &self,
        now: Timestamp,
        retention: &Retention,
    ) -> Result<Option<CompactReport>, FsError> {
        let marker = fixed(COMPACTED_PATH);
        let last: Option<Timestamp> = self
            .fs
            .read(&marker)?
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|t| t.trim().parse().ok());
        // A time after now is a clock that stepped back: look again rather than never.
        let due = last.is_none_or(|t| t > now || now.duration_since(t) >= COMPACT_EVERY);
        if !due {
            return Ok(None);
        }
        let cutoff = now.checked_sub(retention.full).unwrap_or(Timestamp::MIN);
        self.refresh()?;
        let old = self.state().records.iter().any(|r| r.time < cutoff);
        let report = if old {
            Some(self.compact(now, retention)?)
        } else {
            None
        };
        self.fs.write_atomic(&marker, now.to_string().as_bytes())?;
        Ok(report)
    }

    /// Applies the retention rules (R-3.3.12): records younger than `retention.full` stay as they
    /// are; older ones are merged into one record per file and day, and blobs nothing refers to
    /// any more are removed. Lines this version cannot read stay as they are, in their place,
    /// and so do the blobs they name. Kept daily buckets are brought up to date first
    /// (R-3.2.39). Takes the write lock.
    ///
    /// # Errors
    /// Storage errors.
    pub fn compact(&self, now: Timestamp, retention: &Retention) -> Result<CompactReport, FsError> {
        self.finish_buckets()?;
        let mut report = CompactReport::default();
        self.fs.with_lock(&mut || {
            let bytes = self.fs.read(&log_path())?.unwrap_or_default();
            let (lines, _) = parse_lines(&bytes);
            let records: Vec<ChangeRecord> = lines
                .iter()
                .filter_map(|l| match l {
                    LogLine::Record(r) => Some((**r).clone()),
                    LogLine::Unreadable(_) => None,
                })
                .collect();
            let kept = compact::compact_indexed(&records, now, retention);
            report = CompactReport {
                records_before: records.len(),
                records_after: kept.len(),
                blobs_removed: 0,
                unreadable_kept: lines.len() - records.len(),
            };
            let unchanged =
                kept.len() == records.len() && kept.iter().map(|(_, r)| r).eq(records.iter());
            let unreferenced = fixed(UNREFERENCED_PATH);
            // Left by a compaction whose removals failed or never ran.
            let pending = self
                .fs
                .read(&unreferenced)?
                .as_deref()
                .map_or_else(Vec::new, noted_hashes);
            if unchanged && pending.is_empty() {
                return Ok(());
            }
            let mut referenced: std::collections::HashSet<ContentHash> = kept
                .iter()
                .flat_map(|(_, r)| [r.before, r.after])
                .flatten()
                .collect();
            // The log again, each unreadable line where it was, each kept record at its place.
            let mut text: Vec<u8> = Vec::with_capacity(bytes.len());
            let mut next = kept.iter().peekable();
            let mut index = 0;
            for line in &lines {
                match line {
                    LogLine::Unreadable(raw) => {
                        referenced.extend(hashes_named(raw));
                        text.extend_from_slice(raw);
                        text.push(b'\n');
                    }
                    LogLine::Record(_) => {
                        while let Some((_, record)) = next.next_if(|(at, _)| *at == index) {
                            text.extend_from_slice(record.to_line().as_bytes());
                        }
                        index += 1;
                    }
                }
            }
            let mut dropped: Vec<ContentHash> = records
                .iter()
                .flat_map(|r| [r.before, r.after])
                .flatten()
                .chain(pending.iter().copied())
                .filter(|h| !referenced.contains(h))
                .collect();
            dropped.sort();
            dropped.dedup();
            if !unchanged {
                // Noted before the log stops naming them: the next compaction finishes a
                // removal this one doesn't.
                if !dropped.is_empty() {
                    let mut list = String::new();
                    for hash in &dropped {
                        list.push_str(&hash.to_string());
                        list.push('\n');
                    }
                    self.fs.write_atomic(&unreferenced, list.as_bytes())?;
                }
                self.fs.write_atomic(&log_path(), &text)?;
            }
            let noted = !dropped.is_empty() || !pending.is_empty();
            // Each one tried, so one that fails leaves only itself to the next compaction.
            let mut failed = None;
            for hash in dropped {
                match self.fs.remove(&blob_path(&hash)) {
                    Ok(()) => report.blobs_removed += 1,
                    Err(FsError::NotFound(_)) => {}
                    Err(e) => failed = failed.or(Some(e)),
                }
            }
            if let Some(e) = failed {
                return Err(e);
            }
            if noted {
                match self.fs.remove(&unreferenced) {
                    Ok(()) | Err(FsError::NotFound(_)) => {}
                    Err(e) => return Err(e),
                }
            }
            *self.state() = LogState::default();
            self.refresh()
        })?;
        Ok(report)
    }
}

/// The hashes noted in [`UNREFERENCED_PATH`], one per line; lines that are none are passed over.
fn noted_hashes(bytes: &[u8]) -> Vec<ContentHash> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

fn last_line(bytes: &[u8]) -> &[u8] {
    if bytes.is_empty() {
        return bytes;
    }
    let body = &bytes[..bytes.len() - 1];
    let start = body.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    &bytes[start..]
}

#[cfg(test)]
mod tests;
