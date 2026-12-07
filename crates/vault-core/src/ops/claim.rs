// SPDX-License-Identifier: AGPL-3.0-or-later
//! The conditional claim and its release (R-3.3.79, R-3.10.30; docs/proposals/agent-collaboration.md
//! "Summary" 3; docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md).
//!
//! Pure: [`decide_claim`] and [`decide_release`] say, from a task as it is in one version of its
//! note and the hold history gives it, whether a claim or a release may go ahead and what it
//! writes; [`claim_task`] and [`release_task`] turn that into the task line's edit. The session
//! runs them under the vault's write lock on the note's current text, so a claim's condition is
//! checked on exactly the version it replaces, again on every retry (R-3.3.6): two claims never
//! both win.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::ready::NotReady;
use super::set::{NoteSet, TaskRef};
use super::task::{FieldChange, edit_line, update_task};
use super::{OpError, OpOutcome};
use crate::ids::IdGen;
use crate::model::fold::eq_folded;
use crate::model::{KnownKey, Task, TaskStatus};
use crate::vault::ClaimMode;

/// Who claims or releases a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimant {
    /// The identity it is for, as `@assign` writes it (`agent:claude`, `sam`); `None` for a
    /// person without a handle (the local app, R-3.6.68).
    pub by: Option<String>,
    /// The agent's instance (R-3.3.79); `None` for a person.
    pub instance: Option<String>,
    /// For an agent, its claim mode; `None` for a person, to whom no mode applies.
    pub mode: Option<ClaimMode>,
}

impl Claimant {
    /// Whether this is an agent (`agent:` handle with a mode).
    #[must_use]
    pub fn is_agent(&self) -> bool {
        self.mode.is_some()
    }

    fn same_identity(&self, by: Option<&str>) -> bool {
        match (self.by.as_deref(), by) {
            (Some(a), Some(b)) => eq_folded(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// A claim history still shows as standing (R-3.3.79): the latest claim of the task, with every
/// later version of its note keeping the task as the claim left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingClaim {
    /// Whom it was for (`None`: a person without a handle).
    pub by: Option<String>,
    /// The instance.
    pub instance: Option<String>,
    /// When it was made.
    pub at: Timestamp,
    /// Whether the claim added `by` to `@assign`.
    pub assigned: bool,
}

/// Who holds a task, as rows and refusals report it (R-3.3.79, R-3.10.30).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    /// The holders: whom the standing claim was for, else the task's assignees (empty: the
    /// claim status was set with nobody assigned, or by a person without a handle).
    pub by: Vec<String>,
    /// The instance holding it, when a standing claim names one.
    pub instance: Option<String>,
    /// When it was claimed, when a standing claim says.
    pub since: Option<Timestamp>,
    /// Whether it has been unchanged for the vault's `claim_stale_minutes` (2 hours by
    /// default): shown as stale, so a person can release or reassign it. Never written.
    #[serde(default)]
    pub stale: bool,
}

/// The vault's claim settings a decision needs.
#[derive(Debug, Clone, Copy)]
pub struct ClaimRules<'a> {
    /// The status a claim sets (`None`: the vault has no statuses, a claim only assigns).
    pub claim_status: Option<&'a str>,
    /// The vault's statuses, to spell a task's status as they do.
    pub statuses: &'a [String],
}

/// Why a claim or a release was refused: expected outcomes, reported, never errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum ClaimRefusal {
    /// Someone else holds it.
    Held {
        /// Who holds it.
        hold: Hold,
    },
    /// It is done (claimable only with `force`, which reopens it).
    Done,
    /// It is cancelled (claimable only with `force`).
    Cancelled,
    /// An open blocker blocks it (R-3.2.34; claimable only with `force`).
    Blocked,
    /// It has another in-between status (`Waiting`, a hand-set `Blocked`): claimable only with
    /// `force`.
    HasStatus {
        /// The status, as the vault spells it.
        status: String,
    },
    /// An agent in the `assigned` mode claims only tasks assigned to it.
    NotAssigned,
    /// An agent in the `unassigned` mode claims tasks assigned to it or to nobody.
    AssignedToOthers {
        /// The assignees.
        assignees: Vec<String>,
    },
    /// An agent claims a task only once it is ready (R-3.3.79, owner 2026-12-07): from its
    /// start, else its due; claimable before that only with `force`.
    NotReady(NotReady),
    /// An agent completes only a task it holds (R-3.3.79, owner 2026-12-07: "We should require
    /// claim for agents"); completable otherwise only with `force`.
    NotClaimed {
        /// Who holds it, when anyone does (someone else, or nobody: `None`).
        hold: Option<Hold>,
    },
    /// With a sync server, a claim that would change nothing in the file (a vault without
    /// statuses, the claimant already assigned or without a handle): the server, which settles
    /// claims between devices by the file, could not confirm it (R-3.4.30).
    Unconfirmable,
}

