// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pipe tables written through table ops (R-3.1.69): set a cell, insert, delete or move a row or
//! a column, align a column, tidy the columns, fill cells from a paste, and a new table of a
//! given size.
//!
//! Each op is a pure function of the note's text returning one replacement over the smallest run
//! of the table's lines that changes, so every byte outside it stays as it was (R-3.1.25). The
//! parse is the authority on where the table and its cells are; every edit is applied, parsed
//! again and checked to read back as intended before it is returned, and refused otherwise.
//!
//! Padding (docs/proposals/visual-tables.md §Q2, assumed 2026-12-02, not confirmed): columns are
//! padded to their widest cell's display width (UAX #11, `unicode-width`) only where an op
//! rewrites every line anyway (a column op, `Tidy`, a `Fill` that adds columns, a new table).
//! A cell or row op rewrites only its own row: padded to the columns' width when the table's
//! pipes line up, with single spaces when they do not, so an agent's `|a|b|` keeps its style.

use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthStr;

use super::{Alignment, BlockKind, FormatError, Line, ParsedNote};
use crate::model::Span;
use crate::paths::VaultPath;

/// The most columns, and the most rows, [`new_table`] writes, and the most columns an op grows a
/// table to: a sanity bound, not the app's limit (R-3.1.69).
pub const MAX_TABLE_SIZE: usize = 1000;

/// The narrowest padded column: a delimiter cell of three dashes, as GitHub, Obsidian and agents
/// write it.
const MIN_WIDTH: usize = 3;

/// A change to one pipe table (R-3.1.69). Rows count the header row as row 0, then the body rows
/// from 1; the delimiter row is not one. Columns count from 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TableOp {
    /// Sets a cell's text: the text as the user means it, written on one line, trimmed, with a
    /// bare `|` escaped as `\|`.
    SetCell {
        /// The row (0 for the header).
        row: usize,
        /// The column.
        col: usize,
        /// The cell's new text.
        text: String,
    },
    /// Inserts an empty body row so that it becomes row `at` (1 to the row count; the row count
    /// appends).
    InsertRow {
        /// Where the new row goes.
        at: usize,
    },
    /// Deletes a body row; the header row cannot be deleted.
    DeleteRow {
        /// The body row (1 or more).
        row: usize,
    },
    /// Moves a body row so that it becomes row `to`.
    MoveRow {
        /// The body row moved.
        from: usize,
        /// Its index afterwards.
        to: usize,
    },
    /// Inserts an empty column so that it becomes column `at` (0 to the column count).
    InsertColumn {
        /// Where the new column goes.
        at: usize,
    },
    /// Deletes a column; a table's last column cannot be deleted.
    DeleteColumn {
        /// The column.
        col: usize,
    },
    /// Moves a column so that it becomes column `to`.
    MoveColumn {
        /// The column moved.
        from: usize,
        /// Its index afterwards.
        to: usize,
    },
    /// Sets a column's alignment in the delimiter row.
    Align {
        /// The column.
        col: usize,
        /// Its new alignment.
        alignment: Alignment,
    },
    /// Pads every column to its widest cell, aligning the pipes.
    Tidy,
    /// Overwrites cells from (`row`, `col`) rightward and downward (a paste), adding rows and
    /// columns as needed. Each inner list is one row's cells, as [`TableOp::SetCell`] writes them.
    Fill {
        /// The top row filled.
        row: usize,
        /// The leftmost column filled.
        col: usize,
        /// The cells, row by row.
        cells: Vec<Vec<String>>,
    },
}

/// A cell of a table: row 0 is the header row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCell {
    /// The row (0 for the header).
    pub row: usize,
    /// The column.
    pub col: usize,
}

/// What a table op writes: one replacement of `span` (byte offsets into the text the op was
/// given) by `insert`, and the cell to focus afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TableEdit {
    /// The bytes replaced: whole lines of the table.
    pub span: Span,
    /// Their replacement.
    pub insert: String,
    /// The cell to put the caret in afterwards.
    pub caret: TableCell,
}

