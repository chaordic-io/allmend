// SPDX-License-Identifier: AGPL-3.0-or-later
//! Editing one task in place: ids, fields, status, completion (R-3.1.42, R-3.1.45, R-3.1.46).

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::series::next_instance_line;
use super::set::{NoteSet, TaskRef};
use super::{Changes, Ids, OpError, OpOutcome, OpWarning};
use crate::format::{
    Edit, add_token_in_line, parse_task_line, remove_token_in_line, remove_token_value_in_line,
    set_status_in_line, set_token_in_line,
};
use crate::ids::{IdGen, TaskId};
use crate::model::{DateValue, KnownKey, TaskStatus};
use crate::recurrence::Rule;

/// One change to a task's fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum FieldChange {
    /// Set a token (rewritten in place, or inserted at its canonical position); `None` makes a
    /// flag.
    Set {
        /// The key.
        key: String,
        /// The value.
        value: Option<String>,
    },
    /// Add another token with this key (for `@remind`, `@assign`).
    Add {
        /// The key.
        key: String,
        /// The value.
        value: Option<String>,
    },
    /// Remove every token with this key.
    Remove {
        /// The key.
        key: String,
    },
    /// Remove every token with this key whose value, trimmed, is `value`: one value of a set
    /// such as `@blocked-by` (R-3.1.70, R-3.3.78).
    RemoveValue {
        /// The key.
        key: String,
        /// The value.
        value: String,
    },
    /// Replace the title; the tokens stay, in their order, after it. A struct variant, so the
    /// internally tagged JSON (`{"kind": "title", "title": "…"}`) can carry it: serde cannot
    /// tag a newtype holding a string.
    Title {
        /// The new title.
        title: String,
    },
}

/// What [`id_of_line`] found.
pub(crate) enum LineId {
    Valid(TaskId),
    Invalid(String),
    Missing,
}

pub(crate) fn id_of_line(line: &str) -> LineId {
    let Some(p) = parse_task_line(line) else {
        return LineId::Missing;
    };
    match p.tokens.iter().find(|t| t.key == KnownKey::Id.as_str()) {
        None => LineId::Missing,
        Some(t) => match t.value.as_deref().map(TaskId::parse) {
            Some(Ok(id)) => LineId::Valid(id),
            _ => LineId::Invalid(t.value.clone().unwrap_or_default()),
        },
    }
}

/// The line with an `@id`, adding a new one if it has none (R-3.1.42). An invalid `@id` is
/// left alone: the line comes back unchanged with no id.
pub(crate) fn with_id(line: &str, ids: &mut Ids<'_>) -> Result<(String, Option<TaskId>), OpError> {
    match id_of_line(line) {
        LineId::Valid(id) => Ok((line.to_owned(), Some(id))),
        LineId::Invalid(_) => Ok((line.to_owned(), None)),
        LineId::Missing => {
            let id = ids.task_id()?;
            Ok((
                set_token_in_line(line, KnownKey::Id.as_str(), Some(id.as_str()))?,
                Some(id),
            ))
        }
    }
}

/// The warning for a task whose `@id` is invalid, if it is.
pub(crate) fn invalid_id_warning(line: &str, task: &TaskRef) -> Option<OpWarning> {
    match id_of_line(line) {
        LineId::Invalid(value) => Some(OpWarning::InvalidId {
            task: task.clone(),
            value,
        }),
        _ => None,
    }
}

/// Adds an `@id` to a task that has none (R-3.1.42). A task with a valid id is unchanged; one
/// whose `@id` value is invalid is never overwritten.
///
/// # Errors
/// [`OpError::InvalidId`] for an invalid existing value; a missing task; id exhaustion.
pub fn ensure_id(
    set: &NoteSet<'_>,
    task: &TaskRef,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let line = &note.source()[t.location.line_span.range()];
    if let LineId::Invalid(v) = id_of_line(line) {
        return Err(OpError::InvalidId(v));
    }
    let mut ids = Ids::new(set, id_gen);
    let (new, id) = with_id(line, &mut ids)?;
    let mut changes = Changes::default();
    if new != line {
        changes.edit(&task.path, Edit::replace(t.location.line_span, new));
    }
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: id,
        ..OpOutcome::default()
    })
}