/// What a claim writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimPlan {
    /// The claimant holds it already (the same instance claiming again): nothing is written.
    Already,
    /// Write the claim.
    Write {
        /// The status to set (`None`: the vault has no statuses).
        status: Option<String>,
        /// The handle to add to `@assign`, when the task does not have it.
        assign: Option<String>,
        /// Whether the task is closed and is reopened (`force`).
        reopen: bool,
    },
}

impl ClaimPlan {
    /// Whether this plan, on `task`, would change nothing in the file: no status to set, no one
    /// to assign, nothing to reopen, and the task has its `@id` already. Its record would carry
    /// only the claim note, which a sync server never sees (R-3.4.30).
    #[must_use]
    pub fn changes_nothing(&self, task: &Task) -> bool {
        matches!(
            self,
            Self::Write {
                status: None,
                assign: None,
                reopen: false,
            }
        ) && task.id().is_some()
    }
}

/// What a release writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleasePlan {
    /// Nobody holds it: nothing is written.
    NotHeld,
    /// Write the release.
    Write {
        /// Whether to remove `@status` (the claim status).
        remove_status: bool,
        /// The handle to take off `@assign`: the one the claim added.
        unassign: Option<String>,
        /// Whom the released claim was for.
        held_by: Vec<String>,
    },
}

/// Who holds `task` (R-3.3.79): with a claim status, an open task that has it, held by the
/// standing claim's identity, else by its assignees; without one (`statuses = []`), an open
/// task with a standing claim. `None`: nobody holds it.
#[must_use]
pub fn hold_of(
    task: &Task,
    standing: Option<&StandingClaim>,
    rules: &ClaimRules<'_>,
) -> Option<Hold> {
    if task.status != TaskStatus::Open {
        return None;
    }
    let held = match rules.claim_status {
        Some(cs) => task
            .shown_status(rules.statuses)
            .is_some_and(|s| eq_folded(s, cs)),
        None => standing.is_some(),
    };
    if !held {
        return None;
    }
    Some(match standing {
        Some(c) => Hold {
            by: c.by.iter().cloned().collect(),
            instance: c.instance.clone(),
            since: Some(c.at),
            stale: false,
        },
        None => Hold {
            by: task.assignees().into_iter().map(str::to_owned).collect(),
            instance: None,
            since: None,
            stale: false,
        },
    })
}

/// Whether `standing` still stands on `task` as one version of its note has it: the task is
/// open, still has the claim status (when the vault has statuses), and still has the claimant
/// among its assignees (when the claim was for someone).
#[must_use]
pub fn still_stands(task: &Task, standing: &StandingClaim, rules: &ClaimRules<'_>) -> bool {
    task.status == TaskStatus::Open
        && rules.claim_status.is_none_or(|cs| {
            task.shown_status(rules.statuses)
                .is_some_and(|s| eq_folded(s, cs))
        })
        && standing
            .by
            .as_deref()
            .is_none_or(|by| task.assignees().iter().any(|a| eq_folded(a, by)))
}

