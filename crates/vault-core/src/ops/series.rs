// SPDX-License-Identifier: AGPL-3.0-or-later
//! Recurring series: the next instance, the indexer's missing-instance generation and duplicate
//! removal (R-3.1.47, R-3.1.51, R-3.1.52).

use std::collections::{BTreeMap, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::set::{NoteSet, TaskRef};
use super::task::{invalid_id_warning, with_id};
use super::{Changes, Ids, OpError, OpOutcome, OpWarning};
use crate::format::{Edit, TaskLine, parse_task_line, render_task_line, set_token_in_line};
use crate::ids::{IdGen, TaskId};
use crate::model::{DateValue, KnownKey, Span, Task, TaskStatus, Token};
use crate::recurrence::{Rule, days_between, next_due, shift};

fn token(key: KnownKey, value: String) -> Token {
    Token {
        key: key.as_str().to_owned(),
        value: Some(value),
        span: Span::default(),
    }
}

/// The next instance of the recurring task on `line` (R-3.1.47), in canonical form: same indent,
/// marker, title and tokens, open, with `@due` moved to the next date; `@start` and `@remind`
/// moved by the same number of days; `@status`, `@done`, `@cancelled`, `@prev` and `@id` dropped; then
/// `@prev(done_id)` and `@id(new_id)`. `None` if the line is not a task line or its first
/// `@every` is missing or invalid. Times in UTC or with an offset are moved in `zone`, the
/// zone of whoever completes the task, keeping their local time of day (R-3.1.62).
#[must_use]
pub fn next_instance_line(
    line: &str,
    done_id: &TaskId,
    new_id: &TaskId,
    completed_on: Date,
    zone: &TimeZone,
) -> Option<String> {
    let parsed = parse_task_line(line)?;
    let value = |k: KnownKey| {
        parsed
            .tokens
            .iter()
            .find(|t| t.key == k.as_str())
            .and_then(|t| t.value.as_deref())
    };
    let rule: Rule = value(KnownKey::Every)?.parse().ok()?;
    let due: Option<DateValue> = value(KnownKey::Due).and_then(|v| v.parse().ok());
    let next = next_due(&rule, due, completed_on, zone);
    let delta = days_between(
        due.map_or(completed_on, |d| d.local_date(zone)),
        next.local_date(zone),
    );
    let mut tokens = Vec::new();
    let mut has_due = false;
    for t in &parsed.tokens {
        match t.known() {
            Some(KnownKey::Due) if !has_due => {
                has_due = true;
                tokens.push(token(KnownKey::Due, next.to_string()));
            }
            Some(
                KnownKey::Status
                | KnownKey::Done
                | KnownKey::Cancelled
                | KnownKey::Prev
                | KnownKey::Id
                | KnownKey::Due,
            ) => {}
            Some(k @ (KnownKey::Start | KnownKey::Remind)) => {
                let moved = t
                    .value
                    .as_deref()
                    .and_then(|v| v.parse::<DateValue>().ok())
                    .map(|v| shift(v, delta, zone).to_string());
                tokens.push(match moved {
                    Some(v) => token(k, v),
                    None => t.clone(),
                });
            }
            _ => tokens.push(t.clone()),
        }
    }
    if !has_due {
        tokens.push(token(KnownKey::Due, next.to_string()));
    }
    tokens.push(token(KnownKey::Prev, done_id.as_str().to_owned()));
    tokens.push(token(KnownKey::Id, new_id.as_str().to_owned()));
    let instance = TaskLine {
        status: TaskStatus::Open,
        tokens,
        ..parsed
    };
    Some(render_task_line(&instance))
}

/// The ids some task in the vault points at with `@prev(id)`: the done tasks whose next
/// instance exists (R-3.1.51).
pub(crate) fn prev_targets<'a>(set: &NoteSet<'a>) -> HashSet<&'a str> {
    set.notes()
        .iter()
        .flat_map(|n| n.tasks.iter())
        .flat_map(|t| t.tokens_with(KnownKey::Prev.as_str()))
        .filter_map(|t| t.value.as_deref())
        .collect()
}

