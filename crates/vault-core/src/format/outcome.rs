// SPDX-License-Identifier: AGPL-3.0-or-later
//! A task's Outcome (docs/proposals/agent-collaboration.md "Summary" 5, step 4; R-3.1.71): the
//! answer a person wrote when they completed a task that blocked others, kept in the task's
//! description as one line `Outcome: <text>`.
//!
//! The line is an ordinary description line (R-3.1.20), so it reads the same in any editor,
//! round-trips as all text does (R-3.1.25), and needs nothing new in the parse: the Outcome is
//! found among the description lines. Only `vault-core` reads or writes it (E12).

use serde::{Deserialize, Serialize};

use super::describe::indent_width;
use super::{Edit, ParsedNote};
use crate::model::Span;

/// What starts an Outcome line, after the task's content indentation: always this English
/// word, as the token keys are, whatever language the note is in (R-3.1.71).
pub const OUTCOME_MARKER: &str = "Outcome:";

/// A task's Outcome as read (R-3.1.71).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    /// The line, 1-based.
    pub line: u32,
    /// The line's bytes, without its terminator.
    pub span: Span,
    /// The text after the marker, trimmed (may be empty).
    pub text: String,
}

/// Why an Outcome cannot be written (R-3.1.71); each case carries the text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OutcomeError {
    /// The text has a line break.
    #[error("`{0}` cannot be written as a task's Outcome: it must be one line")]
    LineBreak(String),
    /// The line would not read back as the task's Outcome, or would change the rest of the
    /// note: it would fall inside a code block (a fence left open above), leave the task's item,
    /// take in a line below it even with a blank line after it, or change a table or quote
    /// (R-3.1.71).
    #[error(
        "`{0}` cannot be written as this task's Outcome: its description leaves no room for the line without changing a code block, table, quote or the lines around it"
    )]
    NoRoom(String),
}

/// The marker's byte offset in a description line's text: after at most three spaces (as a
/// paragraph line may be indented, R-3.1.71), else `None`.
pub(super) fn marker_at(text: &str) -> Option<usize> {
    let lead = text.len() - text.trim_start_matches(' ').len();
    (lead <= 3 && text[lead..].starts_with(OUTCOME_MARKER)).then_some(lead)
}

impl ParsedNote {
    /// Task `index`'s Outcome (R-3.1.71): its first description line that starts with
    /// `Outcome:` and is not inside a code block; `None` when it has none.
    #[must_use]
    pub fn outcome(&self, index: usize) -> Option<Outcome> {
        let task = self.tasks.get(index)?;
        task.description
            .iter()
            .filter(|d| !self.code_blocks.iter().any(|c| c.span.contains(d.span)))
            .find_map(|d| {
                let at = marker_at(&d.text)?;
                Some(Outcome {
                    line: d.line,
                    span: d.span,
                    text: d.text[at + OUTCOME_MARKER.len()..].trim().to_owned(),
                })
            })
    }