fn set_title(line: &str, title: &str) -> Result<String, OpError> {
    let parsed = parse_task_line(line).ok_or_else(|| OpError::InvalidTitle(title.to_owned()))?;
    let title = title.trim();
    if title.contains(['\n', '\r']) {
        return Err(OpError::InvalidTitle(title.to_owned()));
    }
    let mut out = line[..parsed.checkbox + 2].to_owned();
    if !title.is_empty() {
        out.push(' ');
        out.push_str(title);
    }
    for t in &parsed.tokens {
        out.push(' ');
        out.push_str(&line[t.span.range()]);
    }
    let back = parse_task_line(&out).ok_or_else(|| OpError::InvalidTitle(title.to_owned()))?;
    let same_tokens = back
        .tokens
        .iter()
        .map(|t| (&t.key, &t.value))
        .eq(parsed.tokens.iter().map(|t| (&t.key, &t.value)));
    if back.title != title || !same_tokens {
        return Err(OpError::InvalidTitle(title.to_owned()));
    }
    Ok(out)
}

/// Applies field changes to a task's line, in order, and adds an `@id` if it has none
/// (R-3.1.45). Only that line changes.
///
/// # Errors
/// A token or title that cannot be written; a missing task.
pub fn update_task(
    set: &NoteSet<'_>,
    task: &TaskRef,
    changes_to_make: &[FieldChange],
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    // Setting `@status` reopens a closed task (R-3.1.66).
    let sets_status = changes_to_make.iter().any(|c| {
        matches!(c, FieldChange::Set { key, value: Some(_) } if key == KnownKey::Status.as_str())
    });
    edit_line(set, task, sets_status, changes_to_make, id_gen)
}

/// The task's line with `changes_to_make` applied, reopened first when `reopen` and the task is
/// closed, with an `@id` when it has none.
pub(super) fn edit_line(
    set: &NoteSet<'_>,
    task: &TaskRef,
    reopen: bool,
    changes_to_make: &[FieldChange],
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let original = &note.source()[t.location.line_span.range()];
    let line = if reopen && t.status != TaskStatus::Open {
        reopened_line(original)?
    } else {
        original.to_owned()
    };
    let line = with_changes(line, changes_to_make)?;
    finish(set, task, t.location.line_span, original, &line, id_gen)
}

/// `line` with `changes` applied, in order, as [`update_task`] applies them.
pub(super) fn with_changes(mut line: String, changes: &[FieldChange]) -> Result<String, OpError> {
    for c in changes {
        line = match c {
            FieldChange::Set { key, value } => set_token_in_line(&line, key, value.as_deref())?,
            FieldChange::Add { key, value } => add_token_in_line(&line, key, value.as_deref())?,
            FieldChange::Remove { key } => remove_token_in_line(&line, key)?,
            FieldChange::RemoveValue { key, value } => {
                remove_token_value_in_line(&line, key, value)?
            }
            FieldChange::Title { title } => set_title(&line, title)?,
        };
    }
    Ok(line)
}

/// `line` reopened as R-3.1.46 reopens: `[ ]`, without `@done` or `@cancelled`.
fn reopened_line(line: &str) -> Result<String, OpError> {
    let line = set_status_in_line(line, TaskStatus::Open)?;
    let line = remove_token_in_line(&line, KnownKey::Done.as_str())?;
    Ok(remove_token_in_line(&line, KnownKey::Cancelled.as_str())?)
}

/// The status menu's in-between status (R-3.1.66): `Some(name)` sets `@status(name)`,
/// `None` removes it; either reopens a done or cancelled task first. The name is written as given:
/// the session checks it against the vault's statuses and spells it as they do. Only the task
/// line changes.
///
/// # Errors
/// A value that cannot be written; a missing task.
pub fn set_task_status(
    set: &NoteSet<'_>,
    task: &TaskRef,
    status: Option<&str>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let original = &note.source()[t.location.line_span.range()];
    let mut line = if t.status == TaskStatus::Open {
        original.to_owned()
    } else {
        reopened_line(original)?
    };
    let key = KnownKey::Status.as_str();
    line = match status {
        Some(name) if t.status_token() != Some(name) || t.status != TaskStatus::Open => {
            set_token_in_line(&line, key, Some(name))?
        }
        Some(_) => line,
        None => remove_token_in_line(&line, key)?,
    };
    finish(set, task, t.location.line_span, original, &line, id_gen)
}

/// A token value given by the app, CLI or MCP as it is stored (R-3.1.62): a `@start`, `@due`
/// or `@remind` time without a zone is a local time in `zone`, written in UTC, and a time with
/// an offset is written in UTC. `kept` are the values the task already has for that key: one
/// of them given again is kept as written, so re-sending a list of reminders never rewrites a
/// floating one. Any other value is returned as it is.
#[must_use]
pub fn stored_value(key: &str, value: &str, zone: &TimeZone, kept: &[&str]) -> String {
    if !KnownKey::key_takes_times(key) || kept.contains(&value) {
        return value.to_owned();
    }
    value
        .parse::<DateValue>()
        .map_or_else(|_| value.to_owned(), |v| v.stored(zone).to_string())
}

