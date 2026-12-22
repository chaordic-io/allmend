// SPDX-License-Identifier: AGPL-3.0-or-later
//! Claims through the session (R-3.3.79, R-3.10.30): the conditional claim and its release as
//! one compare-and-swap whose condition is checked on the note's current text under the write
//! lock, again on every retry; who holds a task (from its line and history's claim notes); stale
//! claims; and the next task to do.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;

use super::access::RETRIES;
use super::{Session, SessionError};
use crate::format::{ParsedNote, apply_edits};
use crate::history::{Actor, ChangeFilter, ChangeId, ChangeRecord, ClaimAction, ClaimNote};
use crate::ids::TaskId;
use crate::model::{Task, TaskStatus};
use crate::ops::{
    AgentCompletion, ClaimPlan, ClaimRefusal, ClaimRules, Claimant, FileChange, Hold, NoteSet,
    OpError, ReleasePlan, StandingClaim, TaskRef, claim_task, decide_claim, decide_release,
    hold_of, release_task, still_stands,
};
use crate::paths::VaultPath;
use crate::query::TaskView;
use crate::vault::{ContentHash, RetryError, VaultError, WriteOutcome};

/// What a claim did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimResult {
    /// The claim was written: the task is the claimant's now.
    Claimed {
        /// The task's `@id` (added by the claim when it had none).
        id: TaskId,
        /// The change, for undo.
        change: Box<ChangeRecord>,
    },
    /// The claimant held it already (the same instance claiming again): nothing written.
    Already {
        /// The task's `@id`.
        id: Option<TaskId>,
        /// The hold.
        hold: Hold,
    },
    /// Refused: who holds it, or why it cannot be claimed.
    Refused(ClaimRefusal),
}

/// What a release did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseResult {
    /// The claim was released.
    Released {
        /// Whom the claim was for.
        held_by: Vec<String>,
        /// The change, for undo.
        change: Box<ChangeRecord>,
    },
    /// Nobody held it: nothing written.
    NotHeld,
    /// Refused: an agent releasing a claim that is not its own.
    Refused(ClaimRefusal),
}

/// How far history's records of one note were read for one task's standing claim
/// (R-3.3.79): the claim record and the last record read (each with its place among the
/// note's records), the rules they were read under, and what they left standing.
#[derive(Debug, Clone)]
pub(super) struct ClaimScan {
    claim: (usize, ChangeId),
    through: (usize, ChangeId),
    rules: (Option<String>, Vec<String>),
    standing: Option<Standing>,
}

/// A standing claim with what it compares later versions by: for a claim without a claimant
/// in a vault without a claim status, the task's line and description as the claim left them,
/// which any change ends (R-3.3.79).
#[derive(Debug, Clone)]
struct Standing {
    claim: StandingClaim,
    left: Option<String>,
}

impl Standing {
    /// Whether it still stands on `task` of `note`: [`still_stands`], and, for a claim without
    /// a claimant in a vault without a claim status (nothing on the line shows it), the task's
    /// line and description unchanged since the claim. With a claim status the status on the
    /// line shows the claim, as for any claimant (owner 2026-12-21, Q10 of
    /// docs/proposals/review-answers-2026-12-21.md).
    fn on(&self, note: &ParsedNote, task: &Task, rules: &ClaimRules<'_>) -> bool {
        still_stands(task, &self.claim, rules)
            && (self.claim.by.is_some()
                || rules.claim_status.is_some()
                || self.left.as_deref() == Some(&*signature(note, task)))
    }
}

/// The [`ClaimScan`]s, by note and task.
pub(super) type ClaimScans = HashMap<(VaultPath, TaskId), ClaimScan>;

/// What the records after a claim say of it.
enum Scanned {
    Stands(Standing),
    Ended,
    Unreadable,
}

/// What one locked attempt decided, kept for after the write.
enum Decided {
    Claimed,
    Already(Option<TaskId>, Hold),
    Released(Vec<String>),
    NotHeld,
    Refused(ClaimRefusal),
}

/// A claim's or release's edit of the task line, over the note set the attempt sees.
type Edit = Box<
    dyn Fn(
        &NoteSet<'_>,
        &TaskRef,
        &mut dyn crate::ids::IdGen,
    ) -> Result<crate::ops::OpOutcome, OpError>,
