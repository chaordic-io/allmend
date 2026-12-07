// SPDX-License-Identifier: AGPL-3.0-or-later
//! What an agent's completion of a task must pass (R-3.3.79;
//! docs/decisions/2026-12-07-an-agent-completes-only-a-task-it-has-claimed.md): "We should
//! require claim for agents" (owner 2026-12-07). People are never restricted.
//!
//! The checks, in order, on the task as the note's current text has it:
//! 1. a task already done or cancelled passes: completing a done one again only writes its
//!    Outcome (R-3.3.80), and nobody holds a closed task;
//! 2. not ready yet (from its start, else its due): refused `not_ready`, as before, since
//!    claiming would not help until then;
//! 3. not held by this agent: refused `not_claimed`, with who holds it, if anyone. Any instance
//!    of the agent counts (assumed 2026-12-07, not confirmed), and a task with the claim status
//!    set by hand counts as held by its assignees, as R-3.3.79's holder does. A subtask is
//!    completed only when it is held itself; its parent's claim does not cover it (assumed
//!    2026-12-07, not confirmed);
//! 4. completing a task closes its open subtasks with it (R-3.2.41), except those under a done or
//!    cancelled subtask, which are closed with that one already; so such an open subtask held by
//!    anyone but this agent is refused `not_claimed`, naming that holder: completing the parent
//!    would end their claim without their work done. Open subtasks nobody holds close with it
//!    (review question vault-core-format#1, recommended answer, assumed 2026-12-07, not confirmed).
//!
//! `force` skips the whole gate: the caller builds none.
//!
//! Pure: the standing claims history shows are read by the session before the write and given
//! here, so a check inside a write's retries reads only the note set.

use std::collections::HashMap;

use super::claim::{ClaimRules, StandingClaim, hold_of, still_stands};
use super::ready::ReadyClock;
use super::set::{NoteSet, TaskRef};
use super::{OpError, task::open_subtasks};
use crate::ids::TaskId;
use crate::model::fold::eq_folded;
use crate::model::{Task, TaskStatus};

/// The gate an agent's completion passes (R-3.3.79): the agent, the moment readiness is judged
/// at, the vault's claim settings and the standing claims of the tasks it may complete.
#[derive(Debug, Clone)]
pub struct AgentCompletion {
    /// The agent's identity as `@assign` writes it, `agent:<name>`.
    pub agent: String,
    /// The vault's zone and now.
    pub clock: ReadyClock,
    /// The status a claim sets (`None`: the vault has no statuses).
    pub claim_status: Option<String>,
    /// The vault's statuses.
    pub statuses: Vec<String>,
    /// History's standing claims of the tasks it looks at, by `@id`.
    pub standing: HashMap<TaskId, StandingClaim>,
}

impl AgentCompletion {
    /// Whether the agent may complete `task` as it is (the checks in the module's order).
    ///
    /// # Errors
    /// The refusal: [`OpError::NotReady`] or [`OpError::NotClaimed`].
    pub fn check_task(&self, task: &Task) -> Result<(), OpError> {
        if task.status != TaskStatus::Open {
            return Ok(());
        }
        if let Some(n) = self.clock.not_ready(task) {
            return Err(OpError::NotReady(Box::new(n)));
        }
        match self.hold(task) {
            Some(hold) if self.holds(&hold) => Ok(()),
            hold => Err(OpError::NotClaimed(hold.map(Box::new))),
        }
    }

    /// Who holds `task` now (R-3.3.79): a claim history shows that no longer stands on the line
    /// as it is now (released, reassigned, the status changed since) holds nothing.
    fn hold(&self, task: &Task) -> Option<super::claim::Hold> {
        let rules = ClaimRules {
            claim_status: self.claim_status.as_deref(),
            statuses: &self.statuses,
        };
        let standing = task
            .id()
            .and_then(|id| self.standing.get(&id))
            .filter(|c| still_stands(task, c, &rules));
        hold_of(task, standing, &rules)
    }

    /// Whether `hold` is this agent's (any instance).
    fn holds(&self, hold: &super::claim::Hold) -> bool {
        hold.by.iter().any(|b| eq_folded(b, &self.agent))
    }

    /// [`AgentCompletion::check_task`] on the task at `r` of `set`.
    ///
    /// # Errors
    /// [`OpError::NotReady`], [`OpError::NotClaimed`]; a missing task.
    pub fn check(&self, set: &NoteSet<'_>, r: &TaskRef) -> Result<(), OpError> {
        let (note, task) = set.task(r)?;
        self.check_task(task)?;
        if task.status != TaskStatus::Open {
            return Ok(());
        }
        // Step 4: the open subtasks that close with it, held by someone else.
        for index in closing_with(note, r.index) {
            if let Some(hold) = self.hold(&note.tasks[index]).filter(|h| !self.holds(h)) {
                return Err(OpError::NotClaimed(Some(Box::new(hold))));
            }
        }
        Ok(())
    }

    /// [`AgentCompletion::check`] on each open subtask of the task at `r`, at any depth: what
    /// "Complete all subtasks" completes (R-3.10.28).
    ///
    /// # Errors
    /// As [`AgentCompletion::check`], for the first subtask refused.
    pub fn check_subtasks(&self, set: &NoteSet<'_>, r: &TaskRef) -> Result<(), OpError> {
        let (note, _) = set.task(r)?;
        for index in open_subtasks(note, r.index) {
            self.check_task(&note.tasks[index])?;
        }
        Ok(())
    }
}

/// The open subtasks, at any depth, that completing the task at `index` of `note` closes
/// (R-3.2.41): every open one with only open tasks between it and that task. One under a done or
/// cancelled subtask is closed with that subtask already, so completing the task changes nothing
/// for it and ends no claim (review finding vault-core-format#1).
fn closing_with(note: &crate::format::ParsedNote, index: usize) -> Vec<usize> {
    // Parents come before their subtasks, so each subtask's parent is decided before it.
    let mut open = vec![index];
    for i in open_subtasks(note, index) {
        if note.tasks[i].parent.is_some_and(|p| open.contains(&p)) {
            open.push(i);
        }
    }
    open.split_off(1)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
#[path = "agent_completion_tests.rs"]
mod tests;
