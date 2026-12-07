// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the writers of a new description line put it, and what they must keep: the Outcome
//! (R-3.1.71) and the `Context:` list (R-3.1.72, "like an Outcome") share one placement, so a fix
//! to it reaches both.

use super::ParsedNote;
use crate::model::{DescriptionLine, Span};

/// The display width of a line's indentation: a tab to the next multiple of four.
pub(crate) fn indent_width(raw: &str) -> usize {
    let mut w = 0;
    for c in raw.chars() {
        match c {
            ' ' => w += 1,
            '\t' => w += 4 - w % 4,
            _ => break,
        }
    }
    w
}

/// A line's indentation, as written.
pub(super) fn leading(raw: &str) -> &str {
    &raw[..raw.len() - raw.trim_start_matches([' ', '\t']).len()]
}

/// Whether a description line's text is `marker` after at most three spaces (R-3.1.72,
/// R-3.1.89), trailing whitespace ignored, or, with `prefix`, starts with it.
pub(super) fn is_marker(text: &str, marker: &str, prefix: bool) -> bool {
    let lead = text.len() - text.trim_start_matches(' ').len();
    let rest = &text[lead..];
    lead <= 3
        && if prefix {
            rest.starts_with(marker)
        } else {
            rest.trim_end() == marker
        }
}

/// The bullets' indentation for a marker at `indent` (a `Context:` or comment list): two spaces
/// deeper, and at least at `content` (two past the checkbox), so a marker the task took in
/// lazily still has its bullets in the item.
pub(super) fn deeper(indent: &str, content: usize) -> String {
    let b = format!("{indent}  ");
    if indent_width(&b) < content {
        " ".repeat(content)
    } else {
        b
    }
}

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
    /// Whether `gap` holds a blank line (the line it goes after ends a table or quote), so a
    /// writer that needs one there adds none of its own.
    pub blank: bool,
}

impl ParsedNote {
    /// Whether the span lies in a code block.
    pub(super) fn in_code(&self, span: Span) -> bool {
        self.code_blocks.iter().any(|c| c.span.contains(span))
    }

    /// Whether line `n` is there and blank.
    pub(super) fn blank(&self, n: u32) -> bool {
        self.line(n)
            .is_some_and(|l| self.source()[l.start..l.content_end].trim().is_empty())
    }

    /// The spans removing lines `first..=last` (a list a writer put there) may take, best first:
    /// with the blank line before and the one after them, with the one after, with the one
    /// before, and the lines alone last; empty when the lines are not there. A writer keeps the
    /// one whose removal its own write would undo exactly (R-3.1.72, R-3.1.89).
    pub(super) fn spans_with_blanks(&self, first: u32, last: u32) -> Vec<Span> {
        let (Some(top), Some(bottom)) = (self.line(first), self.line(last)) else {
            return Vec::new();
        };
        let blank = |n: u32| self.line(n).filter(|_| self.blank(n));
        let before = first.checked_sub(1).and_then(blank).map(|l| l.start);
        let after = blank(last + 1).map(|l| l.end);
        [(before, after), (None, after), (before, None), (None, None)]
            .into_iter()
            .map(|(b, a)| Span::new(b.unwrap_or(top.start), a.unwrap_or(bottom.end)))
            .collect()
    }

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
        let checkbox = self.checkbox_column(index);
        let mut indent = task.description.first().map_or_else(
            || checkbox.clone(),
            |d| leading(&src[d.span.range()]).to_owned(),
        );
        if lazy_guard && indent_width(&indent) < indent_width(&checkbox) {
            indent.clone_from(&checkbox);
        }
        let mut gap = String::new();
        if line.end == line.content_end {
            // The line is the note's last, without a terminator.
            gap.push_str(ending);
        }
        let blank = self.joins_block(after, task.location.line);
        if blank {
            // Right under a table row or a quote the line would be another row or a lazy
            // continuation of the quote; a blank line ends the block, and the item goes on
            // (R-3.1.20: a description is every non-blank line of the item). After a blank
            // line nothing continues lazily, so the line is at least at the checkbox column.
            gap.push_str(ending);
            // Compared by display width: a tab-indented task's checkbox column has fewer bytes
            // than a lazy line of spaces left of it.
            if indent_width(&indent) < indent_width(&checkbox) {
                indent.clone_from(&checkbox);
            }
        }
        Some(NewLine {
            at: line.end,
            checkbox,
            indent,
            gap,
            blank,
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
