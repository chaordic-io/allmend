// SPDX-License-Identifier: AGPL-3.0-or-later
//! Removing a task and replacing its description (R-3.1.60, R-3.1.61): the detail panel's
//! "Delete" and its description field.

use super::set::{NoteSet, TaskRef};
use super::{Changes, OpError, OpOutcome};
use crate::format::procedure::read_inputs;
use crate::format::{Edit, ParsedNote, dominant_ending, leading};
use crate::model::{DescriptionLine, Span};

/// Removes a task with its subtree (subtasks and description lines) (R-3.1.60). Nothing else
/// in the note changes; links to its `@id` are left as written.
///
/// # Errors
/// A missing note or task.
pub fn delete_task(set: &NoteSet<'_>, task: &TaskRef) -> Result<OpOutcome, OpError> {
    let (_, t) = set.task(task)?;
    let mut changes = Changes::default();
    changes.edit(&task.path, Edit::delete(t.location.span));
    Ok(OpOutcome {
        changes: changes.into_vec(),
        task_id: t.id(),
        ..OpOutcome::default()
    })
}

/// Replaces a task's prose with `lines` (R-3.1.61;
/// docs/decisions/2026-12-08-the-task-details-description-box-holds-only-the-prose.md): the
/// description lines outside its `Comments:`, `Log:` and `Context:` lists, its Outcome and a
/// run's `Inputs:` ([`ParsedNote::description_prose`]). Those blocks are kept byte for byte.
/// Lines the old prose starts or ends with that `lines` starts or ends with too stay as written;
/// the lines between are removed and the rest of `lines` written where the first of them was,
/// at its indentation (else that of the first prose line, else the first description line's,
/// else the task's indentation plus two spaces). Without old prose the lines go directly under
/// the task line, above the blocks. `[]` removes the prose. The task line, its subtasks and the
/// rest of the note are unchanged.
///
/// # Errors
/// [`OpError::InvalidDescription`] when the lines would not read back as the prose with every
/// block and every other task's description unchanged (a line that is a list item, a heading,
/// blank, holds a line break, or starts a block); a missing task.
pub fn set_description(
    set: &NoteSet<'_>,
    task: &TaskRef,
    lines: &[String],
) -> Result<OpOutcome, OpError> {
    let (note, t) = set.task(task)?;
    let src = note.source();
    let invalid = || OpError::InvalidDescription(lines.join("\n"));
    if lines
        .iter()
        .any(|l| l.trim().is_empty() || l.contains(['\n', '\r']))
    {
        return Err(invalid());
    }
    let old = note.description_prose(task.index);
    // The lines both start with, then those both end with after them: kept as written.
    let same = |d: &&DescriptionLine, l: &String| d.text == *l;
    let head = old
        .iter()
        .zip(lines)
        .take_while(|(d, l)| same(d, l))
        .count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(lines[head..].iter().rev())
        .take_while(|(d, l)| same(d, l))
        .count();
    let removed = &old[head..old.len() - tail];
    let added = &lines[head..lines.len() - tail];
    let line = &src[t.location.line_span.range()];
    let indent = removed
        .first()
        .or_else(|| old.first())
        .copied()
        .or_else(|| t.description.first())
        .map_or_else(
            || format!("{}  ", leading(line)),
            |d| leading(&src[d.span.range()]).to_owned(),
        );
    let written: Vec<String> = added
        .iter()
        .map(|l| format!("{indent}{}", l.trim()))
        .collect();
    let whole = |n: u32| {
        note.line(n).ok_or_else(|| OpError::NoSuchTask {
            path: task.path.clone(),
            index: task.index,
        })
    };
    let mut changes = Changes::default();
    if let Some((first, rest)) = removed.split_first() {
        // The new lines take the place of the first removed one; the others go. That line keeps
        // its terminator, and the lines added after it take the note's ending (R-3.1.4).
        let at = whole(first.line)?;
        let edit = if written.is_empty() {
            Edit::delete(Span::new(at.start, at.end))
        } else {
            let text = written.join(dominant_ending(src));
            Edit::replace(Span::new(at.start, at.content_end), text)
        };
        changes.edit(&task.path, edit);
        for d in rest {
            let at = whole(d.line)?;
            changes.edit(&task.path, Edit::delete(Span::new(at.start, at.end)));
        }
    } else if !written.is_empty() {
        // An insertion: the session gives its terminators the note's ending (R-3.1.4).
        let mut text = written.join("\n") + "\n";
        // Nothing removed: after the last kept line of the start, else before the first kept
        // line of the end, else directly under the task line.
        let (at, before) = match (head.checked_sub(1).map(|i| old[i]), old.first()) {
            (Some(d), _) => (whole(d.line)?, false),
            (None, Some(d)) => (whole(d.line)?, true),
            (None, None) => (whole(t.location.line)?, false),
        };
        if before {
            changes.edit(&task.path, Edit::insert(at.start, text));
        } else {
            if at.end == at.content_end {
                // The note's last line, without a terminator.
                text.insert(0, '\n');
            }
            changes.edit(&task.path, Edit::insert(at.end, text));
        }
    }
    let outcome = OpOutcome {
        changes: changes.into_vec(),
        task_id: t.id(),
        ..OpOutcome::default()
    };
    if let [super::FileChange::Edit { edits, .. }] = outcome.changes.as_slice() {
        let after = ParsedNote::parse(task.path.clone(), crate::format::apply_edits(src, edits)?);
        if !reads_back(note, &after, task.index, lines) {
            return Err(invalid());
        }
    }
    Ok(outcome)
}

