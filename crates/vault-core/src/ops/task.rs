//! Editing one task in place: ids, fields, status, completion (R-3.1.42, R-3.1.45, R-3.1.46).

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::series::next_instance_line;
use super::set::{NoteSet, TaskRef};
use super::{Changes, Ids, OpError, OpOutcome, OpWarning};
use crate::format::{
    Edit, add_token_in_line, parse_task_line, remove_token_in_line, set_status_in_line,
    set_token_in_line,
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
    /// Replace the title; the tokens stay, in their order, after it. A struct variant, so the
    /// internally tagged JSON (`{"kind": "title", "title": "…"}`) can carry it: serde cannot
    /// tag a newtype holding a string.
    Title {
        /// The new title.
        title: String,
    },
}

/// What [`id_of_line`] found.
enum LineId {
    Valid(TaskId),
    Invalid(String),
    Missing,
}

fn id_of_line(line: &str) -> LineId {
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
    let (note, t) = set.task(task)?;
    let original = &note.source()[t.location.line_span.range()];
    let mut line = original.to_owned();
    // Setting `@status` reopens a closed task (R-3.1.66).
    let sets_status = changes_to_make.iter().any(|c| {
        matches!(c, FieldChange::Set { key, value: Some(_) } if key == KnownKey::Status.as_str())
    });
    if sets_status && t.status != TaskStatus::Open {
        line = reopened_line(&line)?;
    }
    for c in changes_to_make {
        line = match c {
            FieldChange::Set { key, value } => set_token_in_line(&line, key, value.as_deref())?,
            FieldChange::Add { key, value } => add_token_in_line(&line, key, value.as_deref())?,
            FieldChange::Remove { key } => remove_token_in_line(&line, key)?,
            FieldChange::Title { title } => set_title(&line, title)?,
        };
    }
    finish(set, task, t.location.line_span, original, &line, id_gen)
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
    let (note, t) = set.task(task)?;
    let stamp = when.to_string();
    if t.status == status {
        return Ok(OpOutcome {
            task_id: t.id(),
            ..OpOutcome::default()
        });
    }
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
    let mut ids = Ids::new(set, id_gen);
    let (line, id) = with_id(&line, &mut ids)?;
    let mut changes = Changes::default();
    changes.edit(&task.path, Edit::replace(span, line.clone()));
    let mut out = OpOutcome {
        task_id: id.clone(),
        ..OpOutcome::default()
    };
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
    out.changes = changes.into_vec();
    Ok(out)
}

/// Completes a task (R-3.1.46, R-3.1.47): `[x]` and `@done(when)`; for a task with a valid
/// `@every`, the next instance is inserted directly above it with a new id and `@prev`, counted
/// from `when`'s date in `zone` and its times moved in `zone`, the completer's zone (R-3.1.62).
///
/// # Errors
/// As [`set_status`].
pub fn complete(
    set: &NoteSet<'_>,
    task: &TaskRef,
    when: &DateValue,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    set_status(set, task, TaskStatus::Done, when, zone, id_gen)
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