/// `changes` with each time value stored as [`stored_value`] says, against the task's current
/// tokens `task` (none for a new task).
#[must_use]
pub fn stored_changes(
    changes: &[FieldChange],
    task: Option<&crate::model::Task>,
    zone: &TimeZone,
) -> Vec<FieldChange> {
    let store = |key: &String, value: &Option<String>| {
        let kept: Vec<&str> = task
            .into_iter()
            .flat_map(|t| t.tokens_with(key))
            .filter_map(|t| t.value.as_deref())
            .collect();
        value.as_deref().map(|v| stored_value(key, v, zone, &kept))
    };
    changes
        .iter()
        .map(|c| match c {
            FieldChange::Set { key, value } => FieldChange::Set {
                key: key.clone(),
                value: store(key, value),
            },
            FieldChange::Add { key, value } => FieldChange::Add {
                key: key.clone(),
                value: store(key, value),
            },
            other => other.clone(),
        })
        .collect()
}

/// Sets or clears a task's due date (R-3.6.14): a time its `@due` has is kept as the same
/// local time of day on the new date, in `zone` (the caller's) for a time in UTC or with an
/// offset, which is then written in UTC (R-3.1.62); a floating time stays as written.
///
/// # Errors
/// A token that cannot be written; a missing task.
pub fn set_due(
    set: &NoteSet<'_>,
    task: &TaskRef,
    due: Option<Date>,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (_, t) = set.task(task)?;
    let key = KnownKey::Due.as_str().to_owned();
    let change = match due {
        None => FieldChange::Remove { key },
        Some(date) => FieldChange::Set {
            key,
            value: Some(
                t.due()
                    .map_or(DateValue::Date(date), |d| d.on_local_date(date, zone))
                    .to_string(),
            ),
        },
    };
    update_task(set, task, &[change], id_gen)
}

/// Sets or clears the time of a task's `@due` (R-3.6.14): `time` is a local time in `zone`
/// (the caller's) on the due date as the caller sees it, written in UTC (R-3.1.62); clearing
/// it keeps that date.
///
/// # Errors
/// [`OpError::NoDue`] for a task without a due date; as [`update_task`].
pub fn set_due_time(
    set: &NoteSet<'_>,
    task: &TaskRef,
    time: Option<jiff::civil::Time>,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (_, t) = set.task(task)?;
    let current = t.due().ok_or(OpError::NoDue)?;
    let value = DateValue::from_local(current.local_date(zone), time, zone);
    let change = FieldChange::Set {
        key: KnownKey::Due.as_str().to_owned(),
        value: Some(value.to_string()),
    };
    update_task(set, task, &[change], id_gen)
}

/// Writes `line` over the task line, with an id added, and reports an invalid id.
fn finish(
    set: &NoteSet<'_>,
    task: &TaskRef,
    span: crate::model::Span,
    original: &str,
    line: &str,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let mut ids = Ids::new(set, id_gen);
    let (line, id) = with_id(line, &mut ids)?;
    let mut changes = Changes::default();
    if line != original {
        changes.edit(&task.path, Edit::replace(span, line.clone()));
    }
    let warnings = invalid_id_warning(&line, task).into_iter().collect();
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: id,
        created_id: None,
        warnings,
    })
}

/// Sets a task's status (R-3.1.46): done adds `@done(when)` (and runs recurrence, see
/// [`complete`]); cancelled adds `@cancelled(when)`; both remove `@status` (R-3.1.65); open removes both dates. The other completion
/// token is removed. A task already in that status is unchanged. `when` is the completion's
/// value as written: the instant in UTC (`2026-11-27T16:52Z`, R-3.1.62) from the app, CLI and
/// MCP, or a date an agent gave; the next instance counts from its date in `zone`, the
/// completer's local completion date (R-3.1.47).
///
/// # Errors
/// A missing task; id exhaustion.
pub fn set_status(
    set: &NoteSet<'_>,
    task: &TaskRef,
    status: TaskStatus,
    when: &DateValue,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (_, t) = set.task(task)?;
    if t.status == status {
        return Ok(OpOutcome {
            task_id: t.id(),
            ..OpOutcome::default()
        });
    }
    let mut ids = Ids::new(set, id_gen);
    let mut changes = Changes::default();
    let mut out = OpOutcome::default();
    let id = status_edits(
        set,
        task,
        status,
        when,
        zone,
        &mut ids,
        &mut changes,
        &mut out,
    )?;
    out.task_id = id;
    out.changes = changes.into_vec();
    Ok(out)
}