/// A new table with `columns` columns and `rows` rows (the header row counted): the header row,
/// the delimiter row and `rows - 1` body rows, every cell empty and padded to three, with outer
/// pipes, lines ending in `\n` and no line break after the last row (R-3.1.69).
///
/// # Errors
/// [`FormatError::InvalidTable`] for no columns or rows, or more than [`MAX_TABLE_SIZE`].
pub fn new_table(columns: usize, rows: usize) -> Result<String, FormatError> {
    for (name, n) in [("columns", columns), ("rows", rows)] {
        if n == 0 || n > MAX_TABLE_SIZE {
            return Err(FormatError::InvalidTable(format!(
                "{name}: {n} is not between 1 and {MAX_TABLE_SIZE}"
            )));
        }
    }
    let widths = vec![MIN_WIDTH; columns];
    let empty = vec![String::new(); columns];
    let mut lines = vec![
        write_row("", &empty, Some(&widths), ""),
        write_delimiter("", &vec![Alignment::None; columns], &widths, ""),
    ];
    lines.extend((1..rows).map(|_| write_row("", &empty, Some(&widths), "")));
    Ok(lines.join("\n"))
}

/// Applies `op` to the pipe table whose first line is `table_line` (1-based, as the parse's
/// block reports it), returning one replacement over the smallest run of lines that changes.
///
/// # Errors
/// [`FormatError::InvalidTable`] when no table starts on `table_line`, or the op names a row or
/// column out of range, the header row for a row op that takes body rows only, or the last
/// column for a delete; [`FormatError::Unrepresentable`] when the edited table would not read
/// back as intended.
pub fn edit_table(text: &str, table_line: u32, op: &TableOp) -> Result<TableEdit, FormatError> {
    let grid = Grid::read(text, table_line)?;
    let plan = grid.plan(text, op)?;
    for outs in &plan.candidates {
        if let Some((span, insert)) = grid.finish(text, outs, &plan.cells, &plan.alignments) {
            return Ok(TableEdit {
                span,
                insert,
                caret: plan.caret,
            });
        }
    }
    Err(FormatError::Unrepresentable(format!(
        "the table on line {table_line} after {}",
        op_name(op)
    )))
}

fn op_name(op: &TableOp) -> &'static str {
    match op {
        TableOp::SetCell { .. } => "set_cell",
        TableOp::InsertRow { .. } => "insert_row",
        TableOp::DeleteRow { .. } => "delete_row",
        TableOp::MoveRow { .. } => "move_row",
        TableOp::InsertColumn { .. } => "insert_column",
        TableOp::DeleteColumn { .. } => "delete_column",
        TableOp::MoveColumn { .. } => "move_column",
        TableOp::Align { .. } => "align",
        TableOp::Tidy => "tidy",
        TableOp::Fill { .. } => "fill",
    }
}