/// Whether `lines` can be a new task's prose (R-3.10.8, R-3.6.167): [`set_description`] on a
/// task with nothing under it, so a capture can refuse its description before it writes the
/// task. The lines are written trimmed under the task line, so where the task goes does not
/// change how they read back.
///
/// # Errors
/// As [`set_description`]: [`OpError::InvalidDescription`].
pub fn check_new_description(lines: &[String]) -> Result<(), OpError> {
    let path = crate::paths::VaultPath::new("scratch.md")
        .map_err(|_| OpError::InvalidDescription(lines.join("\n")))?;
    let note = ParsedNote::parse(path.clone(), "- [ ] Task\n".to_owned());
    let set = NoteSet::from_refs([&note], path.clone());
    set_description(&set, &TaskRef { path, index: 0 }, lines).map(|_| ())
}

/// Whether `after` (the note with the new prose) reads back as `lines` for task `index`, with
/// its blocks, their values and every other task's description as in `before`.
fn reads_back(before: &ParsedNote, after: &ParsedNote, index: usize, lines: &[String]) -> bool {
    if before.tasks.len() != after.tasks.len() {
        return false;
    }
    let prose: Vec<&str> = after
        .description_prose(index)
        .iter()
        .map(|d| d.text.trim())
        .collect();
    let want: Vec<&str> = lines.iter().map(|l| l.trim()).collect();
    let raw = |n: &ParsedNote| -> Vec<String> {
        n.description_structured(index)
            .iter()
            .map(|d| n.source()[d.span.range()].to_owned())
            .collect()
    };
    let said = |n: &ParsedNote| {
        let comments: Vec<_> = n
            .comments(index)
            .into_iter()
            .map(|c| (c.at, c.author, c.text))
            .collect();
        (
            comments,
            n.context(index).map(|c| c.entries()),
            n.outcome(index).map(|o| o.text),
            read_inputs(&n.tasks[index]),
        )
    };
    let others = |n: &ParsedNote| -> Vec<Vec<String>> {
        n.tasks
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, t)| t.description.iter().map(|d| d.text.clone()).collect())
            .collect()
    };
    prose == want
        && raw(before) == raw(after)
        && said(before) == said(after)
        && others(before) == others(after)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
#[path = "remove_tests.rs"]
mod tests;
