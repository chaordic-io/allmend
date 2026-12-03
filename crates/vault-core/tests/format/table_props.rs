// SPDX-License-Identifier: AGPL-3.0-or-later
//! Property tests of the table ops (R-3.1.69): any sequence of ops keeps a valid table with the
//! cells a model of rows × columns says, writes only the lines it must, and `Tidy` round-trips.

use proptest::prelude::*;
use unicode_width::UnicodeWidthStr;

use vault_core::format::{
    Alignment, BlockKind, FormatError, ParsedNote, TableEdit, TableOp, edit_table,
};
use vault_core::paths::VaultPath;

/// Cell source texts a generated table is written with.
const SOURCE_CELLS: &[&str] = &[
    "a", "bb", "", "`c`", "\\|", "x\\|y", "日本", "🎉", "**b**", "ab cd", "[[N]]", "#t",
];

/// Texts an op writes, as the user means them.
const OP_TEXTS: &[&str] = &[
    "x",
    "",
    "a|b",
    "\\|",
    "`|`",
    "`a|b`",
    "日本語",
    "🎉🎉",
    "p\nq",
    "r\r\ns",
    "  pad  ",
    "x\\",
    "- li",
    "# h",
    "**b**",
    "> q",
    "1. n",
    "---",
    ":-:",
    "\t",
];

/// What the parse reads as the table on `line`: its alignments and cell texts.
fn read(text: &str, line: u32) -> Option<(Vec<Alignment>, Vec<Vec<String>>, u32)> {
    let note = ParsedNote::parse(VaultPath::new("p.md").unwrap(), text);
    let block = note
        .blocks
        .iter()
        .find(|b| b.kind == BlockKind::Table && b.line == line)?;
    let t = block.table.as_ref()?;
    let cells = t
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| text[c.range()].to_owned()).collect())
        .collect();
    Some((t.alignments.clone(), cells, block.last_line))
}

/// The cell text the ops write for `text` (R-3.1.69), written independently of the core.
fn escaped(text: &str) -> String {
    let flat: String = text
        .replace("\r\n", " ")
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let mut out = String::new();
    let mut prev = ' ';
    for c in flat.trim_matches([' ', '\t']).chars() {
        if c == '|' && prev != '\\' {
            out.push('\\');
        }
        out.push(c);
        prev = c;
    }
    out
}

#[derive(Debug, Clone)]
struct Table {
    text: String,
    /// The table's first line.
    line: u32,
    /// The byte range of the table's lines.
    start: usize,
    end: usize,
}

fn source_cell() -> impl Strategy<Value = String> {
    prop::sample::select(SOURCE_CELLS).prop_map(str::to_owned)
}

fn op_text() -> impl Strategy<Value = String> {
    prop::sample::select(OP_TEXTS).prop_map(str::to_owned)
}

/// A table of any shape and style, with text around it.
fn table() -> impl Strategy<Value = Table> {
    (
        1usize..5,
        prop::collection::vec(source_cell(), 4),
        prop::collection::vec(
            prop::sample::select(vec!["---", ":--", "--:", ":-:", "-"]),
            4,
        ),
        prop::collection::vec(prop::collection::vec(source_cell(), 0..6), 0..5),
        (
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        ),
        prop::sample::select(vec!["", "# H\n\n", "para\n", "- [ ] task\n"]),
        prop::sample::select(vec!["", "\n\nafter\n", "\n> quote\n"]),
    )
        .prop_map(
            |(cols, header, delims, body, (outer, pad, crlf, last_nl, quote), before, after)| {
                let eol = if crlf { "\r\n" } else { "\n" };
                // Without outer pipes one column is a setext heading, and after a paragraph the
                // header row is its text: those are no tables.
                let outer = outer || cols == 1 || before == "para\n";
                // A task's description is indented under it.
                let indent = if before.starts_with("- ") { "  " } else { "" };
                let prefix = format!("{indent}{}", if quote { "> " } else { "" });
                let mut rows: Vec<Vec<String>> = vec![header[..cols].to_vec()];
                rows.extend(body);
                let widths: Vec<usize> = (0..cols)
                    .map(|c| {
                        rows.iter()
                            .filter_map(|r| r.get(c))
                            .map(|s| s.width())
                            .max()
                            .unwrap_or(0)
                            .max(3)
                    })
                    .collect();
                let write = |cells: &[String]| {
                    let cells: Vec<String> = cells
                        .iter()
                        .enumerate()
                        .map(|(c, s)| {
                            let w = if pad {
                                widths.get(c).copied().unwrap_or(0)
                            } else {
                                0
                            };
                            format!("{s}{}", " ".repeat(w.saturating_sub(s.width())))
                        })
                        .collect();
                    if outer {
                        format!("{prefix}| {} |", cells.join(" | "))
                    } else {
                        format!("{prefix}{}", cells.join(" | "))
                    }
                };
                let delim: Vec<String> = (0..cols)
                    .map(|c| {
                        // `- | --` is a list item.
                        let d = if !outer && c == 0 && delims[c] == "-" {
                            "--"
                        } else {
                            delims[c]
                        };
                        if pad && d.len() < widths[c] {
                            format!("{}{}", d, "-".repeat(widths[c] - d.len()))
                        } else {
                            d.to_owned()
                        }
                    })
                    .collect();
                let mut lines = vec![write(&rows[0]), write(&delim)];
                lines.extend(rows[1..].iter().map(|r| write(r)));
                let before = before.replace('\n', eol);
                let mut text = before.clone();
                let start = text.len();
                text.push_str(&lines.join(eol));
                let last_nl = last_nl || !after.is_empty();
                if last_nl {
                    text.push_str(eol);
                }
                let end = text.len();
                text.push_str(&after.replace('\n', eol));
                let line = u32::try_from(before.matches(eol).count() + 1).unwrap();
                Table {
                    text,
                    line,
                    start,
                    end,
                }
            },
        )
}

