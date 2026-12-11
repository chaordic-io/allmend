// SPDX-License-Identifier: AGPL-3.0-or-later
//! The "/" menu's procedure items as text (R-3.10.53, R-3.6.99; docs/proposals/procedure-guidance.md
//! §3.4, step 5): Decision, Section and Input, each a pure function of the text the editor holds,
//! returning the few replacements it makes and the selection afterwards, so the app writes no
//! markdown or YAML of its own (one implementation of the format).
//!
//! Minimal writes (R-3.1.25): a Decision or a Section is inserted on lines of its own (in the
//! place of a blank line, or of a list marker with nothing after it) and a Decision's section
//! appended at the note's end; an Input inserts `{{name}}` at the cursor and touches only the
//! `inputs:` entry of the frontmatter. Every edit is applied, parsed again and checked before it
//! is returned: the note is still a procedure, the inserted parts read back as what was asked
//! for, and it has no per-note problem (R-3.1.80) it did not have before. An edit that would not
//! is refused, so nothing half-written reaches the note.

use std::collections::BTreeMap;

use super::api::{ProcedureEdit, ProcedureOp, TextChange};
use super::error::{ApiError, InputNameProblem, Refusal};
use crate::format::procedure::{Procedure, decision_at};
use crate::format::template::{is_variable, variable_name};
use crate::format::{Edit, Line, ParsedNote, apply_edits, dominant_ending, yaml_scalar};
use crate::model::Span;

/// The frontmatter key that lists a procedure's inputs (R-3.1.77).
const INPUTS_KEY: &str = "inputs";
/// The step a Decision's new section starts with (docs/proposals/procedure-guidance.md §3.4).
const SECTION_STEP: &str = "…";

/// Applies `op` to `text`, a procedure being written whose cursor is on `line` (1-based; one past
/// the last line is the empty line after a final line break). See [`ProcedureOp`].
///
/// # Errors
/// `invalid`: text that is no procedure, a line it does not have or one in
/// its frontmatter, a column outside the line; for an Input a name that can be no input, with the
/// refusal [`Refusal::InputName`]; an edit that would not read back as intended.
pub fn edit_procedure(text: &str, line: u32, op: &ProcedureOp) -> Result<ProcedureEdit, ApiError> {
    // The note's path changes nothing here: a procedure is one by its frontmatter (R-3.1.77).
    let path = crate::format::template::scratch_path();
    let note = ParsedNote::parse(path.clone(), text);
    let Some(before) = Procedure::read(&note) else {
        return Err(ApiError::invalid(
            "the note is no procedure (`type: procedure`)",
        ));
    };
    let at = Cursor::new(&note, line)?;
    let edit = match op {
        ProcedureOp::Decision {
            question,
            yes,
            no,
            section,
        } => decision(&note, &before, &at, [question, yes, no], section)?,
        ProcedureOp::Section => section(&note, &at)?,
        ProcedureOp::Input { name, column } => input(&note, &before, &at, name, *column)?,
    };
    // Whatever the op, the result is a procedure with no per-note problem it did not have.
    let after = ParsedNote::parse(path, apply(text, &edit.changes)?);
    let fine = Procedure::read(&after).is_some_and(|p| {
        let mut was = problems(&note, &before);
        problems(&after, &p)
            .into_iter()
            .all(|(k, n)| match was.get_mut(&k) {
                Some(left) if *left >= n => {
                    *left -= n;
                    true
                }
                _ => false,
            })
    });
    // A Decision or Section adds its own lines and changes how none of the others read: every
    // heading stays one, with one more, and no line after the block joins its last step (an
    // indented line would, whatever blank line comes between; nothing re-indents it, so the
    // edit is refused, R-3.6.99).
    let adds_block = !matches!(op, ProcedureOp::Input { .. });
    if !fine || (adds_block && !keeps_the_rest(&note, &after, &edit.changes)) {
        return Err(unwritable(op));
    }
    Ok(edit)
}

