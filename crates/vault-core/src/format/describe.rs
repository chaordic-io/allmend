// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the writers of a new description line put it, and what they must keep: the Outcome
//! (R-3.1.71) and the `Context:` list (R-3.1.72, "like an Outcome") share one placement, so a fix
//! to it reaches both.

use super::ParsedNote;
use crate::model::DescriptionLine;

/// Where a new description line of a task goes, as [`ParsedNote::new_line_after`] works it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NewLine {
    /// The byte offset the text is inserted at: the end of the line it goes after.
    pub at: usize,
    /// The task's checkbox column, as the task line's indentation and spaces up to its `[`.
    pub checkbox: String,
    /// The new line's indentation: the first description line's, else the checkbox column; at
    /// least the checkbox column after a blank line that ends a table or quote.
    pub indent: String,
    /// What goes before the new line: a terminator when the line it goes after is the note's
    /// last without one, then a blank line when that line is in a table or quote of the
    /// description (R-3.1.64), which it would otherwise join.
    pub gap: String,
}

impl ParsedNote {
    /// Task `index`'s description lines above its first subtask (all of them without one).
    pub(super) fn description_above_subtasks(&self, index: usize) -> Vec<&DescriptionLine> {
        let task = &self.tasks[index];
        let first_sub = task
            .subtasks
            .first()
            .and_then(|&s| self.tasks.get(s))
            .map_or(u32::MAX, |s| s.location.line);
        task.description
            .iter()
            .take_while(|d| d.line < first_sub)
            .collect()
    }

    /// Task `index`'s checkbox column, as its line's indentation and spaces up to its `[`.
    pub(super) fn checkbox_column(&self, index: usize) -> String {
        let raw = &self.source()[self.tasks[index].location.line_span.range()];
        let lead = &raw[..raw.len() - raw.trim_start_matches([' ', '\t']).len()];
        let bracket = raw.find('[').unwrap_or(lead.len());
        format!("{lead}{}", " ".repeat(bracket.saturating_sub(lead.len())))
    }

    /// Where a new description line of task `index` goes after line `after` (R-3.1.71,
    /// R-3.1.72), with `ending` as the terminator it may need; with `lazy_guard`, a first
    /// description line written left of the checkbox column (taken in lazily) sets no
    /// indentation, so the new line stays in the task's item. `None` when line `after` is not
    /// there.
    pub(super) fn new_line_after(
        &self,
        index: usize,
        after: u32,
        ending: &str,
        lazy_guard: bool,
    ) -> Option<NewLine> {
        let task = &self.tasks[index];
        let src = self.source();
        let line = self.line(after)?;
        let leading =
            |raw: &str| raw[..raw.len() - raw.trim_start_matches([' ', '\t']).len()].to_owned();
        let checkbox = self.checkbox_column(index);
        let mut indent = task
            .description
            .first()
            .map_or_else(|| checkbox.clone(), |d| leading(&src[d.span.range()]));
        if lazy_guard && super::context::indent_width(&indent) < checkbox.len() {
            indent.clone_from(&checkbox);
        }
        let mut gap = String::new();
        if line.end == line.content_end {
            // The line is the note's last, without a terminator.
            gap.push_str(ending);
        }
        if self.joins_block(after, task.location.line) {
            // Right under a table row or a quote the line would be another row or a lazy
            // continuation of the quote; a blank line ends the block, and the item goes on
            // (R-3.1.20: a description is every non-blank line of the item). After a blank
            // line nothing continues lazily, so the line is at least at the checkbox column.
            gap.push_str(ending);
            if indent.len() < checkbox.len() {
                indent.clone_from(&checkbox);
            }
        }
        Some(NewLine {
            at: line.end,
            checkbox,
            indent,
            gap,
        })
    }

    /// Whether every task of `after` (this note with an edit applied) has the description lines
    /// it had, those of task `index` on the lines `skip` gives (in either note) aside: the
    /// line or lines the writer changed (R-3.1.71, R-3.1.72).
    pub(super) fn other_descriptions_kept(
        &self,
        after: &Self,
        index: usize,
        skip: &dyn Fn(&Self) -> Option<(u32, u32)>,
    ) -> bool {
        let lines = |note: &Self, i: usize| -> Vec<String> {
            let skip = if i == index { skip(note) } else { None };
            note.tasks[i]
                .description
                .iter()
                .filter(|d| skip.is_none_or(|(a, b)| !(a..=b).contains(&d.line)))
                .map(|d| d.text.clone())
                .collect()
        };
        (0..self.tasks.len()).all(|i| lines(self, i) == lines(after, i))
    }
}
