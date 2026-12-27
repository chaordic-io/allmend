// SPDX-License-Identifier: AGPL-3.0-or-later
//! The app's write requests ([`Op`], undo, capture) over the session's write path
//! (R-3.10.4 to R-3.10.8).

use std::ops::Range;

use super::access::{Applied, OpFn, WriteMode};
use super::api::{
    ApplyResult, CapturePreview, FindReplace, NoteMerge, Op, TaskAddress, WrittenFile,
};
use super::{ApiError, Refusal, Session};
use crate::capture::{self, CaptureContext, DateOrder, Grammar};
use crate::format::{Edit, find_replace_edits};
use crate::history::{Actor, ChangeId, ChangeRecord, Coauthorship};
use crate::model::{DateValue, Span};
use crate::ops::{self, FieldChange, Target, TaskRef, TriageMode};
use crate::ops::{ClaimRefusal, Claimant};
use crate::paths::VaultPath;
use crate::vault::{ContentHash, UndoOutcome};

impl ApplyResult {
    /// Records a written change: its file, and its id for undo.
    pub(crate) fn record(&mut self, r: &crate::history::ChangeRecord) {
        self.files.push(WrittenFile {
            path: r.path.clone(),
            hash: r.after,
        });
        self.change = Some(r.id.clone());
        self.changes.push(r.id.clone());
    }
}

impl Session {
    /// A new task's `@start`, `@due` and `@remind` times as they are stored: what the viewer
    /// typed is a local time in their zone, written in UTC (R-3.1.62, R-3.7.1).
    pub(crate) fn store_times(&self, task: &mut ops::NewTask) {
        task.store_times(&self.zone());
    }

    /// Sets or clears the time of a task's `@due` (`HH:MM`, local in the viewer's zone, stored
    /// in UTC), keeping its date as the viewer sees it (R-3.1.62).
    fn set_due_time(
        &mut self,
        task: &TaskAddress,
        time: Option<&str>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let time = time
            .map(|t| {
                jiff::civil::Time::strptime("%H:%M", t).map_err(|_| {
                    ApiError::invalid(format!("`{t}` is not a time as HH:MM")).with_field("time")
                })
            })
            .transpose()?;
        let at = self.locate(task)?;
        let zone = self.zone();
        self.run_on(
            &at,
            &|s, g| ops::set_due_time(s, &at, time, &zone, g),
            actor,
            result,
        )?;
        Ok(())
    }

    /// Where `move` puts a task (R-3.6.16): before the task `before`, which must be in `note`,
    /// or at the end of `note`.
    fn move_target(
        &self,
        before: Option<&TaskAddress>,
        note: &VaultPath,
    ) -> Result<Target, ApiError> {
        Ok(match before {
            Some(b) => {
                let b = self.locate(b)?;
                if &b.path != note {
                    return Err(ApiError::invalid(format!(
                        "the task to move before is in `{}`, not in `{note}`",
                        b.path
                    )));
                }
                Target::Before { task: b }
            }
            None => Target::Note {
                path: note.clone(),
                heading: None,
            },
        })
    }

    /// Runs an op and adds what it wrote to `result`.
    pub(super) fn run(
        &mut self,
        op: &OpFn<'_>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<Applied, ApiError> {
        self.run_at(None, op, actor, result)
    }

    /// [`Session::run`] for an op on the task `at`, which is how `held_before` finds a task
    /// that had no `@id` in the version the write replaced (R-3.10.30).
    pub(super) fn run_on(
        &mut self,
        at: &TaskRef,
        op: &OpFn<'_>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<Applied, ApiError> {
        self.run_at(Some(at), op, actor, result)
    }

    fn run_at(
        &mut self,
        at: Option<&TaskRef>,
        op: &OpFn<'_>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<Applied, ApiError> {
        let applied = self.run_op(actor, None, op)?;
        for r in &applied.written {
            result.record(r);
        }
        let id = applied.outcome.task_id.as_ref();
        if let Some(id) = id {
            result.task = self.task_by_id(id);
        }
        if id.is_some() || at.is_some() {
            // Who held the task in the version this write replaced (R-3.10.30).
            result.held_before = applied.written.iter().find_map(|r| {
                let index = at.filter(|a| a.path == r.path).map(|a| a.index);
                self.hold_in_version(r, id, index)
            });
        }
        Ok(applied)
    }