    /// The edit that writes `text` as task `index`'s Outcome (R-3.1.71): an existing Outcome
    /// line is replaced from its marker on (its indentation stays); otherwise a new line goes
    /// right after the description lines above the task's first subtask (directly under the task
    /// line when there are none), indented as the first description line, else to the task's
    /// checkbox; after a blank line, at least at the checkbox column, when the line above is in a
    /// table or block quote that started in the description (R-3.1.64); with a blank line after
    /// it when it would otherwise take in the non-blank line right below (one outside the item,
    /// after a table, a rule or a closing fence). `None` when the task already has exactly this
    /// Outcome or `text` is blank: a blank Outcome writes nothing.
    ///
    /// # Errors
    /// [`OutcomeError::LineBreak`] for a text with a line break, [`OutcomeError::NoRoom`] for
    /// one that would not read back as the Outcome; a missing task is `Ok(None)`.
    pub fn outcome_edit(&self, index: usize, text: &str) -> Result<Option<Edit>, OutcomeError> {
        if text.contains(['\n', '\r']) {
            return Err(OutcomeError::LineBreak(text.to_owned()));
        }
        let text = text.trim();
        let Some(task) = self.tasks.get(index) else {
            return Ok(None);
        };
        if text.is_empty() {
            return Ok(None);
        }
        let written = format!("{OUTCOME_MARKER} {text}");
        let src = self.source();
        let refused = || OutcomeError::NoRoom(text.to_owned());
        if let Some(old) = self.outcome(index) {
            if old.text == text {
                return Ok(None);
            }
            let line = &src[old.span.range()];
            let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
            let from = old.span.start + lead;
            let edit = Edit::replace(Span::new(from, old.span.end), written);
            return if self.reads_back(&edit, index, text) {
                Ok(Some(edit))
            } else {
                Err(refused())
            };
        }
        let after = self
            .description_above_subtasks(index)
            .last()
            .map_or(task.location.line, |d| d.line);
        let place = self
            .new_line_after(index, after, "\n", false)
            .ok_or_else(refused)?;
        let (mut indent, mut insert) = (place.indent, place.gap);
        // Right under a bullet of the description (a `Comments:`, `Log:` or `Context:` list,
        // R-3.1.89) the line would be that bullet's lazy continuation in other editors: a blank
        // line keeps it out (R-3.1.71), and after it the line is at least at the checkbox column
        // (by display width, as a tab-indented task's has fewer bytes than its width). After a
        // last line without a terminator the gap holds that terminator, not yet a blank line.
        if !place.blank && after > task.location.line && self.in_description_item(after, index) {
            insert.push('\n');
            if indent_width(&indent) < indent_width(&place.checkbox) {
                indent.clone_from(&place.checkbox);
            }
        }
        insert.push_str(&indent);
        insert.push_str(&written);
        insert.push('\n');
        let edit = Edit::insert(place.at, insert.clone());
        if self.reads_back(&edit, index, text) {
            return Ok(Some(edit));
        }
        // A non-blank line right below that the new line would take in as its lazy
        // continuation (one outside the item, after a table, a rule or a closing fence) is kept
        // out by a blank line after the Outcome; the checks still decide (R-3.1.71).
        let below_blank = self
            .line(after + 1)
            .is_none_or(|l| src[l.start..l.content_end].trim().is_empty());
        if !below_blank {
            insert.push('\n');
            let edit = Edit::insert(place.at, insert);
            if self.reads_back(&edit, index, text) {
                return Ok(Some(edit));
            }
        }
        Err(refused())
    }

    /// Whether this note with `edit` applied reads back as exactly `text` as task `index`'s
    /// Outcome, with every task's title and parent, the blocks and the other description lines
    /// as they were (R-3.1.71).
    fn reads_back(&self, edit: &Edit, index: usize, text: &str) -> bool {
        let Some(parsed) = self.applied_same_tasks(edit) else {
            return false;
        };
        parsed.outcome(index).map(|o| o.text).as_deref() == Some(text)
            && self.blocks_kept(&parsed, edit)
            && self.descriptions_kept(&parsed, index)
    }

    /// This note with `edit` applied, read again, when every task kept its title and parent;
    /// `None` otherwise (the description-line writers' first check, R-3.1.71, R-3.1.72).
    pub(super) fn applied_same_tasks(&self, edit: &Edit) -> Option<Self> {
        let after = super::apply_edits(self.source(), std::slice::from_ref(edit)).ok()?;
        let parsed = ParsedNote::parse(self.path.clone(), after);
        let same = parsed.tasks.len() == self.tasks.len()
            && parsed
                .tasks
                .iter()
                .zip(&self.tasks)
                .all(|(a, b)| a.parent == b.parent && a.title == b.title);
        same.then_some(parsed)
    }

    /// Whether a line written right under line `above` would join the table or block quote
    /// `above` is in (R-3.1.64), one that starts below the task's line `task`: in its
    /// description.
    pub(super) fn joins_block(&self, above: u32, task: u32) -> bool {
        self.blocks.iter().any(|b| {
            matches!(b.kind, super::BlockKind::Table | super::BlockKind::Quote)
                && b.line > task
                && (b.line..=b.last_line).contains(&above)
        })
    }