/// Whether `after` (`note` with `changes`, insertions in order) keeps every heading `note` had,
/// with exactly one more, and every list item that starts in an inserted text ends in it.
fn keeps_the_rest(note: &ParsedNote, after: &ParsedNote, changes: &[TextChange]) -> bool {
    let mut left: Vec<(u8, &str)> = after
        .headings
        .iter()
        .map(|h| (h.level, h.text.as_str()))
        .collect();
    for h in &note.headings {
        match left.iter().position(|&k| k == (h.level, h.text.as_str())) {
            Some(i) => {
                left.swap_remove(i);
            }
            None => return false,
        }
    }
    if left.len() != 1 {
        return false;
    }
    // The inserted texts' bytes in `after`.
    let mut shift = 0isize;
    let inserted: Vec<(usize, usize)> = changes
        .iter()
        .map(|c| {
            let start = c.span.start.saturating_add_signed(shift);
            shift += c.insert.len().cast_signed() - (c.span.end - c.span.start).cast_signed();
            (start, start + c.insert.len())
        })
        .collect();
    after.list_items.iter().all(|i| {
        inserted
            .iter()
            .find(|&&(a, b)| a <= i.span.start && i.span.start < b)
            .is_none_or(|&(_, b)| after.line(i.last_line).is_some_and(|l| l.content_end <= b))
    })
}

/// The per-note problems (R-3.1.80) as counts by code and name, which an edit moves but must not add.
fn problems(note: &ParsedNote, p: &Procedure) -> BTreeMap<(&'static str, Option<String>), usize> {
    let mut out = BTreeMap::new();
    for (d, name) in crate::lint::procedure_problems(note, p) {
        *out.entry((d.code.as_str(), name)).or_insert(0) += 1;
    }
    out
}

/// The refusal of an edit that would not read back as intended.
fn unwritable(op: &ProcedureOp) -> ApiError {
    let e = ApiError::invalid("the edit would not read back as intended");
    match op {
        ProcedureOp::Input { .. } => e.with_field("name").with_refusal(Refusal::InputName {
            reason: InputNameProblem::Unwritable,
        }),
        _ => e,
    }
}

/// `text` with `changes` applied by the format layer's one applier (R-3.1.25): a change outside
/// the text, inside a character or over another is `invalid`.
fn apply(text: &str, changes: &[TextChange]) -> Result<String, ApiError> {
    let edits: Vec<Edit> = changes
        .iter()
        .map(|c| Edit::replace(c.span, c.insert.clone()))
        .collect();
    apply_edits(text, &edits).map_err(|e| ApiError::invalid(e.to_string()))
}

/// The cursor's line: its bytes, or the empty line after the text's last line break.
struct Cursor {
    /// 1-based.
    number: u32,
    /// The line (`start == content_end == end` for the empty last line).
    line: Line,
    /// Whether it is the empty line after the last line break (no line of the parse).
    virtual_end: bool,
}

impl Cursor {
    fn new(note: &ParsedNote, number: u32) -> Result<Self, ApiError> {
        let lines = note.lines();
        let text = note.source();
        let index = usize::try_from(number)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .ok_or_else(|| ApiError::invalid(format!("no line {number}")))?;
        let (line, virtual_end) = match lines.get(index) {
            Some(l) => (*l, false),
            None if index == lines.len() && lines.last().is_none_or(|l| l.end > l.content_end) => {
                let end = text.len();
                (
                    Line {
                        start: end,
                        content_end: end,
                        end,
                    },
                    true,
                )
            }
            None => return Err(ApiError::invalid(format!("no line {number}"))),
        };
        if note
            .frontmatter
            .as_ref()
            .is_some_and(|f| f.span.start <= line.start && line.start < f.span.end)
        {
            return Err(ApiError::invalid(format!(
                "line {number} is in the frontmatter"
            )));
        }
        Ok(Self {
            number,
            line,
            virtual_end,
        })
    }

    fn text<'t>(&self, note: &'t ParsedNote) -> &'t str {
        &note.source()[self.line.start..self.line.content_end]
    }
}