    /// Applies ops in order as `actor` (R-3.10.4). Each op works on the notes as the previous
    /// one left them; on an error, the ops before it stay applied.
    ///
    /// # Errors
    /// `notFound`, `invalid`, `conflict`, `unavailable`; storage errors.
    pub fn apply_ops(&mut self, list: &[Op], actor: &Actor) -> Result<ApplyResult, ApiError> {
        let mut result = ApplyResult::default();
        for op in list {
            self.apply_one(op, actor, &mut result)?;
        }
        Ok(result)
    }

    pub(crate) fn check_vault(&self, vault: &str) -> Result<(), ApiError> {
        if vault == self.id {
            Ok(())
        } else {
            Err(ApiError::not_found(format!("no vault `{vault}` here")))
        }
    }

    fn apply_one(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let now = self.now_zoned();
        let zone = now.time_zone().clone();
        let stamp = self.completion_stamp();
        if self.apply_note_op(op, actor, result)?
            || self.apply_file_op(op, actor, result)?
            || self.apply_field_op(op, &zone, actor, result)?
            || self.apply_completion_op(op, &stamp, &zone, actor, result)?
            || self.apply_claim_op(op, actor, result)?
            || self.apply_task_op(op, &zone, actor, result)?
            || self.apply_procedure_op(op, actor, result)?
            || self.apply_comment_op(op, actor, result)?
            || self.apply_conflict_op(op, actor, result)?
        {
            return Ok(());
        }
        match op {
            Op::SetDue { .. }
            | Op::SetDueTime { .. }
            | Op::SetStatus { .. }
            | Op::AddBlocker { .. }
            | Op::EnsureId { .. }
            | Op::RemoveBlocker { .. }
            | Op::SetProject { .. }
            | Op::Move { .. }
            | Op::PromoteToNote { .. }
            | Op::NewNoteForTask { .. }
            | Op::DeleteTask { .. }
            | Op::SetDescription { .. }
            | Op::SetContext { .. }
            | Op::AddComment { .. }
            | Op::EditComment { .. }
            | Op::DeleteComment { .. }
            | Op::Complete { .. }
            | Op::CompleteSubtasks { .. }
            | Op::Cancel { .. }
            | Op::Reopen { .. }
            | Op::CreateProject { .. }
            | Op::SetProjectStatus { .. }
            | Op::MarkProject { .. }
            | Op::UnmarkProject { .. }
            | Op::CreateNote { .. }
            | Op::OpenDailyNote { .. }
            | Op::AddTasksFromTemplate { .. }
            | Op::StartProcedure { .. }
            | Op::ContinueRun { .. }
            | Op::MarkProcedure { .. }
            | Op::CreateProcedure { .. }
            | Op::UnmarkProcedure { .. }
            | Op::SetDailyTemplate { .. }
            | Op::SetHistoryDays { .. }
            | Op::AddStarterTemplates { .. }
            | Op::Bookmark { .. }
            | Op::Unbookmark { .. }
            | Op::MoveBookmark { .. }
            | Op::CreateView { .. }
            | Op::CreateFolder { .. }
            | Op::RenameNote { .. }
            | Op::MoveNote { .. }
            | Op::RenameFolder { .. }
            | Op::RenameNoteAs { .. }
            | Op::RenameFolderAs { .. }
            | Op::DeleteNote { .. }
            | Op::DeleteFolder { .. }
            | Op::RenameFile { .. }
            | Op::MoveFile { .. }
            | Op::DeleteFile { .. }
            | Op::CreateTask { .. }
            | Op::AppendToNote { .. }
            | Op::EditNote { .. }
            | Op::WriteNote { .. }
            | Op::WriteLiveNote { .. }
            | Op::ResolveConflict { .. }
            | Op::SetTitle { .. }
            | Op::EditTitle { .. }
            | Op::ClearProject { .. }
            | Op::SetPriority { .. }
            | Op::UpdateTask { .. }
            | Op::ClaimTask { .. }
            | Op::ReleaseClaim { .. }
            | Op::SetRepeat { .. } => {}
        }
        Ok(())
    }

