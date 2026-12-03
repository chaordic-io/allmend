// SPDX-License-Identifier: AGPL-3.0-or-later
//! Removing a task and replacing its description (R-3.1.60, R-3.1.61): the detail panel's
//! "Delete" and its description field.

use super::set::{NoteSet, TaskRef};
use super::{Changes, OpError, OpOutcome};
use crate::format::{Edit, ParsedNote};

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

/// Replaces a task's description with `lines` (R-3.1.61): the old description lines are
/// removed and the new ones written directly under the task line, at the indentation of the
/// first old description line, else the task's own indentation plus two spaces; `[]` removes
/// the description. The task line and its subtasks are unchanged.
///
/// # Errors
/// [`OpError::InvalidDescription`] when the lines would not read back as the description
/// (a line that is a list item, a heading, blank, or holds a line break); a missing task.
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
    let line = &src[t.location.line_span.range()];
    let task_indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let indent = t.description.first().map_or_else(
        || format!("{task_indent}  "),
        |d| {
            let text = &src[d.span.range()];
            text[..text.len() - text.trim_start_matches([' ', '\t']).len()].to_owned()
        },
    );
    let mut changes = Changes::default();
    changes.delete_description(&task.path, note, t);
    if !lines.is_empty() {
        let task_line = note
            .line(t.location.line)
            .ok_or_else(|| OpError::NoSuchTask {
                path: task.path.clone(),
                index: task.index,
            })?;
        let mut text = String::new();
        if task_line.end == task_line.content_end {
            // The task is the note's last line, without a terminator.
            text.push('\n');
        }
        for l in lines {
            text.push_str(&indent);
            text.push_str(l.trim());
            text.push('\n');
        }
        changes.edit(&task.path, Edit::insert(task_line.end, text));
    }
    let outcome = OpOutcome {
        changes: changes.into_vec(),
        task_id: t.id(),
        ..OpOutcome::default()
    };
    // The lines must read back as exactly this description (a `- x` would be a subtask).
    if let [super::FileChange::Edit { edits, .. }] = outcome.changes.as_slice() {
        let after = crate::format::apply_edits(src, edits)?;
        let parsed = ParsedNote::parse(task.path.clone(), after);
        let back: Vec<&str> = parsed.tasks.get(task.index).map_or_else(Vec::new, |t| {
            t.description.iter().map(|d| d.text.trim()).collect()
        });
        let want: Vec<&str> = lines.iter().map(|l| l.trim()).collect();
        if back != want {
            return Err(invalid());
        }
    }
    Ok(outcome)
}