/// Sets several tasks' statuses as [`set_status`] sets one, in one change: each task already in
/// its status is left as it is. The outcome's `task_id` is the id of `report`, one of `tasks`,
/// as [`set_status`] would give it, whatever order the tasks come in.
///
/// # Errors
/// A missing task; id exhaustion.
pub(crate) fn set_statuses(
    set: &NoteSet<'_>,
    tasks: &[(TaskRef, TaskStatus)],
    report: &TaskRef,
    when: &DateValue,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let mut ids = Ids::new(set, id_gen);
    let mut changes = Changes::default();
    let mut out = OpOutcome::default();
    let mut reported = None;
    for (task, status) in tasks {
        let t = set.task(task)?.1;
        let id = if t.status == *status {
            t.id()
        } else {
            status_edits(
                set,
                task,
                *status,
                when,
                zone,
                &mut ids,
                &mut changes,
                &mut out,
            )?
        };
        if task == report {
            reported = id;
        }
    }
    out.task_id = reported;
    out.changes = changes.into_vec();
    Ok(out)
}

/// The edits of [`set_status`] for one task whose status differs, added to `changes`; the
/// task's id, and a next instance's in `out.created_id`.
#[allow(clippy::too_many_arguments)] // one task's status change, shared by `set_status` and `complete_subtasks`
fn status_edits(
    set: &NoteSet<'_>,
    task: &TaskRef,
    status: TaskStatus,
    when: &DateValue,
    zone: &TimeZone,
    ids: &mut Ids<'_>,
    changes: &mut Changes,
    out: &mut OpOutcome,
) -> Result<Option<TaskId>, OpError> {
    let (note, t) = set.task(task)?;
    let stamp = when.to_string();
    let span = t.location.line_span;
    let original = &note.source()[span.range()];
    let done = KnownKey::Done.as_str();
    let cancelled = KnownKey::Cancelled.as_str();
    let mut line = set_status_in_line(original, status)?;
    match status {
        TaskStatus::Open => {
            line = remove_token_in_line(&line, done)?;
            line = remove_token_in_line(&line, cancelled)?;
        }
        TaskStatus::Cancelled => {
            line = remove_token_in_line(&line, done)?;
            line = remove_token_in_line(&line, KnownKey::Status.as_str())?;
            line = set_token_in_line(&line, cancelled, Some(&stamp))?;
        }
        TaskStatus::Done => {
            line = remove_token_in_line(&line, cancelled)?;
            line = remove_token_in_line(&line, KnownKey::Status.as_str())?;
            line = set_token_in_line(&line, done, Some(&stamp))?;
        }
    }
    let (line, id) = with_id(&line, ids)?;
    changes.edit(&task.path, Edit::replace(span, line.clone()));
    out.warnings.extend(invalid_id_warning(&line, task));
    if status == TaskStatus::Done
        && let Some(rule_text) = t.every()
    {
        match (rule_text.parse::<Rule>(), &id) {
            (Ok(_), Some(id)) => {
                let new_id = ids.task_id()?;
                let completed_on = when.local_date(zone);
                if let Some(next) = next_instance_line(original, id, &new_id, completed_on, zone) {
                    changes.edit(&task.path, Edit::insert(span.start, format!("{next}\n")));
                    out.created_id = Some(new_id);
                }
            }
            (Err(_), _) => out.warnings.push(OpWarning::InvalidRecurrence {
                task: task.clone(),
                rule: rule_text.to_owned(),
            }),
            (Ok(_), None) => {}
        }
    }
    Ok(id)
}

/// The indexes of the open subtasks, at any depth, of the task at `index` of `note`, in note
/// order: the subtree follows the task, every later task whose parent is in it, up to the first
/// that is not (R-3.1.19).
pub(crate) fn open_subtasks(note: &crate::format::ParsedNote, index: usize) -> Vec<usize> {
    note.tasks
        .iter()
        .enumerate()
        .skip(index + 1)
        .take_while(|(_, sub)| sub.parent.is_some_and(|p| p >= index))
        .filter(|(_, sub)| sub.status == TaskStatus::Open)
        .map(|(i, _)| i)
        .collect()
}