/// A cell's text as written (R-3.1.69): line breaks become spaces, space and tab at both ends
/// are dropped, and a `|` not already escaped is written `\|`.
fn escape_cell(text: &str) -> String {
    let one_line = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let mut out = String::with_capacity(one_line.len());
    let mut prev = None;
    for c in one_line.trim_matches([' ', '\t']).chars() {
        if c == '|' && prev != Some('\\') {
            out.push('\\');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// `s` without space and tab at both ends.
fn trimmed(text: &str, s: Span) -> Span {
    let b = text.as_bytes();
    let (mut start, mut end) = (s.start, s.end);
    while start < end && matches!(b[start], b' ' | b'\t') {
        start += 1;
    }
    while end > start && matches!(b[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    Span::new(start, end)
}

/// One cell's slot between two pipes: a space, the text padded to `w` columns, a space.
fn slot(cell: &str, w: usize) -> String {
    let pad = w.saturating_sub(width(cell));
    format!(" {cell}{} ", " ".repeat(pad))
}

/// A row written whole: `prefix`, the cells between pipes (padded to `widths`, or with single
/// spaces), then `tail` (the pipe closing the last cell and any extra cells), or a closing pipe.
fn write_row(prefix: &str, cells: &[String], widths: Option<&[usize]>, tail: &str) -> String {
    let mut out = String::from(prefix);
    out.push('|');
    for (c, cell) in cells.iter().enumerate() {
        out.push_str(&slot(
            cell,
            widths.and_then(|w| w.get(c)).copied().unwrap_or(0),
        ));
        out.push('|');
    }
    if !tail.is_empty() {
        out.pop();
        out.push_str(tail);
    }
    out
}

/// A delimiter cell `w` wide (at least three) for `alignment`.
fn dashes(alignment: Alignment, w: usize) -> String {
    let w = w.max(MIN_WIDTH);
    match alignment {
        Alignment::None => "-".repeat(w),
        Alignment::Left => format!(":{}", "-".repeat(w - 1)),
        Alignment::Right => format!("{}:", "-".repeat(w - 1)),
        Alignment::Center => format!(":{}:", "-".repeat(w - 2)),
    }
}

fn write_delimiter(prefix: &str, alignments: &[Alignment], widths: &[usize], tail: &str) -> String {
    let cells: Vec<String> = alignments
        .iter()
        .zip(widths)
        .map(|(&a, &w)| dashes(a, w))
        .collect();
    write_row(prefix, &cells, Some(widths), tail)
}

/// A table line taken apart.
struct RowLine {
    line: Line,
    /// The end of the indentation and `>` markers before the row.
    prefix_end: usize,
    lead_pipe: bool,
    /// How many cells the line has, extra cells included.
    count: usize,
    /// The slots of the table's columns (between pipes, white space included), at most the
    /// table's column count.
    slots: Vec<Span>,
    /// From the pipe after the last column's cell to the end of the line's text (extra cells
    /// and the closing pipe); empty when there is none.
    tail: Span,
    /// Each column's cell text as written; empty for a cell the row lacks.
    cells: Vec<String>,
}

impl RowLine {
    /// Splits `line` at its pipes, as GFM does: a `|` after a backslash is text (R-3.1.69).
    fn read(text: &str, line: Line, cols: usize) -> Self {
        let b = text.as_bytes();
        let end = line.content_end;
        let mut i = line.start;
        while i < end && matches!(b[i], b' ' | b'\t' | b'>') {
            i += 1;
        }
        let prefix_end = i;
        let lead_pipe = i < end && b[i] == b'|';
        if lead_pipe {
            i += 1;
        }
        let mut slots = Vec::new();
        let mut pipes = Vec::new();
        let mut start = i;
        while i < end {
            // `i > prefix_end` here: a pipe at the prefix's end is the leading one.
            if b[i] == b'|' && b[i - 1] != b'\\' {
                slots.push(Span::new(start, i));
                pipes.push(i);
                start = i + 1;
            }
            i += 1;
        }
        let last = Span::new(start, end);
        if pipes.is_empty() || !trimmed(text, last).is_empty() {
            slots.push(last);
        }
        let count = slots.len();
        let tail = if count >= cols && pipes.len() >= cols {
            Span::new(pipes[cols - 1], end)
        } else {
            Span::new(end, end)
        };
        slots.truncate(cols);
        let cells = (0..cols)
            .map(|c| {
                slots
                    .get(c)
                    .map_or_else(String::new, |&s| text[trimmed(text, s).range()].to_owned())
            })
            .collect();
        Self {
            line,
            prefix_end,
            lead_pipe,
            count,
            slots,
            tail,
            cells,
        }
    }

    fn prefix<'t>(&self, text: &'t str) -> &'t str {
        &text[self.line.start..self.prefix_end]
    }

    fn tail<'t>(&self, text: &'t str) -> &'t str {
        &text[self.tail.range()]
    }

    /// The line's text with `span` (inside it) replaced by `with`.
    fn splice(&self, text: &str, span: Span, with: &str) -> String {
        format!(
            "{}{with}{}",
            &text[self.line.start..span.start],
            &text[span.end..self.line.content_end]
        )
    }
}

/// A line of the result: an original line kept, or new text ending as original line `term`
/// does (a new line ends as the table does).
enum Out {
    Keep(usize),
    New {
        content: String,
        term: Option<usize>,
    },
}

/// What an op plans: the results to try in order (the first that reads back as intended
/// wins), the cells and alignments the table must read as afterwards, and the caret.
struct Plan {
    candidates: Vec<Vec<Out>>,
    cells: Vec<Vec<String>>,
    alignments: Vec<Alignment>,
    caret: TableCell,
}

/// A table as found in a note.
struct Grid {
    /// The table's lines: the header row, the delimiter row, the body rows.
    lines: Vec<RowLine>,
    cols: usize,
    alignments: Vec<Alignment>,
    /// The 1-based line of the header row.
    first: u32,
    /// The table's line ending, for new lines.
    ending: String,
}

fn parse(text: &str) -> Result<ParsedNote, FormatError> {
    let path =
        VaultPath::new("table.md").map_err(|e| FormatError::Unrepresentable(e.to_string()))?;
    Ok(ParsedNote::parse(path, text))
}

fn out_of_range(field: &str, n: usize, what: &str) -> FormatError {
    FormatError::InvalidTable(format!("{field}: {n} {what}"))
}

impl Grid {
    fn read(text: &str, table_line: u32) -> Result<Self, FormatError> {
        let note = parse(text)?;
        let no_table = || {
            FormatError::InvalidTable(format!("table_line: no table starts on line {table_line}"))
        };
        let block = note
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table && b.line == table_line)
            .ok_or_else(no_table)?;
        let table = block.table.as_ref().ok_or_else(no_table)?;
        let cols = table.alignments.len();
        let broken = || FormatError::Unrepresentable(format!("the table on line {table_line}"));
        let first = usize::try_from(block.line - 1).map_err(|_| broken())?;
        let n = table.rows.len() + 1;
        let all = note.lines();
        if cols == 0
            || block.last_line != block.line + u32::try_from(n - 1).map_err(|_| broken())?
        {
            return Err(broken());
        }
        let lines: Vec<RowLine> = all
            .get(first..first + n)
            .ok_or_else(broken)?
            .iter()
            .map(|&l| RowLine::read(text, l, cols))
            .collect();
        if lines[1].count != cols {
            return Err(broken());
        }
        // The parse is the authority: every cell must be where the pipes put it.
        for (r, row) in table.rows.iter().enumerate() {
            let line = &lines[if r == 0 { 0 } else { r + 1 }];
            if row.span.start != line.line.start || row.cells.len() != cols {
                return Err(broken());
            }
            for (c, cell) in row.cells.iter().enumerate() {
                let inside = cell.is_empty()
                    || line
                        .slots
                        .get(c)
                        .is_some_and(|s| s.start <= cell.start && cell.end <= s.end);
                if !inside || text[cell.range()] != line.cells[c] {
                    return Err(broken());
                }
            }
        }
        let ending = &text[lines[0].line.content_end..lines[0].line.end];
        Ok(Self {
            lines,
            cols,
            alignments: table.alignments.clone(),
            first: block.line,
            ending: if ending.is_empty() { "\n" } else { ending }.to_owned(),
        })
    }

    /// Rows, the header counted.
    fn rows(&self) -> usize {
        self.lines.len() - 1
    }

    /// The table line of row `r`.
    fn line_of(r: usize) -> usize {
        if r == 0 { 0 } else { r + 1 }
    }

    fn row(&self, r: usize) -> &RowLine {
        &self.lines[Self::line_of(r)]
    }

    fn cells(&self) -> Vec<Vec<String>> {
        (0..self.rows())
            .map(|r| self.row(r).cells.clone())
            .collect()
    }

    /// When every row is complete with outer pipes, every cell has a space on each side, and
    /// the pipes sit at the same display columns on every line: each column's text width (its
    /// slot's width less the two spaces).
    fn aligned_widths(&self, text: &str) -> Option<Vec<usize>> {
        let mut pipes_at: Option<Vec<usize>> = None;
        for row in &self.lines {
            if !row.lead_pipe || row.slots.len() < self.cols || row.tail.is_empty() {
                return None;
            }
            let spaced = row.slots.iter().all(|s| {
                let t = &text[s.range()];
                t.len() >= 2 && t.starts_with(' ') && t.ends_with(' ')
            });
            if !spaced {
                return None;
            }
            let at: Vec<usize> = std::iter::once(row.prefix_end)
                .chain(row.slots.iter().map(|s| s.end))
                .map(|p| width(&text[row.line.start..p]))
                .collect();
            match &pipes_at {
                Some(prev) if *prev != at => return None,
                Some(_) => {}
                None => pipes_at = Some(at),
            }
        }
        Some(
            self.lines[0]
                .slots
                .iter()
                .map(|s| width(&text[s.range()]) - 2)
                .collect(),
        )
    }

    fn check_row(&self, field: &str, r: usize, body: bool) -> Result<(), FormatError> {
        if r >= self.rows() {
            return Err(out_of_range(
                field,
                r,
                &format!("is out of range (the table has {} rows)", self.rows()),
            ));
        }
        if body && r == 0 {
            return Err(out_of_range(field, r, "is the header row"));
        }
        Ok(())
    }

    fn check_col(&self, field: &str, c: usize) -> Result<(), FormatError> {
        if c >= self.cols {
            return Err(out_of_range(
                field,
                c,
                &format!("is out of range (the table has {} columns)", self.cols),
            ));
        }
        Ok(())
    }

    fn keep_all(&self) -> Vec<Out> {
        (0..self.lines.len()).map(Out::Keep).collect()
    }

    /// Row `r` written whole with `cells`, padded to `widths` or with single spaces.
    fn rewrite_row(&self, text: &str, r: usize, cells: &[String], widths: Option<&[usize]>) -> Out {
        let line = self.row(r);
        Out::New {
            content: write_row(line.prefix(text), cells, widths, line.tail(text)),
            term: Some(Self::line_of(r)),
        }
    }

    /// Every line written in tidy form: `cells[r]` from row `rows[r]`'s line (its prefix and
    /// extra cells kept), or a new row after the last line when `None`.
    fn rewrite_all(
        &self,
        text: &str,
        cells: &[Vec<String>],
        alignments: &[Alignment],
        rows: &[Option<usize>],
    ) -> Vec<Out> {
        let widths: Vec<usize> = (0..alignments.len())
            .map(|c| {
                cells
                    .iter()
                    .filter_map(|row| row.get(c))
                    .map(|s| width(s))
                    .max()
                    .unwrap_or(0)
                    .max(MIN_WIDTH)
            })
            .collect();
        let last = &self.lines[self.lines.len() - 1];
        let write = |row: Option<usize>, cells: &[String]| {
            let line = row.map_or(last, |r| self.row(r));
            let tail = if row.is_some() { line.tail(text) } else { "" };
            Out::New {
                content: write_row(line.prefix(text), cells, Some(&widths), tail),
                term: row.map(Self::line_of),
            }
        };
        let delimiter = &self.lines[1];
        let mut outs = vec![
            write(rows[0], &cells[0]),
            Out::New {
                content: write_delimiter(
                    delimiter.prefix(text),
                    alignments,
                    &widths,
                    delimiter.tail(text),
                ),
                term: Some(1),
            },
        ];
        outs.extend(rows.iter().zip(cells).skip(1).map(|(&r, c)| write(r, c)));
        outs
    }

    fn same_rows(&self) -> Vec<Option<usize>> {
        (0..self.rows()).map(Some).collect()
    }

    #[allow(clippy::too_many_lines)] // one arm per op, each short; splitting scatters the semantics
    fn plan(&self, text: &str, op: &TableOp) -> Result<Plan, FormatError> {
        let mut cells = self.cells();
        let mut alignments = self.alignments.clone();
        let aligned = self.aligned_widths(text);
        let cell = |row, col| TableCell { row, col };
        let (candidates, caret) = match op {
            TableOp::SetCell {
                row,
                col,
                text: new,
            } => {
                let (r, c) = (*row, *col);
                self.check_row("row", r, false)?;
                self.check_col("col", c)?;
                let value = escape_cell(new);
                cells[r][c].clone_from(&value);
                let line = self.row(r);
                let whole = self.rewrite_row(text, r, &cells[r], aligned.as_deref());
                let mut candidates = Vec::new();
                if let Some(&s) = line.slots.get(c) {
                    // Only this cell's slot changes.
                    let content = if let Some(w) = &aligned {
                        line.splice(text, s, &slot(&value, w[c]))
                    } else {
                        // Unaligned: only the text changes; an empty cell's goes one space in.
                        let t = trimmed(text, s);
                        let t = if t.is_empty() {
                            let at = s.start + s.len().min(1);
                            Span::new(at, at)
                        } else {
                            t
                        };
                        line.splice(text, t, &value)
                    };
                    candidates.push(self.replace(Self::line_of(r), content));
                }
                let mut outs = self.keep_all();
                outs[Self::line_of(r)] = whole;
                candidates.push(outs);
                (candidates, cell(r, c))
            }
            TableOp::InsertRow { at } => {
                let at = *at;
                if at == 0 || at > self.rows() {
                    return Err(out_of_range(
                        "at",
                        at,
                        &format!("is not between 1 and {} (the row count)", self.rows()),
                    ));
                }
                let empty = vec![String::new(); self.cols];
                cells.insert(at, empty.clone());
                let above = &self.lines[at];
                let mut outs = self.keep_all();
                outs.insert(
                    at + 1,
                    Out::New {
                        content: write_row(above.prefix(text), &empty, aligned.as_deref(), ""),
                        term: None,
                    },
                );
                (vec![outs], cell(at, 0))
            }
            TableOp::DeleteRow { row } => {
                let r = *row;
                self.check_row("row", r, true)?;
                cells.remove(r);
                let mut outs = self.keep_all();
                outs.remove(Self::line_of(r));
                let caret = if r < cells.len() { r } else { r - 1 };
                (vec![outs], cell(caret, 0))
            }
            TableOp::MoveRow { from, to } => {
                let (f, t) = (*from, *to);
                self.check_row("from", f, true)?;
                self.check_row("to", t, true)?;
                let moved = cells.remove(f);
                cells.insert(t, moved);
                let mut order: Vec<usize> = (0..self.lines.len()).collect();
                let line = order.remove(Self::line_of(f));
                order.insert(Self::line_of(t), line);
                // Each line's bytes move as they are; the terminators stay in place.
                let outs = order
                    .iter()
                    .enumerate()
                    .map(|(pos, &from)| {
                        if pos == from {
                            Out::Keep(pos)
                        } else {
                            let l = self.lines[from].line;
                            Out::New {
                                content: text[l.start..l.content_end].to_owned(),
                                term: Some(pos),
                            }
                        }
                    })
                    .collect();
                (vec![outs], cell(t, 0))
            }
            TableOp::InsertColumn { at } => {
                let at = *at;
                if at > self.cols {
                    return Err(out_of_range(
                        "at",
                        at,
                        &format!("is not between 0 and {} (the column count)", self.cols),
                    ));
                }
                Self::check_growth("at", self.cols + 1)?;
                for row in &mut cells {
                    row.insert(at, String::new());
                }
                alignments.insert(at, Alignment::None);
                let outs = self.rewrite_all(text, &cells, &alignments, &self.same_rows());
                (vec![outs], cell(0, at))
            }
            TableOp::DeleteColumn { col } => {
                let c = *col;
                self.check_col("col", c)?;
                if self.cols == 1 {
                    return Err(out_of_range("col", c, "is the table's last column"));
                }
                for row in &mut cells {
                    row.remove(c);
                }
                alignments.remove(c);
                let outs = self.rewrite_all(text, &cells, &alignments, &self.same_rows());
                (vec![outs], cell(0, c.min(self.cols - 2)))
            }
            TableOp::MoveColumn { from, to } => {
                let (f, t) = (*from, *to);
                self.check_col("from", f)?;
                self.check_col("to", t)?;
                let outs = if f == t {
                    self.keep_all()
                } else {
                    for row in &mut cells {
                        let moved = row.remove(f);
                        row.insert(t, moved);
                    }
                    let moved = alignments.remove(f);
                    alignments.insert(t, moved);
                    self.rewrite_all(text, &cells, &alignments, &self.same_rows())
                };
                (vec![outs], cell(0, t))
            }
            TableOp::Align { col, alignment } => {
                let c = *col;
                self.check_col("col", c)?;
                alignments[c] = *alignment;
                let delimiter = &self.lines[1];
                let s = delimiter.slots[c];
                let token = trimmed(text, s);
                let new = dashes(*alignment, token.len());
                // A longer token takes its room from the spaces after it, one kept, so pipes
                // that line up stay lined up.
                let grow = new.len().saturating_sub(token.len());
                let after = s.end - token.end;
                let take = grow.min(after.saturating_sub(1));
                let content =
                    delimiter.splice(text, Span::new(token.start, token.end + take), &new);
                (vec![self.replace(1, content)], cell(0, c))
            }
            TableOp::Tidy => (
                vec![self.rewrite_all(text, &cells, &alignments, &self.same_rows())],
                cell(0, 0),
            ),
            TableOp::Fill {
                row,
                col,
                cells: pasted,
            } => {
                let (r0, c0) = (*row, *col);
                self.check_row("row", r0, false)?;
                self.check_col("col", c0)?;
                let w = pasted.iter().map(Vec::len).max().unwrap_or(0);
                if w == 0 {
                    return Err(FormatError::InvalidTable(
                        "cells: nothing to fill".to_owned(),
                    ));
                }
                let h = pasted.len();
                let cols = self.cols.max(c0 + w);
                Self::check_growth("cells", cols)?;
                let rows = self.rows().max(r0 + h);
                for row in &mut cells {
                    row.resize(cols, String::new());
                }
                cells.resize(rows, vec![String::new(); cols]);
                alignments.resize(cols, Alignment::None);
                for (i, line) in pasted.iter().enumerate() {
                    for (j, value) in line.iter().enumerate() {
                        cells[r0 + i][c0 + j] = escape_cell(value);
                    }
                }
                let sources: Vec<Option<usize>> =
                    (0..rows).map(|r| (r < self.rows()).then_some(r)).collect();
                let outs = if cols > self.cols {
                    self.rewrite_all(text, &cells, &alignments, &sources)
                } else {
                    let mut outs = self.keep_all();
                    for (i, line) in pasted.iter().enumerate() {
                        let r = r0 + i;
                        if r < self.rows() && !line.is_empty() {
                            outs[Self::line_of(r)] =
                                self.rewrite_row(text, r, &cells[r], aligned.as_deref());
                        }
                    }
                    let last = &self.lines[self.lines.len() - 1];
                    outs.extend(cells[self.rows()..].iter().map(|row| Out::New {
                        content: write_row(last.prefix(text), row, aligned.as_deref(), ""),
                        term: None,
                    }));
                    outs
                };
                (vec![outs], cell(r0 + h - 1, c0 + w - 1))
            }
        };
        Ok(Plan {
            candidates,
            cells,
            alignments,
            caret,
        })
    }

    fn check_growth(field: &str, cols: usize) -> Result<(), FormatError> {
        if cols > MAX_TABLE_SIZE {
            return Err(out_of_range(
                field,
                cols,
                &format!("columns are more than {MAX_TABLE_SIZE}"),
            ));
        }
        Ok(())
    }

    /// Every line kept but table line `i`, which becomes `content`.
    fn replace(&self, i: usize, content: String) -> Vec<Out> {
        let mut outs = self.keep_all();
        outs[i] = Out::New {
            content,
            term: Some(i),
        };
        outs
    }

    fn term<'t>(&self, text: &'t str, i: usize) -> &'t str {
        let l = self.lines[i].line;
        &text[l.content_end..l.end]
    }

    /// The replacement `outs` makes, when the result reads back as `cells` and `alignments`.
    fn finish(
        &self,
        text: &str,
        outs: &[Out],
        cells: &[Vec<String>],
        alignments: &[Alignment],
    ) -> Option<(Span, String)> {
        let n = self.lines.len();
        let mut new: Vec<String> = outs
            .iter()
            .map(|o| match o {
                Out::Keep(i) => {
                    let l = self.lines[*i].line;
                    text[l.start..l.end].to_owned()
                }
                Out::New { content, term } => {
                    let term = term.map_or(self.ending.as_str(), |i| self.term(text, i));
                    format!("{content}{term}")
                }
            })
            .collect();
        // A table ending the file without a line break still does; every other line has one.
        if self.term(text, n - 1).is_empty() {
            let last = new.len() - 1;
            for (i, l) in new.iter_mut().enumerate() {
                let content_len = l.trim_end_matches(['\r', '\n']).len();
                if i == last {
                    l.truncate(content_len);
                } else if content_len == l.len() {
                    l.push_str(&self.ending);
                }
            }
        }
        let old = |i: usize| {
            let l = self.lines[i].line;
            &text[l.start..l.end]
        };
        let m = new.len();
        let prefix = (0..n.min(m)).take_while(|&i| new[i] == old(i)).count();
        let suffix = (0..n.min(m) - prefix)
            .take_while(|&k| new[m - 1 - k] == old(n - 1 - k))
            .count();
        let start = if prefix < n {
            self.lines[prefix].line.start
        } else {
            self.lines[n - 1].line.end
        };
        let end = if n - suffix > prefix {
            self.lines[n - suffix - 1].line.end
        } else {
            start
        };
        let insert: String = new[prefix..m - suffix].concat();
        let result = format!("{}{insert}{}", &text[..start], &text[end..]);
        self.reads_back(&result, cells, alignments)
            .then(|| (Span::new(start, end), insert))
    }

    /// Whether `result` has the table on the same line with exactly `cells` and `alignments`.
    fn reads_back(&self, result: &str, cells: &[Vec<String>], alignments: &[Alignment]) -> bool {
        let Ok(note) = parse(result) else {
            return false;
        };
        let Some(table) = note
            .blocks
            .iter()
            .find(|b| b.kind == BlockKind::Table && b.line == self.first)
            .filter(|b| {
                u32::try_from(cells.len()).is_ok_and(|rows| b.last_line == self.first + rows)
            })
            .and_then(|b| b.table.as_ref())
        else {
            return false;
        };
        table.alignments == alignments
            && table.rows.len() == cells.len()
            && table.rows.iter().zip(cells).all(|(row, want)| {
                row.cells.len() == want.len()
                    && row
                        .cells
                        .iter()
                        .zip(want)
                        .all(|(c, w)| result[c.range()] == *w)
            })
    }
}

#[cfg(test)]
mod tests;