>;

/// What a decision on the task as it is says: nothing to write, or the edit and its note.
enum Step {
    Done(Decided),
    Write {
        decided: Decided,
        action: ClaimAction,
        assigned: bool,
        edit: Edit,
    },
}

/// A claim's or release's decision on the task as the note's current text has it, with
/// history's standing claim and the vault's claim rules.
type Decide<'a> = dyn Fn(&Session, &Task, Option<&StandingClaim>, &ClaimRules<'_>) -> Step + 'a;

/// The text a version of a task compares by for "changed": its line and its description.
fn signature(note: &ParsedNote, task: &Task) -> String {
    let mut s = note.source()[task.location.line_span.range()].to_owned();
    for d in &task.description {
        s.push('\n');
        s.push_str(&d.text);
    }
    s
}

fn task_with_id<'n>(note: &'n ParsedNote, id: &TaskId) -> Option<(usize, &'n Task)> {
    note.tasks
        .iter()
        .enumerate()
        .find(|(_, t)| t.id().as_ref() == Some(id))
}

/// Parsed history versions of one note, by hash, for one lookup.
struct Versions<'s> {
    session: &'s Session,
    path: &'s VaultPath,
    parsed: HashMap<ContentHash, Option<ParsedNote>>,
}

impl<'s> Versions<'s> {
    fn new(session: &'s Session, path: &'s VaultPath) -> Self {
        Self {
            session,
            path,
            parsed: HashMap::new(),
        }
    }

    fn get(&mut self, hash: &ContentHash) -> Option<&ParsedNote> {
        let (session, path) = (self.session, self.path);
        self.parsed
            .entry(*hash)
            .or_insert_with(|| {
                let bytes = session.vault.history().blob(hash).ok()??;
                Some(ParsedNote::parse(
                    path.clone(),
                    String::from_utf8_lossy(&bytes).into_owned(),
                ))
            })
            .as_ref()
    }

    /// The task with `id`'s signature in the version `hash` (`None`: absent or no version).
    fn task_signature(&mut self, hash: Option<&ContentHash>, id: &TaskId) -> Option<String> {
        let note = self.get(hash?)?;
        let (_, task) = task_with_id(note, id)?;
        Some(signature(note, task))
    }
}

impl Session {
    /// The vault's claim settings: its claim status and statuses.
    fn claim_settings(&self) -> (Option<String>, Vec<String>) {
        let config = self.vault.config();
        (config.claim_status(), config.statuses())
    }

    /// The claimant for an actor (R-3.3.79): an agent (`agent:<name>`) with its mode from the
    /// vault's `[agents.<name>] claim` and `instance`; anyone else a person, `by` their handle
    /// (none for the local app).
    #[must_use]
    pub fn claimant(&self, actor: &Actor, by: Option<&str>, instance: Option<&str>) -> Claimant {
        match actor {
            Actor::Agent(name) => Claimant {
                by: Some(format!("agent:{name}")),
                instance: instance.map(str::to_owned),
                mode: Some(self.vault.config().claim_mode(name)),
            },
            _ => Claimant {
                by: by.map(str::to_owned),
                instance: None,
                mode: None,
            },
        }
    }

    /// The claim history shows as standing on the task `id` of `path` (R-3.3.79): the latest
    /// claim note of the task, when it is a claim and every later version of the note, and
    /// `current`, keep the task as the claim left it. The note is followed across renames and
    /// moves of it as a whole (owner 2026-12-21, Q8 of docs/proposals/review-answers-2026-12-21.md).
    /// Read under the write lock by a claim, so it sees every writer's notes.
    fn standing_claim(
        &self,
        path: &VaultPath,
        id: &TaskId,
        current: &ParsedNote,
        rules: &ClaimRules<'_>,
    ) -> Option<StandingClaim> {
        let records = self.note_records(path, None)?;
        let standing = self.claim_in_records(path, id, &records, rules, true)?;
        let (_, task) = task_with_id(current, id)?;
        standing.on(current, task, rules).then_some(standing.claim)
    }