/// Where a block of lines goes: replacing `span` (a blank line's text, or nothing at a line's
/// end), indented by `indent`.
struct Place {
    span: Span,
    indent: String,
    /// A line break before the block: it goes after a last line that has none.
    before: bool,
    /// A line break after the block: it goes between a line's break and the next line.
    own_break: bool,
    /// The line after the block, if any (1-based): a blank line is put between when it would
    /// otherwise read on into the block.
    next: Option<u32>,
}

/// The leading spaces and tabs of `s`.
fn indent_of(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches([' ', '\t']).len()]
}

/// Whether `s` is blank, or a list marker with nothing after it (`- `, `- [ ] `, `1. `).
fn is_bare(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return true;
    }
    let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = if digits > 0 {
        t[digits..].strip_prefix(['.', ')'])
    } else {
        t.strip_prefix(['-', '*', '+'])
    };
    matches!(rest.map(str::trim), Some("" | "[ ]"))
}

/// The innermost list item holding line `n`, as an index into the parse's list items.
fn item_at(note: &ParsedNote, n: u32) -> Option<usize> {
    note.list_items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.line <= n && n <= i.last_line)
        .max_by_key(|(_, i)| i.line)
        .map(|(k, _)| k)
}

/// Line `n`, or the last line of the heading it is in (a setext heading's underline), so a block
/// put after it never splits a heading.
fn heading_end(note: &ParsedNote, n: u32) -> u32 {
    let Some(l) = note.line(n) else { return n };
    note.headings
        .iter()
        .find(|h| h.span.start <= l.start && l.start < h.span.end)
        .and_then(|h| note.lines().iter().position(|x| x.end == h.span.end))
        .and_then(|i| u32::try_from(i + 1).ok())
        .unwrap_or(n)
}

/// The place after line `n` (1-based, a line of the parse).
fn after_line(note: &ParsedNote, n: u32, indent: String) -> Result<Place, ApiError> {
    let l = note
        .line(n)
        .ok_or_else(|| ApiError::invalid(format!("no line {n}")))?;
    let last = l.end == l.content_end;
    Ok(Place {
        span: Span::new(l.end, l.end),
        indent,
        before: last,
        own_break: !last,
        next: (!last).then_some(n + 1),
    })
}

/// The place of the cursor's line itself (blank, or a bare list marker).
fn in_place(at: &Cursor, indent: String) -> Place {
    Place {
        span: Span::new(at.line.start, at.line.content_end),
        indent,
        before: false,
        own_break: false,
        next: (!at.virtual_end && at.line.end > at.line.content_end).then_some(at.number + 1),
    }
}

/// `lines` (each without its line break) as written at `place` in `note`: indented, with the
/// line breaks they need, and a blank line after them when the next line would otherwise read
/// on into them: anything but a list item no deeper than `depth`, the block's own list's
/// indentation. Gives the change and where the block's first line starts in its `insert`.
fn block_at(note: &ParsedNote, place: &Place, lines: &[&str], depth: usize) -> (TextChange, usize) {
    let nl = dominant_ending(note.source());
    let mut insert = String::new();
    if place.before {
        insert.push_str(nl);
    }
    let first = insert.len();
    let body: Vec<String> = lines
        .iter()
        .map(|l| format!("{}{l}", place.indent))
        .collect();
    insert.push_str(&body.join(nl));
    if place.own_break {
        insert.push_str(nl);
    }
    if let Some(next) = place.next.and_then(|n| note.line(n)) {
        let text = &note.source()[next.start..next.content_end];
        // A list item no deeper than the block's own is a line of its own; anything else
        // written right after the block's last item would read on into it.
        let item_line = note
            .list_items
            .iter()
            .any(|i| i.line_span.start == next.start && indent_of(text).len() <= depth);
        if !text.trim().is_empty() && !item_line {
            insert.push_str(nl);
        }
    }
    (
        TextChange {
            span: place.span,
            insert,
        },
        first,
    )
}