/// The indexer's recurrence idempotency rule (R-3.1.51): every done task with a valid `@every`
/// that no task in the vault points at with `@prev(its id)` gets its next instance, inserted
/// directly above it. A done task without `@id` gets one, and one without `@done` gets
/// `@done(today)`; the next date counts from its `@done` date. A task with an invalid `@id` is
/// skipped with a warning. Written by the actor `system`.
///
/// # Errors
/// Id exhaustion; a token edit that cannot be written.
pub fn generate_missing_instances(
    set: &NoteSet<'_>,
    today: Date,
    zone: &TimeZone,
    id_gen: &mut dyn IdGen,
) -> Result<OpOutcome, OpError> {
    let pointed = prev_targets(set);
    let mut ids = Ids::new(set, id_gen);
    let mut changes = Changes::default();
    let mut out = OpOutcome::default();
    for note in set.notes() {
        for (index, t) in note.tasks.iter().enumerate() {
            if !is_done_recurring(t) {
                continue;
            }
            let r = TaskRef {
                path: note.path.clone(),
                index,
            };
            let span = t.location.line_span;
            let original = &note.source()[span.range()];
            if let Some(w) = invalid_id_warning(original, &r) {
                out.warnings.push(w);
                continue;
            }
            if !needs_next_instance(t, &pointed) {
                continue;
            }
            if let Some((line, next)) =
                next_instance_step(original, original, t, today, zone, &mut ids)?
            {
                changes.edit(&note.path, Edit::insert(span.start, format!("{next}\n")));
                if line != original {
                    changes.edit(&note.path, Edit::replace(span, line));
                }
            }
        }
    }
    out.changes = changes.into_vec();
    Ok(out)
}

/// A done task with a valid `@every` (R-3.1.51).
fn is_done_recurring(t: &Task) -> bool {
    t.status == TaskStatus::Done && t.every().is_some_and(|r| r.parse::<Rule>().is_ok())
}

/// Whether task `t` misses its next instance (R-3.1.51): done, with a valid `@every`, an `@id`
/// that is valid or absent, and no task pointing at it with `@prev`. The one selection rule
/// behind both the indexer's generation and `allmend lint --fix`.
pub(crate) fn needs_next_instance(t: &Task, pointed: &HashSet<&str>) -> bool {
    let invalid_id = t.token(KnownKey::Id.as_str()).is_some() && t.id().is_none();
    is_done_recurring(t) && !invalid_id && !t.id().is_some_and(|id| pointed.contains(id.as_str()))
}

/// The one step that gives task `t` its next instance (R-3.1.51): `line` (the task's current
/// line, possibly already edited) gets an `@id` if it has none and `@done(today)` if it has no
/// `@done`; the instance is built from `original` and counts from the `@done` date. Returns the
/// rewritten line and the instance line, or `None` (nothing to write) when the line has an
/// invalid id or no instance can be built.
pub(crate) fn next_instance_step(
    line: &str,
    original: &str,
    t: &Task,
    today: Date,
    zone: &TimeZone,
    ids: &mut Ids<'_>,
) -> Result<Option<(String, String)>, OpError> {
    let (mut line, id) = with_id(line, ids)?;
    let Some(id) = id else { return Ok(None) };
    // The local completion date in the completer's zone (R-3.1.47): a `@done` instant falls on
    // its day in `zone`, a date reads as that day.
    let completed_on = if let Some(d) = t.done() {
        d.local_date(zone)
    } else {
        line = set_token_in_line(
            &line,
            KnownKey::Done.as_str(),
            Some(&DateValue::Date(today).to_string()),
        )?;
        today
    };
    let new_id = ids.task_id()?;
    Ok(next_instance_line(original, &id, &new_id, completed_on, zone).map(|next| (line, next)))
}

/// Removes duplicate recurrence instances (R-3.1.52, 04-sync "Recurrence dedup"): among open
/// tasks with the same valid `@prev`, the one with the lowest `@id` stays (tasks without a
/// valid id rank last, then path and document order). The others' lines are deleted, unless
/// they have subtasks or a description: those are kept, with a warning, so no text is lost.
#[must_use]
pub fn dedup_recurrence(set: &NoteSet<'_>) -> OpOutcome {
    let mut groups: BTreeMap<String, Vec<(Option<TaskId>, TaskRef)>> = BTreeMap::new();
    for note in set.notes() {
        for (index, t) in note.tasks.iter().enumerate() {
            if t.status == TaskStatus::Open
                && let Some(prev) = t.prev()
            {
                groups.entry(prev.as_str().to_owned()).or_default().push((
                    t.id(),
                    TaskRef {
                        path: note.path.clone(),
                        index,
                    },
                ));
            }
        }
    }
    let mut changes = Changes::default();
    let mut out = OpOutcome::default();
    for (_, mut members) in groups {
        if members.len() < 2 {
            continue;
        }
        members.sort_by(|(a, ra), (b, rb)| match (a, b) {
            (Some(a), Some(b)) => a.cmp(b).then_with(|| ra.cmp(rb)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => ra.cmp(rb),
        });
        for (_, r) in members.into_iter().skip(1) {
            let Ok((_, t)) = set.task(&r) else { continue };
            if t.subtasks.is_empty() && t.description.is_empty() {
                changes.edit(&r.path, Edit::delete(t.location.span));
            } else {
                out.warnings
                    .push(OpWarning::DuplicateInstanceKept { task: r });
            }
        }
    }
    out.changes = changes.into_vec();
    out
}
