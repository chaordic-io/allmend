// SPDX-License-Identifier: AGPL-3.0-or-later
//! Adding and removing a task's blockers (R-3.1.70, R-3.10.29): `@blocked-by(<id>)` on the
//! task's line, the blocker given an `@id` when it has none. Only those lines change.

use super::task::{LineId, id_of_line, invalid_id_warning, with_changes, with_id};
use super::{Changes, FieldChange, Ids, NoteSet, OpError, OpOutcome, TaskRef};
use crate::format::{Edit, add_token_in_line, parse_task_line, remove_token_value_in_line};
use crate::ids::{IdGen, TaskId};
use crate::model::KnownKey;

/// Makes `blocker` a blocker of `task` (R-3.10.29): the blocker gets an `@id` if it has none
/// (its line only, R-3.1.42), then the task's line gets `@blocked-by(<that id>)` after its
/// last `@blocked-by`, else at the token's canonical place (R-3.1.27), and its own `@id` if it
/// has none. A blocker already on the task writes nothing.
///
/// # Errors
/// [`OpError::OwnBlocker`] when `blocker` is `task`; [`OpError::InvalidId`] for a blocker whose
/// `@id` is invalid; [`OpError::DuplicateBlockerId`] for one whose `@id` resolves to another
/// task (a duplicate id); a missing task; id exhaustion.
pub fn add_blocker(
    set: &NoteSet<'_>,
    task: &TaskRef,
    blocker: &TaskRef,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    refuse_own(task, blocker)?;
    let (tnote, t) = set.task(task)?;
    let (bnote, b) = set.task(blocker)?;
    let blocker_was = &bnote.source()[b.location.line_span.range()];
    match id_of_line(blocker_was) {
        LineId::Invalid(v) => return Err(OpError::InvalidId(v)),
        // A duplicate id (a copied line, until `lint --fix`) that resolves to another task, the
        // task itself or a third one (R-3.1.70), would link that task instead: refused, every
        // `@id` kept (assumed 2026-11-29, not confirmed).
        LineId::Valid(id) if set.find_task(&id).as_ref() != Some(blocker) => {
            return Err(OpError::DuplicateBlockerId(id.to_string()));
        }
        LineId::Valid(_) | LineId::Missing => {}
    }
    let task_was = &tnote.source()[t.location.line_span.range()];
    let mut ids = Ids::new(set, id_gen);
    let (blocker_line, bid) = with_id(blocker_was, &mut ids)?;
    let Some(bid) = bid else {
        return Err(OpError::InvalidId(String::new()));
    };
    if blocks(&t.blocked_by(), &bid) {
        return Ok(OpOutcome {
            task_id: t.id(),
            ..OpOutcome::default()
        });
    }
    let with_blocker =
        add_token_in_line(task_was, KnownKey::BlockedBy.as_str(), Some(bid.as_str()))?;
    let (task_line, task_id) = with_id(&with_blocker, &mut ids)?;
    let mut changes = Changes::default();
    if blocker_line != blocker_was {
        changes.edit(
            &blocker.path,
            Edit::replace(b.location.line_span, blocker_line),
        );
    }
    changes.edit(
        &task.path,
        Edit::replace(t.location.line_span, task_line.clone()),
    );
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id,
        created_id: None,
        warnings: invalid_id_warning(&task_line, task).into_iter().collect(),
    })
}

/// A task cannot be its own blocker (R-3.10.29, R-3.3.78).
fn refuse_own(task: &TaskRef, blocker: &TaskRef) -> Result<(), OpError> {
    if task == blocker {
        return Err(OpError::OwnBlocker);
    }
    Ok(())
}

/// Whether `id` is among a task's blockers `has` already: one there is kept once (R-3.10.29,
/// R-3.3.78).
fn blocks(has: &[&str], id: &TaskId) -> bool {
    has.contains(&id.as_str())
}

/// A blocker id as given to MCP's `update_task` or `allmend edit` (R-3.3.78): trimmed,
/// without a leading `@`, as the task ids they are given are read.
fn given_id(id: &str) -> &str {
    let id = id.trim();
    id.strip_prefix('@').unwrap_or(id)
}