/// Decision (R-3.10.53): the question and its two options at the cursor's line, at its list's
/// indentation, and the section the first option leads to at the note's end.
fn decision(
    note: &ParsedNote,
    p: &Procedure,
    at: &Cursor,
    [question, yes, no]: [&String; 3],
    section: &str,
) -> Result<ProcedureEdit, ApiError> {
    let (question, yes, no) = (question.trim(), yes.trim(), no.trim());
    let name = free_section_name(p, section.trim());
    let place = match item_at(note, at.number) {
        Some(k) => {
            let item = &note.list_items[k];
            let marker_line = &note.source()[item.line_span.range()];
            let indent = indent_of(marker_line).to_owned();
            if item.line == at.number && item.last_line == at.number && is_bare(marker_line) {
                in_place(at, indent)
            } else {
                after_line(note, item.last_line, indent)?
            }
        }
        None if at.text(note).trim().is_empty() => in_place(at, String::new()),
        None => after_line(note, heading_end(note, at.number), String::new())?,
    };
    // A list that starts right after it, deeper, would take the block's options as its own
    // items: the block joins that list at its indentation instead.
    let mut place = place;
    if let Some(next) = place
        .next
        .and_then(|n| note.list_items.iter().find(|i| i.line == n))
    {
        let indent = indent_of(&note.source()[next.line_span.range()]);
        if indent.len() > place.indent.len() {
            indent.clone_into(&mut place.indent);
        }
    }
    let lines = [
        format!("- [ ] {question}"),
        format!("  - [ ] {yes} → [[#{name}]]"),
        format!("  - [ ] {no}"),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (mut first, offset) = block_at(note, &place, &lines, place.indent.len());
    let text = note.source();
    let tail = section_tail(
        &apply(text, std::slice::from_ref(&first))?,
        &name,
        dominant_ending(text),
    );
    let question_start = first.span.start + offset + place.indent.len() + "- [ ] ".len();
    let selection = Span::new(question_start, question_start + question.len());
    let changes = if first.span.end == text.len() {
        first.insert.push_str(&tail);
        vec![first]
    } else {
        vec![
            first,
            TextChange {
                span: Span::new(text.len(), text.len()),
                insert: tail,
            },
        ]
    };
    let edit = ProcedureEdit { changes, selection };
    check_decision(note, &edit, question, [yes, no], &name)?;
    Ok(edit)
}

/// What goes at the end of `composed` for a Decision's section `name`: a line break when the
/// last line has none, a blank line unless it ends in one, then the heading and its step.
fn section_tail(composed: &str, name: &str, nl: &str) -> String {
    let trimmed = composed.trim_end_matches(['\n', '\r']);
    let breaks = composed[trimmed.len()..].replace("\r\n", "\n").len();
    let last = trimmed.rsplit(['\n', '\r']).next().unwrap_or("");
    let mut tail = String::new();
    if breaks == 0 && !composed.is_empty() {
        tail.push_str(nl);
    }
    if !(trimmed.is_empty() || breaks >= 2 || last.trim().is_empty()) {
        tail.push_str(nl);
    }
    tail.push_str("## ");
    tail.push_str(name);
    tail.push_str(nl);
    tail.push_str("- [ ] ");
    tail.push_str(SECTION_STEP);
    tail.push_str(nl);
    tail
}

/// `base`, or the first of `base 2`, `base 3`, … that names no section of `p` (as heading links
/// match them, R-3.1.77).
fn free_section_name(p: &Procedure, base: &str) -> String {
    if p.section(base).is_none() {
        return base.to_owned();
    }
    // Among `sections + 1` more names one is free.
    (2..=p.sections.len() + 2)
        .map(|n| format!("{base} {n}"))
        .find(|name| p.section(name).is_none())
        .unwrap_or_else(|| base.to_owned())
}

/// The Decision reads back as asked: the selected text is the question of a decision with the
/// two options in order, the first leading to the new section, which has its one step.
fn check_decision(
    note: &ParsedNote,
    edit: &ProcedureEdit,
    question: &str,
    [yes, no]: [&str; 2],
    name: &str,
) -> Result<(), ApiError> {
    let text = apply(note.source(), &edit.changes)?;
    let after = ParsedNote::parse(note.path.clone(), text.as_str());
    let sel = edit.selection;
    let ok = text.get(sel.range()) == Some(question)
        && Procedure::read(&after).is_some_and(|p| {
            let options = after
                .tasks
                .iter()
                .position(|t| {
                    t.location.line_span.start <= sel.start && sel.end <= t.location.line_span.end
                })
                .and_then(|i| decision_at(&after, i))
                .map(|d| d.options);
            options.is_some_and(|o| {
                o.len() == 2
                    && o[0].label == yes
                    && o[0].section.as_deref() == Some(name)
                    && o[1].label == no
                    && o[1].section.is_none()
            }) && p.section(name).is_some_and(|s| s.steps.len() == 1)
        });
    if ok {
        Ok(())
    } else {
        Err(ApiError::invalid(
            "the decision would not read back as intended",
        ))
    }
}

/// Section (R-3.10.53): `## ` and an empty step under it, the cursor after `## `: at the cursor's
/// line outside a list (in its place when blank), else after the list the cursor is in.
fn section(note: &ParsedNote, at: &Cursor) -> Result<ProcedureEdit, ApiError> {
    let blank = |n: u32| {
        note.line(n)
            .is_some_and(|l| note.source()[l.start..l.content_end].trim().is_empty())
    };
    let place = match item_at(note, at.number) {
        Some(k) => {
            // The list the item is in: its outermost item, then the top-level items that follow
            // it with only blank lines between.
            let mut top = k;
            while let Some(parent) = note.list_items[top].parent {
                top = parent;
            }
            let mut last = note.list_items[top].last_line;
            while let Some(i) = note
                .list_items
                .iter()
                .find(|i| i.parent.is_none() && i.line > last && (last + 1..i.line).all(blank))
            {
                last = i.last_line;
            }
            after_line(note, last, String::new())?
        }
        None if at.text(note).trim().is_empty() => in_place(at, String::new()),
        None => after_line(note, heading_end(note, at.number), String::new())?,
    };
    // A list right after it is the section's steps: the empty step joins it at its indentation,
    // so it never takes that list's items as its own subtasks.
    let step = place
        .next
        .and_then(|n| note.list_items.iter().find(|i| i.line == n))
        .map_or("", |i| indent_of(&note.source()[i.line_span.range()]));
    let step_line = format!("{step}- [ ] ");
    let (change, offset) = block_at(note, &place, &["## ", &step_line], step.len());
    let heading = change.span.start + offset;
    let cursor = heading + "## ".len();
    let edit = ProcedureEdit {
        changes: vec![change],
        selection: Span::new(cursor, cursor),
    };
    // The heading reads back as a `##` where the cursor goes.
    let after = ParsedNote::parse(note.path.clone(), apply(note.source(), &edit.changes)?);
    if !after
        .headings
        .iter()
        .any(|h| h.level == 2 && h.span.start == heading)
    {
        return Err(ApiError::invalid(
            "the section would not read back as intended",
        ));
    }
    Ok(edit)
}

/// Why `name` can be no input (R-3.1.77), or `None` when it can be one.
fn name_problem(name: &str) -> Option<InputNameProblem> {
    if variable_name(name).is_empty() {
        Some(InputNameProblem::Empty)
    } else if name.contains([':', '{', '}', '\n', '\r']) {
        Some(InputNameProblem::Character)
    } else if is_variable(name) {
        Some(InputNameProblem::Variable)
    } else {
        None
    }
}

/// The refusal of an Input's name.
fn refuse(reason: InputNameProblem) -> ApiError {
    ApiError::invalid(format!("the name can be no input: {reason:?}"))
        .with_field("name")
        .with_refusal(Refusal::InputName { reason })
}

/// Input (R-3.10.53): `{{name}}` at the cursor, and `name` added to `inputs:` unless it is there.
fn input(
    note: &ParsedNote,
    p: &Procedure,
    at: &Cursor,
    name: &str,
    column: usize,
) -> Result<ProcedureEdit, ApiError> {
    let name = name.trim();
    if let Some(reason) = name_problem(name) {
        return Err(refuse(reason));
    }
    let text = note.source();
    let pos = at.line.start.checked_add(column);
    let Some(pos) = pos.filter(|&p| p <= at.line.content_end && text.is_char_boundary(p)) else {
        return Err(ApiError::invalid(format!(
            "column {column} is not in line {}",
            at.number
        )));
    };
    let (written, mut changes) = match p.input(name) {
        Some(existing) => (existing.to_owned(), Vec::new()),
        None => (name.to_owned(), vec![add_input(note, name)?]),
    };
    let placeholder = format!("{{{{{written}}}}}");
    // The frontmatter changes all lie before `pos`, so what they remove is at most `pos`: added
    // first, removed after, the cursor's place never goes below zero (a shorter `inputs:` entry).
    let inserted: usize = changes.iter().map(|c| c.insert.len()).sum();
    let removed: usize = changes.iter().map(|c| c.span.end - c.span.start).sum();
    let cursor = (pos + inserted + placeholder.len())
        .checked_sub(removed)
        .ok_or_else(|| refuse(InputNameProblem::Unwritable))?;
    changes.push(TextChange {
        span: Span::new(pos, pos),
        insert: placeholder,
    });
    let edit = ProcedureEdit {
        changes,
        selection: Span::new(cursor, cursor),
    };
    // The name reads back as an input, and `inputs:` is no less a list of names than it was.
    let after = ParsedNote::parse(note.path.clone(), apply(text, &edit.changes)?);
    let ok = Procedure::read(&after)
        .is_some_and(|q| q.input(name).is_some() && (p.inputs_invalid || !q.inputs_invalid));
    if ok {
        Ok(edit)
    } else {
        Err(refuse(InputNameProblem::Unwritable))
    }
}

/// The change that adds `name` to the frontmatter's `inputs:` (R-3.10.53), checked to read back
/// as the list it was with `name` at its end and every other field as it was.
fn add_input(note: &ParsedNote, name: &str) -> Result<TextChange, ApiError> {
    let text = note.source();
    let fm = note
        .frontmatter
        .as_ref()
        .ok_or_else(|| ApiError::invalid("the note has no frontmatter"))?;
    let nl = dominant_ending(text);
    let old = fm.fields.get(INPUTS_KEY);
    let mut want: Vec<serde_json::Value> = match old {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(serde_json::Value::Array(a)) => a.clone(),
        Some(serde_json::Value::Object(_)) => return Err(refuse(InputNameProblem::Inputs)),
        Some(scalar) => vec![scalar.clone()],
    };
    want.push(serde_json::Value::String(name.to_owned()));
    // The name as YAML writes it plainly where it can, else double-quoted (JSON's quoting is
    // YAML's): a plain scalar can read differently inside `[…]`; each is checked.
    let forms = [
        yaml_scalar(name),
        serde_json::Value::String(name.to_owned()).to_string(),
    ];
    let mut tries: Vec<TextChange> = Vec::new();
    let Some(entry) = fm.key_entry(INPUTS_KEY) else {
        tries.extend(forms.iter().map(|item| TextChange {
            span: Span::new(fm.yaml_span.end, fm.yaml_span.end),
            insert: format!("{INPUTS_KEY}: [{item}]{nl}"),
        }));
        return tries
            .into_iter()
            .find_map(|c| checked(note, c, &want))
            .ok_or_else(|| refuse(InputNameProblem::Unwritable));
    };
    let entry_text = &text[entry.span.range()];
    let first_end = entry_text.find(['\n', '\r']).unwrap_or(entry_text.len());
    let first = &entry_text[..first_end];
    let raw = first.split_once(':').map_or("", |(_, v)| v);
    let (value, comment) = key_line_comment(note, raw, old);
    for item in &forms {
        if value.is_empty() && entry_text.trim_end_matches(['\n', '\r']).len() > first_end {
            // A block list: one more item after its last, indented as that one.
            let last = entry_text
                .trim_end_matches(['\n', '\r'])
                .rsplit(['\n', '\r'])
                .next()
                .unwrap_or("");
            tries.push(TextChange {
                span: Span::new(entry.span.end, entry.span.end),
                insert: format!("{}- {item}{nl}", indent_of(last)),
            });
        }
        if let Some(close) = flow_close(first) {
            // A flow list on the key's line: the name before its `]`, a comment after it kept.
            let inside = first[..close].rsplit_once('[').map_or("", |(_, i)| i);
            let sep = if inside.trim().is_empty() { "" } else { ", " };
            let at = entry.span.start + close;
            let before_blank = inside.len() - inside.trim_end().len();
            tries.push(TextChange {
                span: Span::new(at - before_blank, at),
                insert: format!("{sep}{item}"),
            });
        }
    }
    // Else, or when none of those reads back: the entry written again as a flow list.
    for quoted in [false, true] {
        let rendered: Option<Vec<String>> = want
            .iter()
            .map(|v| match v {
                serde_json::Value::String(_) if quoted => Some(v.to_string()),
                serde_json::Value::String(s) => Some(yaml_scalar(s)),
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .collect();
        if let Some(items) = rendered {
            let term = &entry_text[entry_text.trim_end_matches(['\n', '\r']).len()..];
            let term = if term.is_empty() { nl } else { term };
            tries.push(TextChange {
                span: entry.span,
                insert: format!("{INPUTS_KEY}: [{}]{comment}{term}", items.join(", ")),
            });
        }
    }
    tries
        .into_iter()
        .find_map(|c| checked(note, c, &want))
        .ok_or_else(|| refuse(InputNameProblem::Unwritable))
}

/// The value on the `inputs:` key's line (`raw`, what follows the `:`) and the comment after it,
/// with the blanks before it, kept as written (R-3.10.53, R-3.1.25). A `#` after a blank starts
/// the comment when nothing is before it (a block list's or an empty key's comment), or when
/// what is before it reads as the value `old` (so a `#` inside a quoted name is no comment).
fn key_line_comment<'a>(
    note: &ParsedNote,
    raw: &'a str,
    old: Option<&serde_json::Value>,
) -> (&'a str, &'a str) {
    let comment_at = raw.match_indices('#').map(|(i, _)| i).find(|&i| {
        let before = &raw[..i];
        if !before.ends_with([' ', '\t']) {
            return false;
        }
        if before.trim().is_empty() {
            return true;
        }
        let alone = ParsedNote::parse(
            note.path.clone(),
            format!("---\n{INPUTS_KEY}:{before}\n---\n"),
        );
        alone
            .frontmatter
            .is_some_and(|fm| fm.error.is_none() && fm.fields.get(INPUTS_KEY) == old)
    });
    match comment_at {
        Some(i) => {
            let blank = raw[..i].trim_end_matches([' ', '\t']).len();
            (raw[..blank].trim(), &raw[blank..])
        }
        None => (raw.trim(), ""),
    }
}

/// Where the `]` that ends a flow list on `line` (the key's line) is: its last `]`, followed by
/// nothing or by a comment.
fn flow_close(line: &str) -> Option<usize> {
    let close = line.rfind(']')?;
    let rest = &line[close + 1..];
    (rest.trim().is_empty() || rest.starts_with([' ', '\t']) && rest.trim_start().starts_with('#'))
        .then_some(close)
}

/// `change` when the frontmatter after it reads `inputs:` as `want` and every other field as
/// before.
fn checked(
    note: &ParsedNote,
    change: TextChange,
    want: &[serde_json::Value],
) -> Option<TextChange> {
    let before = note.frontmatter.as_ref()?;
    let text = apply(note.source(), std::slice::from_ref(&change)).ok()?;
    let after = ParsedNote::parse(note.path.clone(), text);
    let fm = after.frontmatter.as_ref()?;
    let ok = fm.error.is_none()
        && fm.fields.get(INPUTS_KEY) == Some(&serde_json::Value::Array(want.to_vec()))
        && fm.fields.len()
            == before.fields.len() + usize::from(!before.fields.contains_key(INPUTS_KEY))
        && before
            .fields
            .iter()
            .all(|(k, v)| k == INPUTS_KEY || fm.fields.get(k) == Some(v));
    ok.then_some(change)
}

#[cfg(test)]
mod tests;