/// Completes every open subtask of a task, at any depth, as [`complete`] completes one, in one
/// change of its note (R-3.10.28, "Complete all subtasks"); the task itself is left as it is,
/// and so are its done and cancelled subtasks. A task without open subtasks changes nothing.
/// Each recurring subtask gets its next instance; `created_id` names only the last of them in
/// note order, since there may be several (no caller reads it for this operation).
///
/// # Errors
/// A missing task; id exhaustion.
pub fn complete_subtasks(
    set: &NoteSet<'_>,
    task: &TaskRef,
    when: &DateValue,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let mut out = OpOutcome {
        task_id: t.id(),
        ..OpOutcome::default()
    };
    let open = open_subtasks(note, task.index);
    if open.is_empty() {
        return Ok(out);
    }
    let mut ids = Ids::new(set, id_gen);
    let mut changes = Changes::default();
    for index in open {
        let sub = TaskRef {
            path: task.path.clone(),
            index,
        };
        status_edits(
            set,
            &sub,
            TaskStatus::Done,
            when,
            zone,
            &mut ids,
            &mut changes,
            &mut out,
        )?;
    }
    out.changes = changes.into_vec();
    Ok(out)
}

/// Completes a task (R-3.1.46, R-3.1.47): `[x]` and `@done(when)`; for a task with a valid
/// `@every`, the next instance is inserted directly above it with a new id and `@prev`, counted
/// from `when`'s date in `zone` and its times moved in `zone`, the completer's zone (R-3.1.62).
/// With `outcome`, the task's Outcome is written in the same change (R-3.1.71): an existing one
/// replaced, a blank one writing nothing; a task already done gets only the Outcome. A decision
/// of a run (or an option of one) done with one option ticked continues the run in the same
/// change (R-3.1.79, `ops::continue_run`).
///
/// # Errors
/// As [`set_status`]; [`OpError::InvalidOutcome`] for an Outcome with a line break, or one
/// that would not read back as the task's Outcome.
pub fn complete(
    set: &NoteSet<'_>,
    task: &TaskRef,
    when: &DateValue,
    zone: &TimeZone,
    outcome: Option<&str>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let done = complete_with_outcome(set, task, when, zone, outcome, id_gen)?;
    // A decision of a run continues it in the same change (R-3.1.79); any other task is done.
    if !super::procedure::in_run(set, task) || done.changes.is_empty() {
        return Ok(done);
    }
    let id = set.task(task)?.1.id();
    super::procedure::then(
        set,
        done,
        &|s, g| super::procedure::continue_after(s, task, id.as_ref(), when, zone, g),
        id_gen,
    )
}

fn complete_with_outcome(
    set: &NoteSet<'_>,
    task: &TaskRef,
    when: &DateValue,
    zone: &TimeZone,
    outcome: Option<&str>,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let mut out = set_status(set, task, TaskStatus::Done, when, zone, id_gen)?;
    let Some(text) = outcome else {
        return Ok(out);
    };
    let (note, _) = set.task(task)?;
    let Some(edit) = note
        .outcome_edit(task.index, text)
        .map_err(OpError::InvalidOutcome)?
    else {
        return Ok(out);
    };
    // The Outcome joins the status edits to the task's note; every other change is kept.
    let existing = out.changes.iter_mut().find_map(|c| match c {
        super::FileChange::Edit { path, edits } if *path == task.path => Some(edits),
        _ => None,
    });
    if let Some(edits) = existing {
        edits.push(edit);
    } else {
        out.changes.push(super::FileChange::Edit {
            path: task.path.clone(),
            edits: vec![edit],
        });
        out.changes.sort_by(|a, b| a.path().cmp(b.path()));
    }
    Ok(out)
}

/// Cancels a task: `[-]` and `@cancelled(when)` (R-3.1.46). No next instance is made.
///
/// # Errors
/// As [`set_status`].
pub fn cancel(
    set: &NoteSet<'_>,
    task: &TaskRef,
    when: &DateValue,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    set_status(
        set,
        task,
        TaskStatus::Cancelled,
        when,
        &TimeZone::UTC,
        id_gen,
    )
}

/// Reopens a task: `[ ]`, without `@done` or `@cancelled` (R-3.1.46).
///
/// # Errors
/// As [`set_status`].
pub fn reopen(
    set: &NoteSet<'_>,
    task: &TaskRef,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    // Reopening writes no date; the value is not used.
    let unused = DateValue::Date(Date::constant(2000, 1, 1));
    set_status(set, task, TaskStatus::Open, &unused, &TimeZone::UTC, id_gen)
}