    /// History's records of the note now at `path`, in log order, across its renames and moves
    /// ([`crate::history::History::note_lineage`]); with `before`, those before that record.
    fn note_records(
        &self,
        path: &VaultPath,
        before: Option<&ChangeId>,
    ) -> Option<Vec<ChangeRecord>> {
        self.vault.history().note_lineage(path, before).ok()
    }

    /// The claim `records` (history's records of the note at `path`, in log order) leave
    /// standing on the task `id` (R-3.3.79): its latest claim note, when it is a claim and
    /// every later version of the note keeps the task as the claim left it. With `cached`, a
    /// look continues from the records an earlier one read, so each version is parsed once,
    /// not on every row.
    fn claim_in_records(
        &self,
        path: &VaultPath,
        id: &TaskId,
        records: &[ChangeRecord],
        rules: &ClaimRules<'_>,
        cached: bool,
    ) -> Option<Standing> {
        let at = records
            .iter()
            .rposition(|r| r.claim.as_ref().is_some_and(|c| &c.task == id))?;
        let record = &records[at];
        let note = record.claim.as_ref()?;
        if note.action == ClaimAction::Release {
            return None;
        }
        let rules_key = (
            rules.claim_status.map(str::to_owned),
            rules.statuses.to_vec(),
        );
        let key = (path.clone(), id.clone());
        let at_index =
            |(i, want): &(usize, ChangeId)| records.get(*i).is_some_and(|r| &r.id == want);
        // An earlier look at the same claim, under the same rules, over the same log.
        let earlier = cached
            .then(|| {
                self.claim_scans
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&key)
                    .cloned()
            })
            .flatten()
            .filter(|s| {
                s.claim == (at, record.id.clone())
                    && at_index(&s.claim)
                    && at_index(&s.through)
                    && s.rules == rules_key
            });
        let (from, standing) = if let Some(s) = earlier {
            (s.through.0 + 1, s.standing)
        } else {
            let claim = StandingClaim {
                by: note.by.clone(),
                instance: note.instance.clone(),
                at: record.time,
                assigned: note.assigned,
            };
            // Without a claimant and without a claim status nothing on the line shows the
            // claim: any change to the task ends it (owner 2026-12-21, Q9 and Q10 of
            // docs/proposals/review-answers-2026-12-21.md), so keep what the claim left.
            let left = match (&claim.by, rules.claim_status) {
                (None, None) => {
                    Some(Versions::new(self, path).task_signature(record.after.as_ref(), id)?)
                }
                _ => None,
            };
            (at + 1, Some(Standing { claim, left }))
        };
        let scanned = match standing {
            Some(standing) => self.scan_later(path, id, record, &records[from..], standing, rules),
            None => Scanned::Ended,
        };
        let standing = match scanned {
            Scanned::Stands(standing) => Some(standing),
            Scanned::Ended => None,
            // A version that cannot be read now: no claim, and nothing remembered.
            Scanned::Unreadable => return None,
        };
        if cached && let Some(last) = records.last() {
            self.claim_scans
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(
                    key,
                    ClaimScan {
                        claim: (at, record.id.clone()),
                        through: (records.len() - 1, last.id.clone()),
                        rules: rules_key,
                        standing: standing.clone(),
                    },
                );
        }
        standing
    }

    /// Whether `standing`, the claim of `claim`, still stands after the `later` records of the
    /// note at `path` (renames and moves of the note as a whole among them): each keeps the
    /// task `id` as the claim left it. A task moved to another note is gone from this one.
    fn scan_later(
        &self,
        path: &VaultPath,
        id: &TaskId,
        claim: &ChangeRecord,
        later: &[ChangeRecord],
        standing: Standing,
        rules: &ClaimRules<'_>,
    ) -> Scanned {
        let mut versions = Versions::new(self, path);
        for later in later {
            // Removed: the claim no longer stands.
            let Some(after) = later.after.as_ref() else {
                return Scanned::Ended;
            };
            if Some(after) == claim.after.as_ref() {
                continue;
            }
            let Some(version) = versions.get(after) else {
                return Scanned::Unreadable;
            };
            match task_with_id(version, id) {
                Some((_, task)) if standing.on(version, task, rules) => {}
                _ => return Scanned::Ended,
            }
        }
        Scanned::Stands(standing)
    }

    /// Whether history has a claim note of the task `id`: one look at the records added since the
    /// last call, so a list's rows skip history for tasks never claimed.
    fn has_claim_note(&self, id: &TaskId) -> bool {
        self.with_claimed(|tasks| tasks.contains(id))
            .unwrap_or(true)
    }

    /// Runs `f` on every task id history has a claim note of, brought up to date with one look
    /// at the records added since the last call; `None` when history can't be read.
    fn with_claimed<R>(
        &self,
        f: impl FnOnce(&std::collections::HashSet<TaskId>) -> R,
    ) -> Option<R> {
        let history = self.vault.history();
        if history.refresh().is_err() {
            return None;
        }
        let mut claimed = self.claimed.lock().unwrap_or_else(PoisonError::into_inner);
        let found = history
            .claims_after(claimed.seen, claimed.last.as_ref())
            .or_else(|| {
                // The log was rewritten (compacted) since: read it from the start.
                claimed.tasks.clear();
                claimed.seen = 0;
                history.claims_after(0, None)
            });
        if let Some(read) = found {
            claimed.tasks.extend(read.tasks);
            claimed.seen = read.seen;
            claimed.last = read.last;
        }
        Some(f(&claimed.tasks))
    }

    /// The gate an agent's completion of the tasks `at` passes (R-3.3.79;
    /// docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md): ready, and
    /// held by the agent; `None` for anyone else (people are never restricted). The standing
    /// claims of each task and its open subtasks are read now, from history; the gate checks
    /// them against the note's text inside the write.
    #[must_use]
    pub fn agent_completion(&self, actor: &Actor, at: &[TaskRef]) -> Option<AgentCompletion> {
        let Actor::Agent(name) = actor else {
            return None;
        };
        let (claim_status, statuses) = self.claim_settings();
        let rules = ClaimRules {
            claim_status: claim_status.as_deref(),
            statuses: &statuses,
        };
        let mut standing = HashMap::new();
        for r in at {
            let Some(note) = self.notes.get(&r.path) else {
                continue;
            };
            let subtasks = crate::ops::open_subtasks(note, r.index);
            for task in std::iter::once(r.index)
                .chain(subtasks)
                .filter_map(|i| note.tasks.get(i))
            {
                let Some(id) = task.id().filter(|id| self.has_claim_note(id)) else {
                    continue;
                };
                if let Some(claim) = self.standing_claim(&r.path, &id, note, &rules) {
                    standing.insert(id, claim);
                }
            }
        }
        Some(AgentCompletion {
            agent: format!("agent:{name}"),
            clock: self.ready_clock(),
            claim_status,
            statuses,
            standing,
        })
    }

    /// The open task the identity `by` (`agent:claude`, in any letter case) holds as `instance`
    /// by a standing claim (R-3.3.79: the holder is the claim's identity and instance), the
    /// latest claimed of several; `None` when it holds none. What the read log ties a read to
    /// (R-3.3.97). Only tasks with a claim note are looked at.
    #[must_use]
    pub fn held_task(&self, by: &str, instance: &str) -> Option<TaskId> {
        let (claim_status, statuses) = self.claim_settings();
        let rules = ClaimRules {
            claim_status: claim_status.as_deref(),
            statuses: &statuses,
        };
        let mut held: Option<(Timestamp, TaskId)> = None;
        let ids: Vec<TaskId> = self.with_claimed(|tasks| tasks.iter().cloned().collect())?;
        for id in ids {
            let Some(t) = self.index.task_by_id(&id) else {
                continue;
            };
            let path = t.note_path();
            let Some(note) = self.notes.get(path) else {
                continue;
            };
            if note
                .tasks
                .get(t.position())
                .is_none_or(|task| task.status != TaskStatus::Open)
            {
                continue;
            }
            let Some(claim) = self.standing_claim(path, &id, note, &rules) else {
                continue;
            };
            if claim.instance.as_deref() == Some(instance)
                && claim
                    .by
                    .as_deref()
                    .is_some_and(|b| crate::model::fold::eq_folded(b, by))
                && held.as_ref().is_none_or(|(at, _)| claim.at > *at)
            {
                held = Some((claim.at, id));
            }
        }
        held.map(|(_, id)| id)
    }

    /// Whether the task `id` of `path` changed at or after `since`, by history (R-3.3.79): a
    /// record whose before and after versions differ in its line or description.
    fn task_changed_since(&self, path: &VaultPath, id: &TaskId, since: Timestamp) -> bool {
        let Some(records) = self.note_records(path, None) else {
            return false;
        };
        let mut versions = Versions::new(self, path);
        records.iter().rev().filter(|r| r.time >= since).any(|r| {
            r.claim.as_ref().is_some_and(|c| &c.task == id)
                || versions.task_signature(r.before.as_ref(), id)
                    != versions.task_signature(r.after.as_ref(), id)
        })
    }

    /// Who holds the task at `index` of `path` (R-3.3.79), with `stale` when it has been
    /// unchanged for the vault's `claim_stale_minutes`; `None` when nobody holds it.
    #[must_use]
    pub fn hold(&self, path: &VaultPath, index: usize) -> Option<Hold> {
        let mut hold = self.hold_by(path, index)?;
        let id = self.notes.get(path)?.tasks.get(index)?.id();
        let cutoff = self
            .vault
            .clock()
            .now()
            .checked_sub(self.vault.config().claim_stale())
            .unwrap_or(Timestamp::MIN);
        hold.stale = match &id {
            Some(id) => !self.task_changed_since(path, id, cutoff),
            // No `@id` to follow: the note's last recorded change stands for the task's.
            None => self
                .vault
                .history()
                .list(&ChangeFilter {
                    since: Some(cutoff),
                    path: Some(path.clone()),
                    ..ChangeFilter::default()
                })
                .is_ok_and(|r| r.is_empty()),
        };
        Some(hold)
    }

    /// Who holds the task at `index` of `path`, as [`Session::hold`] gives it but without
    /// working out `stale` (always `false`): no version of the note is read, for chips
    /// (R-3.10.38).
    pub(super) fn hold_by(&self, path: &VaultPath, index: usize) -> Option<Hold> {
        let note = self.notes.get(path)?;
        let task = note.tasks.get(index)?;
        if task.status != TaskStatus::Open {
            return None;
        }
        let (claim_status, statuses) = self.claim_settings();
        let rules = ClaimRules {
            claim_status: claim_status.as_deref(),
            statuses: &statuses,
        };
        // A cheap test first: with a claim status, only a task that shows it can be held.
        if let Some(cs) = &claim_status
            && !task
                .shown_status(&statuses)
                .is_some_and(|s| crate::model::fold::eq_folded(s, cs))
        {
            return None;
        }
        let id = task.id();
        let standing = id
            .as_ref()
            .filter(|id| self.has_claim_note(id))
            .and_then(|id| self.standing_claim(path, id, note, &rules));
        hold_of(task, standing.as_ref(), &rules)
    }

    /// Who held a task in the version the write `written` replaced (R-3.10.30), without
    /// `stale`: what a write went over, for the app's "moved underneath" notice. The task is
    /// the one with `id` there, else the one at `index` (a task the write gave its `@id`). With
    /// a claim status, its assignees when it had it; without one, the claim history left
    /// standing on it as of that version.
    pub(super) fn hold_in_version(
        &self,
        written: &ChangeRecord,
        id: Option<&TaskId>,
        index: Option<usize>,
    ) -> Option<Hold> {
        let (claim_status, statuses) = self.claim_settings();
        let rules = ClaimRules {
            claim_status: claim_status.as_deref(),
            statuses: &statuses,
        };
        let path = &written.path;
        let mut versions = Versions::new(self, path);
        let note = versions.get(written.before.as_ref()?)?;
        let task = id
            .and_then(|id| task_with_id(note, id))
            .map(|(_, t)| t)
            .or_else(|| index.and_then(|i| note.tasks.get(i)))?;
        let standing = if rules.claim_status.is_some() {
            None
        } else {
            let id = task.id()?;
            let records = self.note_records(path, Some(&written.id))?;
            self.claim_in_records(path, &id, &records, &rules, false)
                .filter(|c| c.on(note, task, &rules))
                .map(|c| c.claim)
        };
        hold_of(task, standing.as_ref(), &rules)
    }

    /// Whether the task with `id` is blocked (R-3.2.34), by the index: an open blocker among
    /// `task`'s `@blocked-by` values.
    fn blocked_now(&self, task: &Task) -> bool {
        task.status == TaskStatus::Open
            && task.blocked_by().iter().any(|v| {
                TaskId::parse(v).is_ok_and(|id| {
                    self.index
                        .task_by_id(&id)
                        .is_some_and(|b| b.status() == TaskStatus::Open)
                })
            })
    }

    /// Claims the task `at` for `claimant` as `actor` (R-3.3.79, R-3.10.30): one
    /// compare-and-swap whose condition (nobody else holds it, it is open, unblocked and
    /// without another status unless `force`, the agent's mode allows it) is checked under the
    /// write lock on the note's current text, and again on each retry when another program
    /// changed it in between, so of several claims exactly one wins. A claim sets the vault's
    /// claim status, adds the claimant to `@assign` and gives the task an `@id` when it has
    /// none; its history record carries a claim note with the instance.
    ///
    /// # Errors
    /// A missing task; a conflict that outlasted the retries; storage errors. A refusal is a
    /// result, not an error.
    pub fn claim(
        &mut self,
        at: &TaskRef,
        claimant: &Claimant,
        force: bool,
        actor: &Actor,
    ) -> Result<ClaimResult, SessionError> {
        self.claim_as(at, claimant, force, actor, false)
    }

    /// [`Session::claim`] for a vault whose sync server confirms the claim (R-3.4.30): a claim
    /// that would change nothing in the file (no statuses, the claimant already assigned or
    /// without a handle) is refused as [`ClaimRefusal::Unconfirmable`] before anything is
    /// written, as the server settles claims between devices by the file and could not tell
    /// two such claims apart (confirmed 2026-12-08). Kept over Q11's known limit of
    /// docs/proposals/review-answers-2026-12-21.md, which then covers only a claim made
    /// without the server (assumed 2026-12-22, not confirmed).
    ///
    /// # Errors
    /// As [`Session::claim`].
    pub fn claim_for_server(
        &mut self,
        at: &TaskRef,
        claimant: &Claimant,
        force: bool,
        actor: &Actor,
    ) -> Result<ClaimResult, SessionError> {
        self.claim_as(at, claimant, force, actor, true)
    }

    /// [`Session::claim`], with `server` when a sync server confirms it.
    fn claim_as(
        &mut self,
        at: &TaskRef,
        claimant: &Claimant,
        force: bool,
        actor: &Actor,
        server: bool,
    ) -> Result<ClaimResult, SessionError> {
        // The moment the claim is judged at, taken once for all its attempts.
        let clock = self.ready_clock();
        let decide =
            |s: &Self, task: &Task, standing: Option<&StandingClaim>, rules: &ClaimRules<'_>| {
                let blocked = s.blocked_now(task);
                let not_ready = clock.not_ready(task);
                match decide_claim(
                    task,
                    blocked,
                    not_ready.as_ref(),
                    standing,
                    claimant,
                    rules,
                    force,
                ) {
                    Err(refusal) => Step::Done(Decided::Refused(refusal)),
                    Ok(plan) if server && plan.changes_nothing(task) => {
                        Step::Done(Decided::Refused(ClaimRefusal::Unconfirmable))
                    }
                    Ok(ClaimPlan::Already) => {
                        let hold = hold_of(task, standing, rules).unwrap_or(Hold {
                            by: Vec::new(),
                            instance: None,
                            since: None,
                            stale: false,
                        });
                        Step::Done(Decided::Already(task.id(), hold))
                    }
                    Ok(ClaimPlan::Write {
                        status,
                        assign,
                        reopen,
                    }) => Step::Write {
                        decided: Decided::Claimed,
                        action: ClaimAction::Claim,
                        assigned: assign.is_some(),
                        edit: Box::new(move |set, task, ids| {
                            claim_task(set, task, status.as_deref(), assign.as_deref(), reopen, ids)
                        }),
                    },
                }
            };
        Ok(match self.claim_write(at, claimant, actor, &decide)? {
            (Decided::Claimed, Some(change)) => ClaimResult::Claimed {
                id: change
                    .claim
                    .as_ref()
                    .map(|c| c.task.clone())
                    .ok_or(SessionError::Conflict)?,
                change: Box::new(change),
            },
            (Decided::Already(id, hold), _) => ClaimResult::Already { id, hold },
            (Decided::Refused(r), _) => ClaimResult::Refused(r),
            _ => return Err(SessionError::Conflict),
        })
    }

    /// Releases the claim on the task `at` as `actor` (R-3.3.79, R-3.10.30): a person
    /// releases any claim, an agent only its own instance's. The claim status is removed and
    /// the assignee the claim added taken off, checked and written as [`Session::claim`] is;
    /// the record carries a release note.
    ///
    /// # Errors
    /// As [`Session::claim`].
    pub fn release(
        &mut self,
        at: &TaskRef,
        releaser: &Claimant,
        actor: &Actor,
    ) -> Result<ReleaseResult, SessionError> {
        let decide =
            |_: &Self, task: &Task, standing: Option<&StandingClaim>, rules: &ClaimRules<'_>| {
                match decide_release(task, standing, releaser, rules) {
                    Err(refusal) => Step::Done(Decided::Refused(refusal)),
                    Ok(ReleasePlan::NotHeld) => Step::Done(Decided::NotHeld),
                    Ok(ReleasePlan::Write {
                        remove_status,
                        unassign,
                        held_by,
                    }) => Step::Write {
                        decided: Decided::Released(held_by),
                        action: ClaimAction::Release,
                        assigned: false,
                        edit: Box::new(move |set, task, ids| {
                            release_task(set, task, remove_status, unassign.as_deref(), ids)
                        }),
                    },
                }
            };
        Ok(match self.claim_write(at, releaser, actor, &decide)? {
            (Decided::Released(held_by), Some(change)) => ReleaseResult::Released {
                held_by,
                change: Box::new(change),
            },
            (Decided::NotHeld, _) => ReleaseResult::NotHeld,
            (Decided::Refused(r), _) => ReleaseResult::Refused(r),
            _ => return Err(SessionError::Conflict),
        })
    }

    /// Decides and writes a claim or release on the task `at` under the write lock
    /// ([`crate::vault::Vault::write_claim`]): `decide` sees the task as the note's current
    /// text has it and history's standing claim of it, on every attempt; what it says to write
    /// is the line's edit and a claim note for `who`. Returns the last decision and the change.
    fn claim_write(
        &mut self,
        at: &TaskRef,
        who: &Claimant,
        actor: &Actor,
        decide: &Decide<'_>,
    ) -> Result<(Decided, Option<ChangeRecord>), SessionError> {
        let path = at.path.clone();
        let known_id = self
            .notes
            .get(&path)
            .and_then(|n| n.tasks.get(at.index))
            .and_then(Task::id);
        let (claim_status, statuses) = self.claim_settings();
        let rules = ClaimRules {
            claim_status: claim_status.as_deref(),
            statuses: &statuses,
        };
        let decided: Mutex<Option<Decided>> = Mutex::new(None);
        let inbox = self.vault.config().inbox.clone();
        let result = self.vault.write_claim(&path, actor, RETRIES, |text| {
            let current = ParsedNote::parse(path.clone(), text.to_owned());
            let index = locate_in(&current, at, known_id.as_ref())?;
            let task = &current.tasks[index];
            let standing = known_id
                .as_ref()
                .and_then(|id| self.standing_claim(&path, id, &current, &rules));
            let set_decided = |d| *decided.lock().unwrap_or_else(PoisonError::into_inner) = Some(d);
            let (step_decided, action, assigned, edit) =
                match decide(self, task, standing.as_ref(), &rules) {
                    Step::Done(d) => {
                        set_decided(d);
                        return Ok(None);
                    }
                    Step::Write {
                        decided,
                        action,
                        assigned,
                        edit,
                    } => (decided, action, assigned, edit),
                };
            let others = self.notes.values().filter(|n| n.path != path);
            let set = NoteSet::from_refs(others.chain([&current]), inbox.clone());
            let task_ref = TaskRef {
                path: path.clone(),
                index,
            };
            let outcome = {
                let mut ids = self.vault.id_gen();
                edit(&set, &task_ref, &mut **ids)?
            };
            let outcome = crate::ops::adopt_line_endings(&set, outcome);
            let id = outcome
                .task_id
                .clone()
                .or_else(|| task.id())
                .ok_or_else(|| OpError::InvalidId(String::new()))?;
            let new = edited(text, &outcome.changes)?;
            set_decided(step_decided);
            Ok(Some((
                new,
                ClaimNote {
                    task: id,
                    action,
                    by: who.by.clone(),
                    instance: who.instance.clone(),
                    assigned,
                },
            )))
        });
        let written = self.finish_claim_write(&path, result)?;
        let decided = decided
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .ok_or(SessionError::Conflict)?;
        Ok((decided, written))
    }

    /// Re-reads the note a claim or release wrote and maps the write's outcome.
    fn finish_claim_write(
        &mut self,
        path: &VaultPath,
        result: Result<WriteOutcome, RetryError<SessionError>>,
    ) -> Result<Option<ChangeRecord>, SessionError> {
        self.reread_written(std::slice::from_ref(path));
        match result {
            Err(RetryError::Vault(VaultError::EditMissing(p))) => {
                Err(SessionError::Op(OpError::NoSuchNote(p)))
            }
            other => super::access::outcome_of(other),
        }
    }

    /// The next task for `handle` to do (R-3.3.79): the first, in Today's order (`sort: p,
    /// due`, 02 "Saved views"; then path and line), of its open tasks that no open blocker
    /// blocks, that have no status, and that a claim by `claimant` would take, not hold
    /// already: assigned to it, or, for an agent in the `unassigned` mode, also to nobody; for
    /// an agent, only a task that is ready (from its start, else its due, owner 2026-12-07).
    #[must_use]
    pub fn next_task(&self, handle: &str, claimant: &Claimant) -> Option<TaskRef> {
        let unassigned = claimant.mode == Some(crate::vault::ClaimMode::Unassigned);
        let who = if unassigned {
            format!("(assign:{handle} or assign:none)")
        } else {
            format!("assign:{handle}")
        };
        let text = format!("{who} is:open -is:blocked\nsort: p, due");
        let query = crate::query::parse(&text).ok()?;
        let now = self.now_zoned();
        let resolved = self.resolve(&query);
        let (claim_status, statuses) = self.claim_settings();
        let rules = ClaimRules {
            claim_status: claim_status.as_deref(),
            statuses: &statuses,
        };
        let clock = self.ready_clock();
        self.index
            .query(&resolved, "", now.time_zone())
            .iter()
            .find_map(|h| {
                let note = self.notes.get(&h.path)?;
                let task = note.tasks.get(h.task)?;
                let standing = task
                    .id()
                    .and_then(|id| self.standing_claim(&h.path, &id, note, &rules));
                matches!(
                    decide_claim(
                        task,
                        false,
                        clock.not_ready(task).as_ref(),
                        standing.as_ref(),
                        claimant,
                        &rules,
                        false
                    ),
                    Ok(ClaimPlan::Write { .. })
                )
                .then(|| TaskRef {
                    path: h.path.clone(),
                    index: h.task,
                })
            })
    }
}

/// The task's index in `current`: by its `@id` when it had one, else at its old place.
fn locate_in(
    current: &ParsedNote,
    at: &TaskRef,
    id: Option<&TaskId>,
) -> Result<usize, SessionError> {
    match id {
        Some(id) => task_with_id(current, id)
            .map(|(i, _)| i)
            .ok_or_else(|| OpError::NoTaskWithId(id.to_string()).into()),
        None if at.index < current.tasks.len() => Ok(at.index),
        None => Err(OpError::NoSuchTask {
            path: at.path.clone(),
            index: at.index,
        }
        .into()),
    }
}

/// `text` with an operation's one edit of it applied.
fn edited(text: &str, changes: &[FileChange]) -> Result<String, SessionError> {
    match changes {
        [] => Ok(text.to_owned()),
        [FileChange::Edit { edits, .. }] => Ok(apply_edits(text, edits)?),
        _ => Err(SessionError::Conflict),
    }
}