/// Whether a claim by `claimant` may go ahead on `task` as it is, and what it writes
/// (R-3.3.79). `blocked` is R-3.2.34's state; `not_ready` says when the task is not ready yet
/// ([`super::ReadyClock::not_ready`]), which refuses an agent's claim (a person's never); `force`
/// lets a done, cancelled, blocked or not yet ready task, or one with another status, be claimed
/// (a closed one is reopened); it never takes a task someone else holds and never widens an
/// agent's mode.
///
/// # Errors
/// The refusal: someone else holds it, or the task or the mode does not allow it.
pub fn decide_claim(
    task: &Task,
    blocked: bool,
    not_ready: Option<&NotReady>,
    standing: Option<&StandingClaim>,
    claimant: &Claimant,
    rules: &ClaimRules<'_>,
    force: bool,
) -> Result<ClaimPlan, ClaimRefusal> {
    let assignees = task.assignees();
    let assigned_to = |h: &str| assignees.iter().any(|a| eq_folded(a, h));
    if let Some(hold) = hold_of(task, standing, rules) {
        let mine = match standing {
            Some(c) => claimant.same_identity(c.by.as_deref()) && claimant.instance == c.instance,
            // Set by hand, with no claim in history: a person whose handle is the only
            // assignee (or a person without a handle, when nobody is assigned) has it already;
            // an agent's instance cannot tell it is its own, so it is someone else's.
            None => {
                !claimant.is_agent()
                    && match claimant.by.as_deref() {
                        Some(h) => assignees.len() == 1 && assigned_to(h),
                        None => assignees.is_empty(),
                    }
            }
        };
        return if mine {
            Ok(ClaimPlan::Already)
        } else {
            Err(ClaimRefusal::Held { hold })
        };
    }
    // The mode first: `force` never widens it.
    if let (Some(mode), Some(me)) = (claimant.mode, claimant.by.as_deref()) {
        match mode {
            ClaimMode::Assigned if !assigned_to(me) => return Err(ClaimRefusal::NotAssigned),
            ClaimMode::Unassigned if !assignees.is_empty() && !assigned_to(me) => {
                return Err(ClaimRefusal::AssignedToOthers {
                    assignees: assignees.iter().map(|a| (*a).to_owned()).collect(),
                });
            }
            _ => {}
        }
    }
    if !force {
        match task.status {
            TaskStatus::Done => return Err(ClaimRefusal::Done),
            TaskStatus::Cancelled => return Err(ClaimRefusal::Cancelled),
            TaskStatus::Open => {}
        }
        if blocked {
            return Err(ClaimRefusal::Blocked);
        }
        if let Some(status) = task.shown_status(rules.statuses) {
            return Err(ClaimRefusal::HasStatus {
                status: status.to_owned(),
            });
        }
        // Agents only (owner 2026-12-07); people are not restricted (assumed 2026-12-07, not
        // confirmed).
        if claimant.is_agent()
            && let Some(n) = not_ready
        {
            return Err(ClaimRefusal::NotReady(n.clone()));
        }
    }
    Ok(ClaimPlan::Write {
        status: rules.claim_status.map(str::to_owned),
        assign: claimant.by.clone().filter(|h| !assigned_to(h)),
        reopen: task.status != TaskStatus::Open,
    })
}

/// Whether a release by `releaser` may go ahead on `task` as it is, and what it writes
/// (R-3.3.79). A person releases any claim (the app's "Release claim", `allmend release`); an
/// agent only its own: its instance's standing claim, or, with none in history, a hold whose
/// assignees include it.
///
/// # Errors
/// [`ClaimRefusal::Held`] when an agent releases a claim that is not its own.
pub fn decide_release(
    task: &Task,
    standing: Option<&StandingClaim>,
    releaser: &Claimant,
    rules: &ClaimRules<'_>,
) -> Result<ReleasePlan, ClaimRefusal> {
    let Some(hold) = hold_of(task, standing, rules) else {
        return Ok(ReleasePlan::NotHeld);
    };
    if releaser.is_agent() {
        let own = match standing {
            Some(c) => releaser.same_identity(c.by.as_deref()) && releaser.instance == c.instance,
            None => releaser
                .by
                .as_deref()
                .is_some_and(|me| hold.by.iter().any(|h| eq_folded(h, me))),
        };
        if !own {
            return Err(ClaimRefusal::Held { hold });
        }
    }
    Ok(ReleasePlan::Write {
        remove_status: rules.claim_status.is_some(),
        unassign: standing.filter(|c| c.assigned).and_then(|c| c.by.clone()),
        held_by: hold.by,
    })
}