    /// Whether `after` (this note with `edit` applied) has the same blocks (R-3.1.64), in
    /// order and of the same kinds, each over the same lines moved only by the edit: the Outcome
    /// line joins no table or quote, and no block takes in or loses a line because of it. A
    /// block that ended where the line is inserted still ends there; one that started there
    /// starts after it; an Outcome replaced inside a block stays in it.
    pub(super) fn blocks_kept(&self, after: &Self, edit: &Edit) -> bool {
        let (from, to) = (edit.range.start, edit.range.end);
        let grown = edit.replacement.len();
        let moved = |p: usize| p - to + from + grown;
        // A block that starts or ends inside the replaced bytes is not kept (a removed line
        // was in it).
        let inside = |p: usize| p > from && p < to;
        self.blocks.len() == after.blocks.len()
            && self.blocks.iter().zip(&after.blocks).all(|(a, b)| {
                if inside(a.span.start) || inside(a.span.end) {
                    return false;
                }
                let start = if a.span.start >= to {
                    moved(a.span.start)
                } else {
                    a.span.start
                };
                let end = if a.span.end <= from {
                    a.span.end
                } else {
                    moved(a.span.end)
                };
                a.kind == b.kind && b.span == Span::new(start, end)
            })
    }

    /// Whether every task's description in `after` is the one it had, apart from task
    /// `index`'s Outcome line: the new line takes in no line that was outside the item.
    fn descriptions_kept(&self, after: &Self, index: usize) -> bool {
        self.other_descriptions_kept(after, index, &|note| {
            note.outcome(index).map(|o| (o.line, o.line))
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::format::apply_edits;
    use crate::paths::VaultPath;
    use proptest::prelude::*;

    fn parse(text: &str) -> ParsedNote {
        ParsedNote::parse(VaultPath::new("a.md").unwrap(), text.to_owned())
    }

    fn write(text: &str, index: usize, outcome: &str) -> String {
        let note = parse(text);
        match note.outcome_edit(index, outcome).unwrap() {
            Some(e) => apply_edits(text, &[e]).unwrap(),
            None => text.to_owned(),
        }
    }

    #[test]
    fn r_3_1_71_an_outcome_is_the_first_outcome_description_line() {
        // R-3.1.71
        let note = parse(
            "- [x] Which store? @id(t-q1)\n  Context here.\n  Outcome:  Postgres, see [[DB]] \n  Outcome: later\n  - [x] Postgres\n",
        );
        let o = note.outcome(0).unwrap();
        assert_eq!(o.text, "Postgres, see [[DB]]");
        assert_eq!(o.line, 3);
        // Not an Outcome: another case, a subtask's own line, a bullet, inside code.
        for text in [
            "- [ ] Q\n  outcome: no\n",
            "- [ ] Q\n  - Outcome: no\n",
            "- [ ] Q\n  - [ ] Outcome: no\n",
            "- [ ] Q\n  ```\n  Outcome: no\n  ```\n",
            "- [ ] Q\n  OutcomeX\n",
        ] {
            assert_eq!(parse(text).outcome(0), None, "{text}");
        }
        assert_eq!(parse("- [ ] Q\n  Outcome:\n").outcome(0).unwrap().text, "");
    }

    #[test]
    fn r_3_1_71_writing_an_outcome_goes_above_the_options() {
        // R-3.1.71: after the description above the first subtask, at its indentation.
        assert_eq!(
            write("- [ ] Q\n  Context.\n  - [x] A\n  - [ ] B\n", 0, " A "),
            "- [ ] Q\n  Context.\n  Outcome: A\n  - [x] A\n  - [ ] B\n"
        );
        // No description: directly under the task line, at the checkbox.
        assert_eq!(write("1. [ ] Q\n", 0, "yes"), "1. [ ] Q\n   Outcome: yes\n");
        assert_eq!(write("- [ ] Q", 0, "yes"), "- [ ] Q\n  Outcome: yes\n");
        // A nested task: at its own content indentation.
        assert_eq!(
            write("- [ ] P\n  - [ ] Q\n  - [ ] R\n", 1, "ok"),
            "- [ ] P\n  - [ ] Q\n    Outcome: ok\n  - [ ] R\n"
        );
        // An existing Outcome is replaced in place; the same text writes nothing.
        assert_eq!(
            write("- [ ] Q\n    Outcome: old\n  - [ ] A\n", 0, "new"),
            "- [ ] Q\n    Outcome: new\n  - [ ] A\n"
        );
        let same = "- [ ] Q\n  Outcome: same\n";
        assert_eq!(parse(same).outcome_edit(0, "same").unwrap(), None);
        // Blank writes nothing; a line break is refused.
        assert_eq!(parse(same).outcome_edit(0, "  ").unwrap(), None);
        assert!(parse(same).outcome_edit(0, "a\nb").is_err());
        assert!(parse(same).outcome_edit(0, "a\rb").is_err());
    }

    #[test]
    fn r_3_1_71_a_new_outcome_never_joins_a_bullet_above() {
        // R-3.1.71 with R-3.1.89: right under the last bullet of a `Comments:`, `Log:` or
        // `Context:` list the line would be that bullet's lazy continuation in other editors
        // (the Outcome shown inside the last comment); a blank line keeps it out. Before, it was
        // written right under the bullet.
        for list in [
            "  Comments:\n    - 2026-12-06 14:02 agent:claude: found it\n",
            "  Log:\n    - did a thing\n",
            "  Context:\n    - [[A]]\n",
        ] {
            let text = format!("- [ ] Q\n{list}  - [ ] Sub\n");
            let out = write(&text, 0, "done");
            assert_eq!(
                out,
                format!("- [ ] Q\n{list}\n  Outcome: done\n  - [ ] Sub\n")
            );
            let back = parse(&out);
            assert_eq!(back.outcome(0).unwrap().text, "done");
            assert_eq!(back.comments(0).len(), parse(&text).comments(0).len());
        }
        // After the blank line, at least at the checkbox column, so it stays in the item (a
        // first description line written lazily at column 0 sets no indentation then).
        assert_eq!(
            write("- [ ] First\nParagraph\n  - a bullet\n- [ ] Q\n", 0, "A"),
            "- [ ] First\nParagraph\n  - a bullet\n\n  Outcome: A\n- [ ] Q\n"
        );
        // Plain text above needs none.
        assert_eq!(
            write("- [ ] Q\n  Text.\n", 0, "x"),
            "- [ ] Q\n  Text.\n  Outcome: x\n"
        );
    }

    #[test]
    fn r_3_1_71_the_blank_line_under_a_bullet_is_kept_when_the_note_has_no_final_newline() {
        // R-3.1.71 with R-3.1.89: the bullet is the note's last line, without a terminator (as
        // Obsidian often saves): the terminator is not the blank line, which is still needed.
        // Before, only the terminator was written and the Outcome joined the bullet.
        for list in [
            "  Comments:\n    - 2026-12-06 14:02 agent:claude: found it",
            "  Log:\n    - did a thing",
            "  Context:\n    - [[A]]",
        ] {
            let text = format!("- [ ] Q\n{list}");
            let out = write(&text, 0, "done");
            assert_eq!(out, format!("- [ ] Q\n{list}\n\n  Outcome: done\n"));
            assert_eq!(parse(&out).outcome(0).unwrap().text, "done");
        }
    }

    #[test]
    fn r_3_1_71_a_tab_indented_task_keeps_its_outcome_after_the_blank_line() {
        // R-3.1.71: the checkbox column of `\t- [ ] Q` is `\t  ` (3 bytes, 6 columns); its first
        // description line, written lazily at 5 spaces, has more bytes but fewer columns. After
        // the blank line under the bullet the Outcome goes at the checkbox column, compared by
        // width, so it stays in Q's item. Before, it stayed at 5 columns and was refused.
        let text = "- [ ] P\n\t- [ ] Q\n     text\n      - a bullet\n";
        let out = write(text, 1, "done");
        assert_eq!(
            out,
            "- [ ] P\n\t- [ ] Q\n     text\n      - a bullet\n\n\t  Outcome: done\n"
        );
        assert_eq!(parse(&out).outcome(1).unwrap().text, "done");
    }

    #[test]
    fn r_3_1_71_a_refusal_says_why() {
        // R-3.1.71: a line break, and a one-line text the description leaves no room for (here
        // a fence left open, so the line would be code), are told apart.
        let e = parse("- [ ] Q\n").outcome_edit(0, "a\nb").unwrap_err();
        assert_eq!(e, OutcomeError::LineBreak("a\nb".to_owned()));
        assert_eq!(
            e.to_string(),
            "`a\nb` cannot be written as a task's Outcome: it must be one line"
        );
        let e = parse("- [ ] Q\n  ```\n  code\n")
            .outcome_edit(0, "Postgres")
            .unwrap_err();
        assert_eq!(e, OutcomeError::NoRoom("Postgres".to_owned()));
        // The wording covers every reason R-3.1.71 refuses for, not only code (amended
        // 2026-11-29 with the blocks check).
        assert_eq!(
            e.to_string(),
            "`Postgres` cannot be written as this task's Outcome: its description leaves no room for the line without changing a code block, table, quote or the lines around it"
        );
    }

    #[test]
    fn r_3_1_71_a_new_outcome_never_joins_a_table_or_quote_above() {
        // R-3.1.71, R-3.1.64, R-3.1.69 (decision
        // 2026-12-21-the-owner-answers-the-21-open-review-questions, Q14): right under a table
        // row or a quote the line would be another row or a lazy continuation; a blank line ends
        // the block, the item goes on, and the read-back check needs the blocks unchanged apart
        // from the new line.
        let table = "- [ ] Q\n  | a | b |\n  | - | - |\n  | 1 | 2 |\n  - [ ] A\n";
        let out = write(table, 0, "A");
        assert_eq!(
            out,
            "- [ ] Q\n  | a | b |\n  | - | - |\n  | 1 | 2 |\n\n  Outcome: A\n  - [ ] A\n"
        );
        let quote = "- [ ] Q\n  > context\n";
        assert_eq!(
            write(quote, 0, "B"),
            "- [ ] Q\n  > context\n\n  Outcome: B\n"
        );
        for (before, after, line) in [(table, out.as_str(), 6), (quote, &write(quote, 0, "B"), 4)] {
            let (a, b) = (parse(before), parse(after));
            // The Outcome is still the task's, and the blocks are the ones there were.
            assert_eq!(b.outcome(0).unwrap().line, line);
            assert_eq!(b.tasks.len(), a.tasks.len());
            assert_eq!(
                a.blocks
                    .iter()
                    .map(|x| (x.kind, x.line, x.last_line))
                    .collect::<Vec<_>>(),
                b.blocks
                    .iter()
                    .map(|x| (x.kind, x.line, x.last_line))
                    .collect::<Vec<_>>()
            );
            // Written again, nothing changes (round trip: the Outcome reads back).
            assert_eq!(
                b.outcome_edit(0, &b.outcome(0).unwrap().text).unwrap(),
                None
            );
        }
        // Plain text above: no blank line.
        assert_eq!(
            write("- [ ] Q\n  Context.\n", 0, "C"),
            "- [ ] Q\n  Context.\n  Outcome: C\n"
        );
        // A rule above joins nothing either.
        assert_eq!(
            write("- [ ] Q\n  ---\n", 0, "D"),
            "- [ ] Q\n  ---\n  Outcome: D\n"
        );
        // After the blank line nothing continues lazily: at least at the checkbox column.
        assert_eq!(
            write("- [ ] Q\nlazy\n  > q\n", 0, "E"),
            "- [ ] Q\nlazy\n  > q\n\n  Outcome: E\n"
        );
        // A text that would make the line a table's header row is refused.
        let text = "- [ ] Q\n\n  Outcome: old\n  | - | - |\n";
        assert_eq!(
            parse(text).outcome_edit(0, "a | b"),
            Err(OutcomeError::NoRoom("a | b".to_owned())),
            "{text}"
        );
        // Replacing an Outcome that sits in a quote keeps it where it is.
        assert_eq!(
            write("- [ ] Q\n  > ctx\n  Outcome: old\n", 0, "new"),
            "- [ ] Q\n  > ctx\n  Outcome: new\n"
        );
    }

    #[test]
    fn r_3_1_71_a_line_outside_the_item_below_gets_a_blank_line_after_the_outcome() {
        // R-3.1.71 (decision 2026-12-21-the-owner-answers-the-21-open-review-questions, Q16:
        // a blank line after the Outcome, not a refusal of the completion): a non-blank line
        // outside the item
        // right below the description, which the new line would take in as its lazy
        // continuation (after a table, a rule or a closing fence), is kept out by a blank line
        // after the Outcome; the Outcome is written, so the completion goes through.
        for (text, written, line) in [
            (
                "- [ ] Q\n  | a |\n  | - |\nParagraph\n",
                "- [ ] Q\n  | a |\n  | - |\n\n  Outcome: F\n\nParagraph\n",
                5,
            ),
            (
                "- [ ] Q\n  ---\nParagraph\n",
                "- [ ] Q\n  ---\n  Outcome: F\n\nParagraph\n",
                3,
            ),
            (
                "- [ ] Q\n  ```\n  code\n  ```\nParagraph\n",
                "- [ ] Q\n  ```\n  code\n  ```\n  Outcome: F\n\nParagraph\n",
                5,
            ),
        ] {
            let out = write(text, 0, "F");
            assert_eq!(out, written, "{text}");
            let (a, b) = (parse(text), parse(&out));
            assert_eq!(b.outcome(0).unwrap().line, line, "{text}");
            // The paragraph is in no task's item: every description is the one it had, plus
            // the Outcome.
            assert_eq!(b.tasks.len(), a.tasks.len(), "{text}");
            let lines = |n: &ParsedNote| -> Vec<String> {
                n.tasks[0]
                    .description
                    .iter()
                    .map(|d| d.text.trim().to_owned())
                    .collect()
            };
            let mut want = lines(&a);
            want.push("Outcome: F".to_owned());
            assert_eq!(lines(&b), want, "{text}");
            assert!(!lines(&b).contains(&"Paragraph".to_owned()), "{text}");
            assert_eq!(
                a.blocks.iter().map(|x| x.kind).collect::<Vec<_>>(),
                b.blocks.iter().map(|x| x.kind).collect::<Vec<_>>(),
                "{text}"
            );
            assert!(!refusal_justified(&a, 0, "F"), "{text}");
            // Written again, nothing changes.
            assert_eq!(b.outcome_edit(0, "F").unwrap(), None, "{text}");
        }
        // A sibling right below interrupts the line, so no blank line goes after it (the list
        // stays tight).
        assert_eq!(
            write("- [ ] Q\n  ---\n- [ ] R\n", 0, "F"),
            "- [ ] Q\n  ---\n  Outcome: F\n- [ ] R\n"
        );
    }

    #[test]
    fn r_3_1_71_crlf_notes_keep_their_shape() {
        // R-3.1.71, R-3.1.4: the session gives inserted lines the note's ending; the edit
        // itself reads back as the Outcome.
        let text = "- [ ] Q\r\n  - [ ] A\r\n";
        let out = write(text, 0, "A");
        assert_eq!(parse(&out).outcome(0).unwrap().text, "A");
        assert_eq!(parse(&out).tasks.len(), 2);
    }

    /// Whether `outcome_edit` may refuse to write `outcome` as task `index`'s Outcome, judged
    /// apart from it (R-3.1.71): the plain line (after a blank line when the line above is in a
    /// table or quote of the description) would fall inside a code block left open above, would
    /// not be in the task's item at all, would take in the line right below it as its lazy
    /// continuation (R-3.1.20) even with a blank line after it, or a text with a pipe would make
    /// it a table's header row above a delimiter row there (R-3.1.69). Nothing else: a task
    /// followed by a sibling, a heading or a blank line, and a line outside the item below a
    /// table, rule or closed fence, are never refused.
    fn refusal_justified(note: &ParsedNote, index: usize, outcome: &str) -> bool {
        let src = note.source();
        let text_of = |n: u32| note.line(n).map(|l| &src[l.start..l.content_end]);
        let delimiter_at = |n: u32| {
            text_of(n).is_some_and(|t| {
                let t = t.trim();
                t.starts_with('|') && t.contains('-') && t.chars().all(|c| "|-: \t".contains(c))
            })
        };
        let piped = outcome.contains('|');
        if let Some(o) = note.outcome(index) {
            return piped && delimiter_at(o.line + 1);
        }
        let task = &note.tasks[index];
        let first_sub = task
            .subtasks
            .first()
            .map_or(u32::MAX, |&s| note.tasks[s].location.line);
        let last = task
            .description
            .iter()
            .take_while(|d| d.line < first_sub)
            .last();
        // A fence left open above: the line would be code. After a closed one the line goes in
        // (with a blank line after it when the line below would be taken in).
        let open_fence = |d: &crate::model::DescriptionLine| {
            note.code_blocks
                .iter()
                .any(|c| c.fenced && c.fence_spans.len() < 2 && c.span.contains(d.span))
        };
        if last.is_some_and(open_fence) {
            return true;
        }
        let above = last.map_or(task.location.line, |d| d.line);
        let below = above + 1;
        if piped && delimiter_at(below) {
            return true;
        }
        // The plain insertion, built here from R-3.1.71's wording: at the first description
        // line's indentation, else the checkbox's; after a blank line, at least at the checkbox,
        // when the line above is in a table or quote that starts in the description.
        let leading = |raw: &str| -> String {
            raw.chars()
                .take_while(|c| matches!(c, ' ' | '\t'))
                .collect()
        };
        let task_line = &src[task.location.line_span.range()];
        let mut checkbox = leading(task_line);
        while checkbox.len() < task_line.find('[').unwrap_or(0) {
            checkbox.push(' ');
        }
        let mut indent = match task.description.first() {
            Some(d) => leading(&src[d.span.range()]),
            None => checkbox.clone(),
        };
        let blank = note.blocks.iter().any(|b| {
            matches!(
                b.kind,
                crate::format::BlockKind::Table | crate::format::BlockKind::Quote
            ) && b.line > task.location.line
                && (b.line..=b.last_line).contains(&above)
        });
        if blank && indent.len() < checkbox.len() {
            indent = checkbox;
        }
        let Some(line) = note.line(above) else {
            return false;
        };
        // Or the plain line is not in the task's item at all: at the indentation of a first
        // description line written lazily at column 0, below a closed fence, a table or a rule.
        let gap = if blank { "\n" } else { "" };
        let mut plain = src.to_owned();
        plain.insert_str(
            line.end,
            &format!("{gap}{indent}Outcome: {}\n", outcome.trim()),
        );
        let own = below + u32::from(blank);
        let outside = !parse(&plain)
            .tasks
            .get(index)
            .is_some_and(|t| t.description.iter().any(|d| d.line == own));
        if outside {
            return true;
        }
        if text_of(below).is_none_or(|t| t.trim().is_empty()) {
            return false;
        }
        // The line below is taken in by the plain line, and still by the line with a blank line
        // after it (R-3.1.71: a line outside the item right below gets one).
        let takes_in = |after: &str| {
            let mut tried = src.to_owned();
            tried.insert_str(
                line.end,
                &format!("{gap}{indent}Outcome: {}\n{after}", outcome.trim()),
            );
            let shifted = below + 1 + u32::from(blank) + u32::from(!after.is_empty());
            parse(&tried)
                .tasks
                .get(index)
                .is_some_and(|t| t.description.iter().any(|d| d.line == shifted))
        };
        takes_in("") && takes_in("\n")
    }

    #[test]
    fn r_3_1_71_a_task_followed_by_a_sibling_is_never_refused() {
        // R-3.1.71, R-3.1.20: a task line, a heading or a delimiter row without a piped text
        // right below interrupts the Outcome's paragraph, so nothing is taken in and the write
        // goes ahead; the round-trip property's oracle agrees that a refusal there has no
        // reason.
        for (text, pick, written) in [
            (
                "- [ ] First\n  Context line\n- [ ] Q\n",
                0,
                "- [ ] First\n  Context line\n  Outcome: A\n- [ ] Q\n",
            ),
            (
                "- [ ] First\n- [ ] Q\n  Context line\n# Heading\n",
                1,
                "- [ ] First\n- [ ] Q\n  Context line\n  Outcome: A\n# Heading\n",
            ),
            (
                "- [ ] First\n  > quoted\n- [ ] Q\n",
                0,
                "- [ ] First\n  > quoted\n\n  Outcome: A\n- [ ] Q\n",
            ),
        ] {
            assert_eq!(write(text, pick, "A"), written, "{text}");
            assert!(!refusal_justified(&parse(text), pick, "A"), "{text}");
        }
        // The refusals it does justify: a fence left open, a line that would not be in the
        // item (a first description line written lazily at column 0 sets its indentation, and a
        // closed fence above ends the paragraph), a piped text above a delimiter row.
        for (text, outcome) in [
            ("- [ ] Q\n  ```\n  code\n", "G"),
            ("- [ ] Q\nParagraph\n  ```\n  ```\n", "G"),
            ("- [ ] Q\n\n  Outcome: old\n  | - | - |\n", "a | b"),
        ] {
            assert!(refusal_justified(&parse(text), 0, outcome), "{text}");
            assert_eq!(
                parse(text).outcome_edit(0, outcome),
                Err(OutcomeError::NoRoom(outcome.to_owned())),
                "{text}"
            );
        }
    }

    fn note_text() -> impl Strategy<Value = String> {
        crate::format::test_notes::note_from(vec![
            "- [ ] Q",
            "- [x] Done thing @id(t-aa1)",
            "  - [ ] Option A",
            "  - [x] Other: see [[Note]]",
            "    - [ ] deep",
            "  Context line",
            "  - a bullet",
            "  Outcome: earlier",
            "",
            "# Heading",
            "Paragraph",
            "  ```",
            "  | a | b |",
            "  | - | - |",
            "  > quoted",
        ])
    }

    proptest! {
        #[test]
        fn r_3_1_71_outcome_round_trips(text in note_text(), outcome in "[^\r\n]{0,40}", pick in 0usize..8) {
            // R-3.1.71: a written Outcome reads back as written (trimmed), every other task
            // keeps its title, structure and Outcome, writing it again changes nothing, and the
            // text outside the edit is kept byte for byte (R-3.1.25).
            let note = parse(&text);
            let index = pick % note.tasks.len();
            let edit = match note.outcome_edit(index, &outcome) {
                Ok(edit) => edit,
                Err(e) => {
                    prop_assert!(matches!(e, OutcomeError::NoRoom(_)), "{e}");
                    prop_assert!(refusal_justified(&note, index, &outcome), "refused for no reason: {text:?}");
                    return Ok(());
                }
            };
            let Some(edit) = edit else {
                let want = outcome.trim();
                prop_assert!(want.is_empty() || note.outcome(index).map(|o| o.text).as_deref() == Some(want));
                return Ok(());
            };
            let (after, back) = crate::format::test_notes::applied_keeping_tasks(&text, &edit)?;
            prop_assert_eq!(back.outcome(index).map(|o| o.text), Some(outcome.trim().to_owned()));
            for i in (0..note.tasks.len()).filter(|&i| i != index) {
                prop_assert_eq!(back.outcome(i).map(|o| o.text), note.outcome(i).map(|o| o.text));
            }
            // The blocks are the ones there were (R-3.1.64), each moved only by the lines the
            // edit inserted: the line joins no table or quote and takes in no line.
            let start = edit.range.start;
            let at = u32::try_from(text[..start].matches('\n').count()).unwrap() + 1;
            let first_moved = if start == 0 || text.as_bytes()[start - 1] == b'\n' { at } else { at + 1 };
            let grown = u32::try_from(after.matches('\n').count() - text.matches('\n').count()).unwrap();
            let moved = |l: u32| if l >= first_moved { l + grown } else { l };
            prop_assert_eq!(
                note.blocks.iter().map(|b| (b.kind, moved(b.line), moved(b.last_line))).collect::<Vec<_>>(),
                back.blocks.iter().map(|b| (b.kind, b.line, b.last_line)).collect::<Vec<_>>()
            );
            // Every task's description is the one it had, apart from task `index`'s Outcome
            // line (R-3.1.20).
            for i in 0..note.tasks.len() {
                let rest = |n: &ParsedNote| -> Vec<String> {
                    let skip = if i == index { n.outcome(i).map(|o| o.line) } else { None };
                    n.tasks[i].description.iter().filter(|d| Some(d.line) != skip).map(|d| d.text.clone()).collect()
                };
                prop_assert_eq!(rest(&note), rest(&back), "task {}", i);
            }
            prop_assert_eq!(back.outcome_edit(index, &outcome).unwrap(), None);
        }
    }
}