/// The changes MCP's `update_task` writes to `task`'s line (R-3.3.78): `before` (its `title`
/// and `fields`), then each id of `remove` removed (whether it resolves or not), then each of
/// `add` added after the task's last `@blocked-by`. An added id already among the line's
/// blockers once `before` is applied is kept once, so a blocker `fields` removes and `add`
/// names again ends on the line.
///
/// # Errors
/// [`OpError::NoTaskWithId`] for an added id no task has; [`OpError::OwnBlocker`] for the
/// task's own; [`OpError::DuplicateBlockerId`] for one more than one task has; a missing task;
/// a change that cannot be written.
pub fn blocker_changes(
    set: &NoteSet<'_>,
    task: &TaskRef,
    before: Vec<FieldChange>,
    add: &[TaskId],
    remove: &[String],
) -> Result<Vec<FieldChange>, OpError> {
    let (note, t) = set.task(task)?;
    let line = with_changes(
        note.source()[t.location.line_span.range()].to_owned(),
        &before,
    )?;
    let parsed = parse_task_line(&line);
    let mut has: Vec<&str> = parsed
        .iter()
        .flat_map(|l| &l.tokens)
        .filter(|k| k.key == KnownKey::BlockedBy.as_str())
        .filter_map(|k| k.value.as_deref().map(str::trim))
        .collect();
    let key = KnownKey::BlockedBy.as_str();
    let mut changes = before;
    for r in remove {
        let r = given_id(r);
        has.retain(|h| *h != r);
        changes.push(FieldChange::RemoveValue {
            key: key.to_owned(),
            value: r.to_owned(),
        });
    }
    let mut added: Vec<&TaskId> = Vec::new();
    for b in add {
        let blocker = set
            .find_task(b)
            .ok_or_else(|| OpError::NoTaskWithId(b.to_string()))?;
        refuse_own(task, &blocker)?;
        check_blocker_id(set, b)?;
        if !blocks(&has, b) && !added.contains(&b) {
            added.push(b);
            changes.push(FieldChange::Add {
                key: key.to_owned(),
                value: Some(b.to_string()),
            });
        }
    }
    Ok(changes)
}

/// Refuses a blocker given by id (MCP's `add_blocked_by`, R-3.3.78) that more than one task
/// has (lint's `duplicate-id`, R-3.1.30): which of them was meant cannot be told, and the
/// `@blocked-by` would resolve to the first (assumed 2026-11-29, not confirmed).
///
/// # Errors
/// [`OpError::DuplicateBlockerId`] when a second task has `id`.
pub fn check_blocker_id(set: &NoteSet<'_>, id: &TaskId) -> Result<(), OpError> {
    let mut with_id = set
        .notes()
        .iter()
        .flat_map(|n| &n.tasks)
        .filter(|t| t.id().as_ref() == Some(id));
    match (with_id.next(), with_id.next()) {
        (Some(_), Some(_)) => Err(OpError::DuplicateBlockerId(id.to_string())),
        _ => Ok(()),
    }
}

/// Removes every `@blocked-by` whose value, trimmed, is `id` from the task's line
/// (R-3.10.29), whether it resolves or not. One not there writes nothing.
///
/// # Errors
/// A missing task; id exhaustion.
pub fn remove_blocker(
    set: &NoteSet<'_>,
    task: &TaskRef,
    id: &str,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    if !t.blocked_by().contains(&id.trim()) {
        return Ok(OpOutcome {
            task_id: t.id(),
            ..OpOutcome::default()
        });
    }
    let line = &note.source()[t.location.line_span.range()];
    let removed = remove_token_value_in_line(line, KnownKey::BlockedBy.as_str(), id)?;
    let mut ids = Ids::new(set, id_gen);
    let (new_line, task_id) = with_id(&removed, &mut ids)?;
    let mut changes = Changes::default();
    changes.edit(
        &task.path,
        Edit::replace(t.location.line_span, new_line.clone()),
    );
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id,
        created_id: None,
        warnings: invalid_id_warning(&new_line, task).into_iter().collect(),
    })
}