fn op() -> impl Strategy<Value = TableOp> {
    let i = || 0usize..7;
    let alignment = prop::sample::select(vec![
        Alignment::None,
        Alignment::Left,
        Alignment::Center,
        Alignment::Right,
    ]);
    prop_oneof![
        6 => (i(), i(), op_text()).prop_map(|(row, col, text)| TableOp::SetCell { row, col, text }),
        2 => i().prop_map(|at| TableOp::InsertRow { at }),
        2 => i().prop_map(|row| TableOp::DeleteRow { row }),
        2 => (i(), i()).prop_map(|(from, to)| TableOp::MoveRow { from, to }),
        1 => i().prop_map(|at| TableOp::InsertColumn { at }),
        1 => i().prop_map(|col| TableOp::DeleteColumn { col }),
        1 => (i(), i()).prop_map(|(from, to)| TableOp::MoveColumn { from, to }),
        1 => (i(), alignment).prop_map(|(col, alignment)| TableOp::Align { col, alignment }),
        1 => Just(TableOp::Tidy),
        1 => (0usize..4, 0usize..4, prop::collection::vec(prop::collection::vec(op_text(), 0..3), 0..3))
            .prop_map(|(row, col, cells)| TableOp::Fill { row, col, cells }),
    ]
}

/// The model's answer to `op`: `false` when the op must be refused.
fn model_apply(op: &TableOp, al: &mut Vec<Alignment>, cells: &mut Vec<Vec<String>>) -> bool {
    let (rows, cols) = (cells.len(), al.len());
    match op {
        TableOp::SetCell { row, col, text } => {
            if *row >= rows || *col >= cols {
                return false;
            }
            cells[*row][*col] = escaped(text);
        }
        TableOp::InsertRow { at } => {
            if *at == 0 || *at > rows {
                return false;
            }
            cells.insert(*at, vec![String::new(); cols]);
        }
        TableOp::DeleteRow { row } => {
            if *row == 0 || *row >= rows {
                return false;
            }
            cells.remove(*row);
        }
        TableOp::MoveRow { from, to } => {
            if *from == 0 || *to == 0 || *from >= rows || *to >= rows {
                return false;
            }
            let r = cells.remove(*from);
            cells.insert(*to, r);
        }
        TableOp::InsertColumn { at } => {
            if *at > cols {
                return false;
            }
            al.insert(*at, Alignment::None);
            for r in cells.iter_mut() {
                r.insert(*at, String::new());
            }
        }
        TableOp::DeleteColumn { col } => {
            if *col >= cols || cols == 1 {
                return false;
            }
            al.remove(*col);
            for r in cells.iter_mut() {
                r.remove(*col);
            }
        }
        TableOp::MoveColumn { from, to } => {
            if *from >= cols || *to >= cols {
                return false;
            }
            let a = al.remove(*from);
            al.insert(*to, a);
            for r in cells.iter_mut() {
                let c = r.remove(*from);
                r.insert(*to, c);
            }
        }
        TableOp::Align { col, alignment } => {
            if *col >= cols {
                return false;
            }
            al[*col] = *alignment;
        }
        TableOp::Tidy => {}
        TableOp::Fill {
            row,
            col,
            cells: pasted,
        } => {
            let w = pasted.iter().map(Vec::len).max().unwrap_or(0);
            if *row >= rows || *col >= cols || w == 0 {
                return false;
            }
            let new_cols = cols.max(col + w);
            al.resize(new_cols, Alignment::None);
            for r in cells.iter_mut() {
                r.resize(new_cols, String::new());
            }
            cells.resize(rows.max(row + pasted.len()), vec![String::new(); new_cols]);
            for (i, r) in pasted.iter().enumerate() {
                for (j, c) in r.iter().enumerate() {
                    cells[row + i][col + j] = escaped(c);
                }
            }
        }
    }
    true
}