/// The claim's edit of the task line (R-3.10.30): reopened first when `reopen`, the claim
/// status set, the claimant added to `@assign`, and an `@id` added when the task has none, so
/// history can name the task. Only that line changes.
///
/// # Errors
/// A missing task; a value that cannot be written.
pub fn claim_task(
    set: &NoteSet<'_>,
    task: &TaskRef,
    status: Option<&str>,
    assign: Option<&str>,
    reopen: bool,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let mut changes = Vec::new();
    if let Some(name) = status {
        changes.push(FieldChange::Set {
            key: KnownKey::Status.as_str().to_owned(),
            value: Some(name.to_owned()),
        });
    }
    if let Some(handle) = assign {
        changes.push(FieldChange::Add {
            key: KnownKey::Assign.as_str().to_owned(),
            value: Some(handle.to_owned()),
        });
    }
    edit_line(set, task, reopen, &changes, id_gen)
}

/// The release's edit of the task line (R-3.10.30): `@status` removed when `remove_status`, and
/// `unassign` taken off `@assign`. Only that line changes.
///
/// # Errors
/// A missing task; a value that cannot be written.
pub fn release_task(
    set: &NoteSet<'_>,
    task: &TaskRef,
    remove_status: bool,
    unassign: Option<&str>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let mut changes = Vec::new();
    if remove_status {
        changes.push(FieldChange::Remove {
            key: KnownKey::Status.as_str().to_owned(),
        });
    }
    if let Some(handle) = unassign {
        let (_, t) = set.task(task)?;
        // Every `@assign` naming the handle, as written (case aside).
        for a in t.assignees() {
            if eq_folded(a, handle) {
                changes.push(FieldChange::RemoveValue {
                    key: KnownKey::Assign.as_str().to_owned(),
                    value: a.to_owned(),
                });
            }
        }
    }
    update_task(set, task, &changes, id_gen)
}

impl std::fmt::Display for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.by.is_empty() {
            f.write_str("someone (nobody is assigned)")?;
        } else {
            f.write_str(&self.by.join(", "))?;
        }
        if let Some(instance) = &self.instance {
            write!(f, " (instance {instance})")?;
        }
        if let Some(since) = &self.since {
            write!(f, " since {since}")?;
        }
        if self.stale {
            f.write_str(", unchanged long enough to be stale")?;
        }
        Ok(())
    }
}

impl std::fmt::Display for ClaimRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held { hold } => write!(f, "the task is taken: held by {hold}"),
            Self::Done => f.write_str("the task is done (claim it with force to reopen it)"),
            Self::Cancelled => {
                f.write_str("the task is cancelled (claim it with force to reopen it)")
            }
            Self::Blocked => {
                f.write_str("an open blocker blocks the task (claim it with force anyway)")
            }
            Self::HasStatus { status } => write!(
                f,
                "the task's status is `{status}` (claim it with force anyway)"
            ),
            Self::NotAssigned => f.write_str(
                "the task is not assigned to this agent, and its claim mode is `assigned`",
            ),
            Self::AssignedToOthers { assignees } => write!(
                f,
                "the task is assigned to {}, not to this agent",
                assignees.join(", ")
            ),
            Self::NotReady(n) => n.fmt(f),
            Self::NotClaimed { hold } => f.write_str(&not_claimed_text(hold.as_ref())),
            Self::Unconfirmable => f.write_str(
                "this vault has no statuses and the task is already assigned to you (or you have no handle), so claiming it changes nothing in the file and the sync server can't confirm the claim; set statuses in config.toml, or claim without a server",
            ),
        }
    }
}

/// Why an agent's completion of a task it does not hold is refused (R-3.3.79): who holds it,
/// if anyone. Each surface adds how to claim it (`claim_task`, `allmend claim`).
pub(crate) fn not_claimed_text(hold: Option<&Hold>) -> String {
    let who = match hold {
        Some(hold) => format!("the task is held by {hold}, not by this agent"),
        None => "nobody has claimed the task".to_owned(),
    };
    format!("{who}: an agent completes only a task it has claimed (force overrides this)")
}
