// SPDX-License-Identifier: AGPL-3.0-or-later
//! A task's prose (R-3.1.61; docs/decisions/2026-12-08-the-task-details-description-box-holds-only-the-prose.md):
//! its description lines (R-3.1.20) that are in none of the blocks Allmend reads as data, its
//! `Comments:` and `Log:` lists (R-3.1.89), its `Context:` list (R-3.1.72), its Outcome line
//! (R-3.1.71) and, on a run's task, its `Inputs:` lines (R-3.1.78). The task details'
//! description box shows and edits the prose alone; the blocks have their own sections and
//! writers, and `set_description` keeps them byte for byte.
//!
//! Each block is found by its own reader, so a block is prose exactly when that reader does not
//! take it (a marker inside a code block, say).

use super::ParsedNote;
use super::procedure::inputs_lines_of;
use crate::model::DescriptionLine;

impl ParsedNote {
    /// The first and last line (1-based) of each structured block in task `index`'s description,
    /// in line order: its comment lists, its context list, its Outcome and a run's inputs. Empty
    /// for a missing task or one without any.
    #[must_use]
    pub fn structured_description(&self, index: usize) -> Vec<(u32, u32)> {
        let Some(task) = self.tasks.get(index) else {
            return Vec::new();
        };
        let mut out: Vec<(u32, u32)> = self
            .comment_lists(index)
            .iter()
            .map(|l| (l.line, l.last_line))
            .collect();
        out.extend(self.context(index).map(|c| (c.line, c.last_line)));
        out.extend(self.outcome(index).map(|o| (o.line, o.line)));
        out.extend(inputs_lines_of(task));
        out.sort_unstable();
        out
    }

    /// Task `index`'s prose: its description lines outside every block
    /// [`ParsedNote::structured_description`] names, in line order (R-3.1.61).
    #[must_use]
    pub fn description_prose(&self, index: usize) -> Vec<&DescriptionLine> {
        self.description_split(index).0
    }

    /// Task `index`'s description lines inside a structured block, in line order: what
    /// `set_description` keeps byte for byte (R-3.1.61).
    #[must_use]
    pub fn description_structured(&self, index: usize) -> Vec<&DescriptionLine> {
        self.description_split(index).1
    }

    /// Task `index`'s description lines as (prose, structured).
    fn description_split(&self, index: usize) -> (Vec<&DescriptionLine>, Vec<&DescriptionLine>) {
        let blocks = self.structured_description(index);
        self.tasks.get(index).map_or_else(Default::default, |t| {
            t.description
                .iter()
                .partition(|d| !blocks.iter().any(|&(a, b)| (a..=b).contains(&d.line)))
        })
    }
}