    /// The other ops on one existing task; `false` for the others.
    fn apply_task_op(
        &mut self,
        op: &Op,
        zone: &jiff::tz::TimeZone,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        match op {
            Op::SetDue { task, due } => {
                let at = self.locate(task)?;
                self.run_on(
                    &at,
                    &|s, g| ops::set_due(s, &at, *due, zone, g),
                    actor,
                    result,
                )?;
            }
            Op::SetDueTime { task, time } => {
                self.set_due_time(task, time.as_deref(), actor, result)?;
            }
            Op::SetStatus { task, status } => {
                self.set_task_status(task, status.as_deref(), actor, result)?;
            }
            Op::EnsureId { task } => {
                let at = self.locate(task)?;
                self.run_on(&at, &|s, g| ops::ensure_id(s, &at, g), actor, result)?;
            }
            Op::AddBlocker { task, blocker } => {
                let at = self.locate(task)?;
                let by = self.locate(blocker)?;
                self.run_on(&at, &|s, g| ops::add_blocker(s, &at, &by, g), actor, result)?;
            }
            Op::RemoveBlocker { task, id } => {
                let at = self.locate(task)?;
                self.run_on(
                    &at,
                    &|s, g| ops::remove_blocker(s, &at, id, g),
                    actor,
                    result,
                )?;
            }
            Op::SetProject { task, project } => {
                let at = self.locate(task)?;
                self.run_on(
                    &at,
                    &|s, g| ops::triage(s, &at, project, TriageMode::Auto, g),
                    actor,
                    result,
                )?;
            }
            Op::Move { task, before, note } => {
                let at = self.locate(task)?;
                let target = self.move_target(before.as_ref(), note)?;
                self.run_on(
                    &at,
                    &|s, g| ops::move_task(s, &at, &target, g),
                    actor,
                    result,
                )?;
            }
            Op::PromoteToNote { task } => {
                let at = self.locate(task)?;
                let applied = self.run_on(
                    &at,
                    &|s, g| ops::promote_to_note(s, &at, None, g),
                    actor,
                    result,
                )?;
                result.created = super::files::created_path(&applied);
            }
            Op::NewNoteForTask { task } => self.new_note_for_task(task, actor, result)?,
            Op::DeleteTask { task } => {
                let at = self.locate(task)?;
                self.run_on(&at, &|s, _| ops::delete_task(s, &at), actor, result)?;
                result.task = None;
            }
            Op::SetDescription { task, lines } => {
                let at = self.locate(task)?;
                self.run_on(
                    &at,
                    &|s, _| ops::set_description(s, &at, lines),
                    actor,
                    result,
                )?;
            }
            Op::SetContext {
                task,
                add,
                add_text,
                remove,
                assign,
            } => {
                let at = self.locate(task)?;
                let assign = assign.as_deref();
                if let Some(who) = assign {
                    agent_assignee(who)?;
                }
                self.run_on(
                    &at,
                    &|s, g| ops::set_context(s, &at, add, add_text, remove, assign, g),
                    actor,
                    result,
                )?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A task's comments (R-3.1.89, R-3.10.51), written with the time now in the vault's zone
    /// and the actor as their author; `false` for the other ops.
    fn apply_comment_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        let author = actor.to_string();
        match op {
            Op::AddComment { task, text } => {
                let at = self.locate(task)?;
                let when = self.comment_time();
                self.run_on(
                    &at,
                    &|s, _| ops::add_comment(s, &at, &when, &author, text),
                    actor,
                    result,
                )?;
            }
            Op::EditComment {
                task,
                index,
                text,
                expected,
            } => {
                let at = self.locate(task)?;
                let expected = expected.as_deref();
                self.run_on(
                    &at,
                    &|s, _| ops::edit_comment(s, &at, *index, &author, expected, text),
                    actor,
                    result,
                )?;
            }
            Op::DeleteComment {
                task,
                index,
                expected,
            } => {
                let at = self.locate(task)?;
                let expected = expected.as_deref();
                self.run_on(
                    &at,
                    &|s, _| ops::delete_comment(s, &at, *index, &author, expected),
                    actor,
                    result,
                )?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// "New note for this task" (R-3.6.160) as `actor`: the note in the task's project's folder,
    /// else its note's (the op's default), linked into its `Context:` list; `created` is the note.
    fn new_note_for_task(
        &mut self,
        task: &TaskAddress,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let at = self.locate(task)?;
        let folder = self
            .index
            .task_project(&at.path, at.index)
            .map(|p| p.folder.clone());
        let applied = self.run_on(
            &at,
            &|s, g| ops::new_note_for_task(s, &at, folder.as_ref(), g),
            actor,
            result,
        )?;
        result.created = super::files::created_path(&applied);
        Ok(())
    }

    /// "Take this" and "Release claim" (R-3.10.30), as the person using the app: no mode applies
    /// and, without a handle on the device, no one is added to `@assign`; `false` for the other
    /// ops. A refusal is `conflict` with the refusal `claimRefused`, which the app words.
    fn apply_claim_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        if !matches!(op, Op::ClaimTask { .. } | Op::ReleaseClaim { .. }) {
            return Ok(false);
        }
        let claimant = self.claimant(actor, None, None);
        self.claim_op_step(op, &claimant, actor, false, result)?
            .map_err(ApiError::claim_refused)?;
        Ok(true)
    }

    /// One decision of the claim op `op` by `claimant` as `actor`, recorded in `result`: the
    /// change it wrote (none when the task was held already, or not held for a release), or the
    /// refusal. With `server`, a sync server confirms it, so a claim that would change nothing
    /// in the file is refused (`unconfirmable`, R-3.4.30) before anything is written.
    fn claim_op_step(
        &mut self,
        op: &Op,
        claimant: &Claimant,
        actor: &Actor,
        server: bool,
        result: &mut ApplyResult,
    ) -> Result<Result<Option<ChangeRecord>, ClaimRefusal>, ApiError> {
        match op {
            Op::ClaimTask { task, force } => {
                let at = self.locate(task)?;
                let r = if server {
                    self.claim_for_server(&at, claimant, *force, actor)?
                } else {
                    self.claim(&at, claimant, *force, actor)?
                };
                Ok(match r {
                    super::ClaimResult::Claimed { id, change } => {
                        result.record(&change);
                        result.task = self.task_by_id(&id);
                        Ok(Some(*change))
                    }
                    super::ClaimResult::Already { id, .. } => {
                        result.task = id.and_then(|id| self.task_by_id(&id));
                        Ok(None)
                    }
                    super::ClaimResult::Refused(reason) => Err(reason),
                })
            }
            Op::ReleaseClaim { task } => {
                let at = self.locate(task)?;
                Ok(match self.release(&at, claimant, actor)? {
                    super::ReleaseResult::Released { change, .. } => {
                        result.record(&change);
                        result.task = change.claim.as_ref().and_then(|c| self.task_by_id(&c.task));
                        Ok(Some(*change))
                    }
                    super::ReleaseResult::NotHeld => Ok(None),
                    super::ReleaseResult::Refused(reason) => Err(reason),
                })
            }
            _ => Err(ApiError::invalid("not a claim op")),
        }
    }

    /// The title of the task a claim op names by its place alone (its address has no `@id`), as
    /// the note has it now: what [`Session::decide_claim_for_server`] checks again once the
    /// server's version is pulled. `None` for a task named by its `@id`.
    ///
    /// # Errors
    /// `invalid` for an op that is no claim or release; `notFound` when there is no such task.
    pub fn claim_place(&self, op: &Op) -> Result<Option<String>, ApiError> {
        let task = claim_address(op)?;
        if task.id.is_some() {
            return Ok(None);
        }
        let at = self.locate(task)?;
        Ok(self.task_title(&at))
    }

    /// One decision of the claim op `op` ("Take this" or "Release claim") in a vault whose sync
    /// server confirms it (R-3.4.30), as `actor`, by the member `handle` (whom a claim assigns,
    /// app-sync §Q7): the result and the change it wrote, or the refusal to give. Run on the
    /// server's version of the note, once per attempt of [`crate::sync::SyncClient::confirmed`].
    ///
    /// `place` is what [`Session::claim_place`] gave before the server's version was pulled. A
    /// task named by its place alone is decided on only while that place still holds a task of
    /// that title: another device may have added a task above it or moved it, and the line may
    /// now hold another task, which must not be claimed in its place. Another device's claim or
    /// edit of its tokens keeps the title, so it is decided on (a claim held by another is
    /// refused naming the holder).
    ///
    /// # Errors
    /// `conflict` when the task named by its place moved or changed meanwhile (nothing is
    /// written); `invalid` for an op that is no claim or release; `notFound`; storage errors.
    pub fn decide_claim_for_server(
        &mut self,
        op: &Op,
        actor: &Actor,
        handle: Option<&str>,
        place: Option<&str>,
    ) -> Result<(Result<ApplyResult, ClaimRefusal>, Option<ChangeRecord>), ApiError> {
        let task = claim_address(op)?;
        if let Some(title) = place
            && task.id.is_none()
        {
            let same = self
                .locate(task)
                .ok()
                .and_then(|at| self.task_title(&at))
                .is_some_and(|now| now == title);
            if !same {
                return Err(ApiError::conflict(format!(
                    "the task on line {} of `{}` moved or was renamed on the sync server; nothing was claimed or released",
                    task.line, task.path
                )));
            }
        }
        let claimant = self.claimant(actor, handle, None);
        let mut result = ApplyResult::default();
        Ok(
            match self.claim_op_step(op, &claimant, actor, true, &mut result)? {
                Ok(change) => (Ok(result), change),
                Err(reason) => (Err(reason), None),
            },
        )
    }

    /// The title of the task at `at`, as the note has it now.
    fn task_title(&self, at: &TaskRef) -> Option<String> {
        Some(self.note(&at.path)?.tasks.get(at.index)?.title.clone())
    }

    /// The line of the task at `at`, as the note has it now.
    #[must_use]
    pub fn task_line(&self, at: &TaskRef) -> Option<String> {
        let note = self.note(&at.path)?;
        let span = note.tasks.get(at.index)?.location.line_span;
        note.source().get(span.start..span.end).map(str::to_owned)
    }

    /// Completing, cancelling and reopening tasks, stamped `stamp` in `zone`; `false` for the
    /// other ops.
    fn apply_completion_op(
        &mut self,
        op: &Op,
        stamp: &DateValue,
        zone: &jiff::tz::TimeZone,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        match op {
            Op::Complete {
                task,
                outcome,
                option,
            } => {
                let at = self.locate(task)?;
                let outcome = outcome.as_deref();
                // An agent completes only a task it holds, once it is ready (R-3.3.79); the
                // app's person is never restricted.
                let gate = self.agent_completion(actor, std::slice::from_ref(&at));
                // With an option, it is ticked and the decision completed in one change, which
                // continues a run (R-3.1.79, R-3.10.43).
                let applied = self.run_on(
                    &at,
                    &|s, g| {
                        if let Some(gate) = &gate {
                            gate.check(s, &at)?;
                        }
                        match option.as_deref() {
                            Some(o) => ops::decide(s, &at, o, stamp, zone, outcome, g),
                            None => ops::complete(s, &at, stamp, zone, outcome, g),
                        }
                    },
                    actor,
                    result,
                )?;
                result.next = applied
                    .outcome
                    .created_id
                    .and_then(|id| self.index.task_by_id(&id).map(|t| self.row(&t)));
            }
            Op::CompleteSubtasks { task } => {
                // "Complete all subtasks" (R-3.10.28): every open subtask in one change.
                let at = self.locate(task)?;
                // An agent completes only subtasks it holds itself (R-3.3.79; a parent's claim
                // does not cover its subtasks, assumed 2026-12-07, not confirmed).
                let gate = self.agent_completion(actor, std::slice::from_ref(&at));
                self.run_on(
                    &at,
                    &|s, g| {
                        if let Some(gate) = &gate {
                            gate.check_subtasks(s, &at)?;
                        }
                        ops::complete_subtasks(s, &at, stamp, zone, g)
                    },
                    actor,
                    result,
                )?;
            }
            Op::Cancel { task } => {
                let at = self.locate(task)?;
                self.run_on(&at, &|s, g| ops::cancel(s, &at, stamp, g), actor, result)?;
            }
            Op::Reopen { task } => {
                let at = self.locate(task)?;
                self.run_on(&at, &|s, g| ops::reopen(s, &at, g), actor, result)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The ops that address notes rather than existing tasks; `false` for the others.
    fn apply_note_op(
        &mut self,
        op: &Op,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        match op {
            Op::CreateTask { task, target } => {
                // Its times are local in the caller's zone, stored in UTC (R-3.1.62).
                let mut task = task.clone();
                // A `@project` names an existing project, written as its key
                // (docs/proposals/open-vaults-and-unknown-projects.md).
                for (key, value) in &mut task.tokens {
                    if key == "project" {
                        *value = Some(self.existing_project_key(value.as_deref())?);
                    }
                }
                self.store_times(&mut task);
                self.run(&|s, g| ops::create_task(s, &task, target, g), actor, result)?;
            }
            Op::AppendToNote {
                path,
                text,
                heading,
            } => {
                self.run(
                    &|s, _| ops::append_to_note(s, path, text, heading.as_deref()),
                    actor,
                    result,
                )?;
            }
            Op::EditNote {
                path,
                expected,
                edits,
            } => {
                self.find_replace(path, expected.as_ref(), edits, actor, result)?;
            }
            Op::WriteNote {
                vault,
                path,
                expected,
                text,
            } => {
                self.check_vault(vault)?;
                let none = Coauthorship::default();
                self.write_whole_note(path, expected.as_ref(), text, actor, &none, result)?;
            }
            Op::WriteLiveNote {
                vault,
                path,
                expected,
                text,
                session,
                coauthors,
            } => {
                self.check_vault(vault)?;
                // The session's write names its session and co-authors (R-3.6.177); a merge
                // onto a newer text is still this write, so it names them too.
                let credit =
                    Coauthorship::new(Some(actor), coauthors.clone(), Some(session.clone()))
                        .map_err(|e| ApiError::invalid(e.to_string()))?;
                self.write_whole_note(path, expected.as_ref(), text, actor, &credit, result)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A note's whole text written (R-3.10.6): merged onto the current text when the note has
    /// changed since `expected`; a live session's write names `credit` (R-3.6.177).
    fn write_whole_note(
        &mut self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        text: &str,
        actor: &Actor,
        credit: &Coauthorship,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let w = self.write_note_credited(path, expected, text, actor, WriteMode::Merge, credit)?;
        if let Some(r) = w.change {
            result.files.push(WrittenFile {
                path: path.clone(),
                hash: r.after,
            });
            result.change = Some(r.id);
        }
        if let Some(conflicts) = w.merged {
            result.merges.push(NoteMerge {
                path: path.clone(),
                conflicts,
            });
        }
        Ok(())
    }

    /// Find/replace edits (R-3.10.6) with the one implementation MCP uses too
    /// ([`find_replace_edits`]): each `find` is non-empty and occurs exactly once in the note's
    /// current text, and the matches do not overlap.
    fn find_replace(
        &mut self,
        path: &VaultPath,
        expected: Option<&ContentHash>,
        edits: &[FindReplace],
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        if self.vault.read(path)?.is_none() {
            return Err(ApiError::not_found(format!("no note `{path}`")));
        }
        let compute = |text: &str| -> Result<Vec<Edit>, ApiError> {
            find_replace_edits(
                text,
                edits.iter().map(|e| (e.find.as_str(), e.replace.as_str())),
            )
            .map_err(|e| ApiError::invalid(format!("{e} (`{path}`)")))
        };
        let w = self.edit_note(path, expected, actor, &compute)?;
        if let Some(r) = w.change {
            result.files.push(WrittenFile {
                path: path.clone(),
                hash: r.after,
            });
            result.change = Some(r.id);
        }
        Ok(())
    }

    /// Undoes one change as `actor` (R-3.10.7); see [`Session::undo_change`].
    ///
    /// # Errors
    /// `invalid` id, `notFound`, `conflict` when the file has moved on in the same place;
    /// storage errors.
    pub fn undo(&mut self, change: &str, actor: &Actor) -> Result<ApplyResult, ApiError> {
        let id = ChangeId::parse(change).map_err(|e| ApiError::invalid(e.to_string()))?;
        // An agent takes back only its own changes (R-3.10.42).
        self.may_undo(&id, actor)?;
        let record = match self.undo_change(&id, actor)? {
            UndoOutcome::Undone(r) | UndoOutcome::Merged(r) => r,
            UndoOutcome::MovedOn { .. } => {
                return Err(ApiError::conflict(
                    "the file has changed in the same place since; undo it by hand",
                ));
            }
        };
        Ok(ApplyResult {
            files: vec![WrittenFile {
                path: record.path.clone(),
                hash: record.after,
            }],
            change: Some(record.id),
            ..ApplyResult::default()
        })
    }

    fn capture_context(
        &self,
        locale: &str,
        date_order: Option<DateOrder>,
    ) -> Result<CaptureContext, ApiError> {
        let grammar = Grammar::for_locale(locale)
            .ok_or_else(|| ApiError::invalid(format!("no capture grammar for `{locale}` yet")))?;
        // The user's date format reads numeric dates; the words stay the locale's (R-3.7.12).
        let grammar = match date_order {
            Some(order) => grammar.with_date_order(order),
            None => grammar,
        };
        Ok(CaptureContext::new(
            self.now(),
            self.vault.config().week_start,
            grammar,
        ))
    }

    /// Quick capture parsed as typed (SPEC 3.7), without writing, with its `#Name` project
    /// looked up (R-3.7.15). With `date_order` (the user's date format), numeric dates are
    /// read in that order instead of the locale's (R-3.7.12).
    ///
    /// # Errors
    /// `invalid` for a locale with no grammar.
    pub fn capture_preview(
        &self,
        text: &str,
        ignored: &[Span],
        locale: &str,
        date_order: Option<DateOrder>,
    ) -> Result<CapturePreview, ApiError> {
        let ctx = self.capture_context(locale, date_order)?;
        let ranges: Vec<Range<usize>> = ignored.iter().map(|s| s.range()).collect();
        let mut preview = capture::parse_with_ignored(text, &ctx, &ranges);
        self.resolve_capture_project(&mut preview);
        Ok(preview)
    }

    pub(super) fn capture_target(&self, name: &str) -> Result<Target, ApiError> {
        // A project by title, folder name or key, ignoring case and accents (R-3.7.15).
        if let Some((key, _)) = self.project_named(name) {
            return Ok(Target::Project { key, section: None });
        }
        self.index
            .resolve_name(name)
            .map(|path| Target::Note {
                path,
                heading: None,
            })
            .ok_or_else(|| ApiError::not_found(format!("no note or project is called `{name}`")))
    }

    /// [`Op::ClearProject`] as `actor`: the task's `@project` token removed, and a top-level
    /// task whose project is its folder's moved to the Inbox; nothing for a task with no project
    /// and no token.
    ///
    /// # Errors
    /// `invalid` for a subtask that has its parent's project (field `task`, refusal
    /// `parentsProject`); `notFound` for a
    /// missing task; storage errors.
    fn clear_project(
        &mut self,
        task: &TaskAddress,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let at = self.locate(task)?;
        let (parent, token) = self
            .notes
            .get(&at.path)
            .and_then(|n| n.tasks.get(at.index))
            .map(|t| (t.parent, t.tokens.iter().any(|k| k.key == "project")))
            .ok_or_else(|| ApiError::not_found("no task at that address"))?;
        // The project it has without a token of its own: its parent's, else its folder's.
        let underneath = match parent {
            Some(p) => self.index.task_project(&at.path, p).is_some(),
            None => self
                .index
                .projects_resolved()
                .project_at(&at.path)
                .is_some(),
        };
        if underneath && parent.is_some() {
            return Err(ApiError::invalid(
                "a subtask belongs to its parent task's project: take the parent out of the \
                 project, or move the subtask out from under it",
            )
            .with_field("task")
            .with_refusal(Refusal::ParentsProject));
        }
        if !underneath && !token {
            return Ok(());
        }
        let applied = self.run_on(
            &at,
            &|s, g| ops::clear_project(s, &at, underneath, g),
            actor,
            result,
        )?;
        // Moving to the Inbox creates Inbox.md when it is missing; the app reloads its files then.
        result.created = super::files::created_path(&applied);
        Ok(())
    }
}

impl Session {
    /// The ops that are token changes on one task (`field_changes`), `p`, `status` and `project`
    /// checked (R-3.1.18, R-3.1.66), a title edit and taking a task out of its project; `false` for
    /// the others.
    fn apply_field_op(
        &mut self,
        op: &Op,
        zone: &jiff::tz::TimeZone,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<bool, ApiError> {
        if let Op::EditTitle { .. } = op {
            // The title, and the project its `#Name` names (R-3.7.15).
            self.edit_title(op, actor, result)?;
            return Ok(true);
        }
        if let Op::ClearProject { task } = op {
            // "No project" (docs/proposals/open-vaults-and-unknown-projects.md §3).
            self.clear_project(task, actor, result)?;
            return Ok(true);
        }
        let Some((task, changes)) = field_changes(op)? else {
            return Ok(false);
        };
        let changes = self.checked_fields(changes)?;
        let at = self.locate(task)?;
        // Times given without a zone are the viewer's local ones, stored in UTC (R-3.1.62).
        self.run_on(
            &at,
            &|set, g| {
                let (_, t) = set.task(&at)?;
                let changes = ops::stored_changes(&changes, Some(t), zone);
                ops::update_task(set, &at, &changes, g)
            },
            actor,
            result,
        )?;
        Ok(true)
    }

    /// The status menu's choice for `task` as `actor` (R-3.1.66): a status of the vault, spelt
    /// as it spells it, or `None` for no status (removes `@status`).
    ///
    /// # Errors
    /// `invalid` for a status the vault does not define; as [`Session::apply_ops`].
    fn set_task_status(
        &mut self,
        task: &TaskAddress,
        status: Option<&str>,
        actor: &Actor,
        result: &mut ApplyResult,
    ) -> Result<(), ApiError> {
        let at = self.locate(task)?;
        let status = status.map(|name| self.defined_status(name)).transpose()?;
        self.run_on(
            &at,
            &|s, g| ops::set_task_status(s, &at, status.as_deref(), g),
            actor,
            result,
        )?;
        Ok(())
    }

    /// `name` as the vault's statuses spell it (R-3.1.66).
    ///
    /// # Errors
    /// `invalid` for a name the vault does not define.
    pub fn defined_status(&self, name: &str) -> Result<String, ApiError> {
        let statuses = self.vault.config().statuses();
        crate::model::defined_status(&statuses, name)
            .map(str::to_owned)
            .ok_or_else(|| {
                ApiError::invalid(format!(
                    "`{}` is not a status of this vault (it has: {})",
                    name.trim(),
                    statuses.join(", ")
                ))
                .with_field("status")
            })
    }

    /// `changes` with `p`, `status` and `project` checked (R-3.1.18, R-3.1.66): a priority must
    /// be `high`, `medium` or `low`, a status one the vault defines, written as its config
    /// spells it, and a project one that exists, by key or by title or folder name, written as
    /// its key (R-3.3.45; docs/proposals/open-vaults-and-unknown-projects.md).
    ///
    /// # Errors
    /// `invalid` for any other priority or status, or a project with no value; `notFound`
    /// (field `project`) for a project that does not exist.
    pub fn checked_fields(&self, changes: Vec<FieldChange>) -> Result<Vec<FieldChange>, ApiError> {
        changes
            .into_iter()
            .map(|c| match c {
                FieldChange::Set { key, value } | FieldChange::Add { key, value } if key == "p" => {
                    match value.as_deref().map(str::parse::<crate::model::Priority>) {
                        Some(Ok(_)) => Ok(FieldChange::Set { key, value }),
                        _ => Err(ApiError::invalid(format!(
                            "the priority must be high, medium or low, not `{}`",
                            value.unwrap_or_default()
                        ))
                        .with_field("p")),
                    }
                }
                FieldChange::Set { key, value } | FieldChange::Add { key, value }
                    if key == "status" =>
                {
                    let name = value.ok_or_else(|| {
                        ApiError::invalid("a status needs a name").with_field("status")
                    })?;
                    Ok(FieldChange::Set {
                        key,
                        value: Some(self.defined_status(&name)?),
                    })
                }
                FieldChange::Set { key, value } | FieldChange::Add { key, value }
                    if key == "project" =>
                {
                    Ok(FieldChange::Set {
                        value: Some(self.existing_project_key(value.as_deref())?),
                        key,
                    })
                }
                other => Ok(other),
            })
            .collect()
    }
}

/// The token changes a field op stands for, with its task; `None` for other ops.
fn field_changes(op: &Op) -> Result<Option<(&TaskAddress, Vec<FieldChange>)>, ApiError> {
    let field = |key: &str, value: Option<String>| match value {
        Some(v) => FieldChange::Set {
            key: key.to_owned(),
            value: Some(v),
        },
        None => FieldChange::Remove {
            key: key.to_owned(),
        },
    };
    Ok(match op {
        Op::SetTitle { task, title } => Some((
            task,
            vec![FieldChange::Title {
                title: title.clone(),
            }],
        )),
        Op::SetPriority { task, priority } => Some((
            task,
            vec![field("p", priority.map(|p| p.as_str().to_owned()))],
        )),
        Op::UpdateTask { task, changes } => Some((task, changes.clone())),
        Op::SetRepeat {
            task,
            repeat,
            from_completion,
        } => {
            let value = repeat
                .as_ref()
                .map(|r| super::lists::rule_text(r, *from_completion))
                .transpose()?;
            Some((task, vec![field("every", value)]))
        }
        _ => None,
    })
}

/// `who` as "Give this to an agent" assigns it (R-3.10.34): an agent (`agent:<name>`), else
/// `invalid` on `assign`.
fn agent_assignee(who: &str) -> Result<(), ApiError> {
    who.parse::<Actor>()
        .ok()
        .filter(|a| matches!(a, Actor::Agent(_)))
        .map(|_| ())
        .ok_or_else(|| {
            ApiError::invalid(format!("`{who}` is not an agent (`agent:<name>`)"))
                .with_field("assign")
        })
}

/// The task a claim or release names.
fn claim_address(op: &Op) -> Result<&TaskAddress, ApiError> {
    match op {
        Op::ClaimTask { task, .. } | Op::ReleaseClaim { task } => Ok(task),
        _ => Err(ApiError::invalid("not a claim op")),
    }
}