/// How many lines of `text` the span touches.
fn lines_in(text: &str, e: &TableEdit) -> usize {
    let s = &text[e.span.range()];
    let breaks = s.matches('\n').count() + s.matches('\r').count() - s.matches("\r\n").count();
    breaks + usize::from(!s.is_empty() && !s.ends_with(['\n', '\r']))
}

/// Whether `at` starts a line.
fn line_start(text: &str, at: usize) -> bool {
    at == 0 || matches!(text.as_bytes()[at - 1], b'\n' | b'\r')
}

proptest! {
    // About one generated table in ten is no table (an empty body row ends it early, or a row
    // reads as another block); those are skipped.
    #![proptest_config(ProptestConfig { cases: 256, max_global_rejects: 100_000, ..ProptestConfig::default() })]

    /// R-3.1.69, R-3.1.25: after any sequence of ops the parse has the table on the same line,
    /// with the model's columns and cells; every op replaces whole lines of the table only, and
    /// the cell and row ops only the lines they name.
    #[test]
    fn r_3_1_69_table_ops_keep_a_valid_table(t in table(), ops in prop::collection::vec(op(), 1..30)) {
        let Some((mut al, mut cells, _)) = read(&t.text, t.line) else {
            return Err(TestCaseError::reject("not a table"));
        };
        let (mut text, mut end) = (t.text.clone(), t.end);
        let after = t.text[t.end..].to_owned();
        let before = t.text[..t.start].to_owned();
        for op in &ops {
            let valid = model_apply(op, &mut al, &mut cells);
            let result = edit_table(&text, t.line, op);
            let e = match result {
                Ok(e) => e,
                Err(FormatError::InvalidTable(m)) => {
                    prop_assert!(!valid, "{:?} refused: {} on {:?}", op, m, text);
                    continue;
                }
                Err(other) => {
                    prop_assert!(false, "{:?} failed: {} on {:?}", op, other, text);
                    unreachable!()
                }
            };
            prop_assert!(valid, "{:?} not refused on {:?}", op, text);
            // Whole lines of the table, nothing outside it.
            prop_assert!(e.span.start >= t.start && e.span.end <= end, "{:?} {:?}", op, e);
            let at_line = |at: usize| at == text.len() || line_start(&text, at);
            prop_assert!(at_line(e.span.start) && at_line(e.span.end), "{:?} {:?}", op, e);
            let touched = lines_in(&text, &e);
            let limit = match op {
                TableOp::SetCell { .. } | TableOp::InsertRow { .. } | TableOp::Align { .. } => 1,
                TableOp::DeleteRow { .. } => 2,
                TableOp::MoveRow { from, to } => from.abs_diff(*to) + 1,
                _ => usize::MAX,
            };
            prop_assert!(touched <= limit, "{:?} touched {} lines: {:?}", op, touched, e);
            let next = format!("{}{}{}", &text[..e.span.start], e.insert, &text[e.span.end..]);
            end = end + e.insert.len() - e.span.len();
            prop_assert_eq!(&next[..t.start], before.as_str());
            prop_assert_eq!(&next[end..], after.as_str());
            let Some((got_al, got, last)) = read(&next, t.line) else {
                prop_assert!(false, "{:?}: no table on line {} in {:?}", op, t.line, next);
                unreachable!()
            };
            prop_assert_eq!(&got_al, &al, "{:?} on {:?}", op, text);
            prop_assert_eq!(&got, &cells, "{:?} on {:?} gave {:?}", op, text, next);
            prop_assert_eq!(last, t.line + u32::try_from(cells.len()).unwrap());
            text = next;
        }
    }

    /// R-3.1.69: `Tidy` keeps every cell, and tidying twice is tidying once.
    #[test]
    fn r_3_1_69_tidy_round_trips(t in table()) {
        let Some((al, cells, _)) = read(&t.text, t.line) else {
            return Err(TestCaseError::reject("not a table"));
        };
        let e = edit_table(&t.text, t.line, &TableOp::Tidy).unwrap();
        let tidy = format!("{}{}{}", &t.text[..e.span.start], e.insert, &t.text[e.span.end..]);
        let (got_al, got, _) = read(&tidy, t.line).unwrap();
        prop_assert_eq!(got_al, al);
        prop_assert_eq!(got, cells);
        let again = edit_table(&tidy, t.line, &TableOp::Tidy).unwrap();
        prop_assert_eq!((again.span.len(), again.insert.as_str()), (0, ""));
    }
}
