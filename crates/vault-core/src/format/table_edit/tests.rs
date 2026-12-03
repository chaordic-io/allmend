// SPDX-License-Identifier: AGPL-3.0-or-later
//! Golden and unit tests of the table ops (R-3.1.69).

#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report

use super::*;

/// The text after `op` on the table at `line`, checking that the edit is one replacement of whole
/// lines.
fn apply(text: &str, line: u32, op: &TableOp) -> String {
    let e = edit_table(text, line, op).unwrap();
    let starts_line = |at: usize| at == 0 || matches!(text.as_bytes()[at - 1], b'\n' | b'\r');
    assert!(starts_line(e.span.start), "{e:?}");
    assert!(e.span.end == text.len() || starts_line(e.span.end), "{e:?}");
    format!(
        "{}{}{}",
        &text[..e.span.start],
        e.insert,
        &text[e.span.end..]
    )
}

fn set(row: usize, col: usize, text: &str) -> TableOp {
    TableOp::SetCell {
        row,
        col,
        text: text.to_owned(),
    }
}

/// The table at `line`'s cell texts.
fn cells_at(text: &str, line: u32) -> Vec<Vec<String>> {
    let note = parse(text).unwrap();
    let block = note
        .blocks
        .iter()
        .find(|b| b.kind == BlockKind::Table && b.line == line)
        .unwrap_or_else(|| panic!("no table on line {line} in {text:?}"));
    block
        .table
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| text[c.range()].to_owned()).collect())
        .collect()
}

fn invalid(text: &str, line: u32, op: &TableOp) -> String {
    match edit_table(text, line, op) {
        Err(FormatError::InvalidTable(m)) => m,
        other => panic!("{op:?} on {text:?}: {other:?}"),
    }
}

#[test]
fn r_3_1_69_an_unaligned_table_keeps_its_style() {
    // R-3.1.69: an agent's `|a|b|` stays as written; only the cell's text changes.
    let src = "Intro\n\n|a|b|\n|-|-|\n|c|d|\n\nAfter\n";
    let e = edit_table(src, 3, &set(1, 0, "x")).unwrap();
    assert_eq!(&src[e.span.range()], "|c|d|\n");
    assert_eq!(e.caret, TableCell { row: 1, col: 0 });
    assert_eq!(
        apply(src, 3, &set(1, 0, "x")),
        "Intro\n\n|a|b|\n|-|-|\n|x|d|\n\nAfter\n"
    );
    assert_eq!(
        apply(src, 3, &set(0, 1, "")),
        "Intro\n\n|a||\n|-|-|\n|c|d|\n\nAfter\n"
    );
    // An empty cell gets its text one space in, where the parse puts it.
    assert_eq!(
        apply("| a |  |\n|-|-|\n", 1, &set(0, 1, "b")),
        "| a | b |\n|-|-|\n"
    );
    assert_eq!(apply("|a||\n|-|-|\n", 1, &set(0, 1, "b")), "|a|b|\n|-|-|\n");
    // A row it writes whole gets single spaces.
    assert_eq!(
        apply(src, 3, &TableOp::InsertRow { at: 2 }),
        "Intro\n\n|a|b|\n|-|-|\n|c|d|\n|  |  |\n\nAfter\n"
    );
}

#[test]
fn r_3_1_69_an_aligned_table_stays_aligned_when_a_cell_fits() {
    // R-3.1.69 (§Q2 (a), assumed 2026-12-02, not confirmed)
    let src = "| a     | b   |\n| ----- | --- |\n| c     | d   |\n";
    assert_eq!(
        apply(src, 1, &set(1, 0, "xy")),
        "| a     | b   |\n| ----- | --- |\n| xy    | d   |\n"
    );
    // The widest cell shrinking keeps the column's width.
    assert_eq!(
        apply("| abc |\n| --- |\n| d   |\n", 1, &set(0, 0, "x")),
        "| x   |\n| --- |\n| d   |\n"
    );
    // Wider than the column: one space each side, the other rows untouched.
    assert_eq!(
        apply(src, 1, &set(1, 1, "wide text")),
        "| a     | b   |\n| ----- | --- |\n| c     | wide text |\n"
    );
    // A new row is padded to the columns.
    assert_eq!(
        apply(src, 1, &TableOp::InsertRow { at: 1 }),
        "| a     | b   |\n| ----- | --- |\n|       |     |\n| c     | d   |\n"
    );
    // Display width: CJK and emoji are two columns wide.
    let src = "| 日本 | b   |\n| ---- | --- |\n";
    assert_eq!(
        apply(src, 1, &TableOp::InsertRow { at: 1 }),
        "| 日本 | b   |\n| ---- | --- |\n|      |     |\n"
    );
    assert_eq!(
        apply(src, 1, &set(0, 1, "😀")),
        "| 日本 | 😀  |\n| ---- | --- |\n"
    );
}

#[test]
fn r_3_1_69_cell_text_is_escaped_and_kept_on_one_line() {
    // R-3.1.69: a bare `|` is written `\|`, an escaped one kept; line breaks become spaces;
    // white space at both ends is dropped.
    let src = "| a | b |\n|---|---|\n";
    assert_eq!(
        apply(src, 1, &set(0, 0, "x|y")),
        "| x\\|y | b |\n|---|---|\n"
    );
    assert_eq!(
        apply(src, 1, &set(0, 0, "x\\|y")),
        "| x\\|y | b |\n|---|---|\n"
    );
    assert_eq!(
        apply(src, 1, &set(0, 0, " p\r\nq\nr\rs\t")),
        "| p q r s | b |\n|---|---|\n"
    );
    assert_eq!(
        apply(src, 1, &set(0, 0, "`|`")),
        "| `\\|` | b |\n|---|---|\n"
    );
    assert_eq!(
        cells_at(&apply(src, 1, &set(0, 0, "`|`")), 1),
        [["`\\|`", "b"]]
    );
    // A trailing backslash would escape the pipe after it in place: the row is written whole.
    assert_eq!(
        apply("|a|b|\n|-|-|\n", 1, &set(0, 0, "x\\")),
        "| x\\ | b |\n|-|-|\n"
    );
}

#[test]
fn r_3_1_69_rows_without_outer_pipes() {
    // R-3.1.69: the cell's text changes in place; a row the parse would no longer read as one
    // (a list marker at its start) is written whole, with outer pipes.
    let src = "a | b\n--|--\nc | d\n";
    assert_eq!(apply(src, 1, &set(1, 0, "x")), "a | b\n--|--\nx | d\n");
    assert_eq!(apply(src, 1, &set(1, 1, "y")), "a | b\n--|--\nc | y\n");
    assert_eq!(
        apply(src, 1, &set(1, 0, "- x")),
        "a | b\n--|--\n| - x | d |\n"
    );
    assert_eq!(
        cells_at(&apply(src, 1, &set(0, 0, "# h")), 1)[0],
        ["# h", "b"]
    );
    assert_eq!(
        apply(src, 1, &TableOp::Tidy),
        "| a   | b   |\n| --- | --- |\n| c   | d   |\n"
    );
}

#[test]
fn r_3_1_69_ragged_rows() {
    // R-3.1.69: a cell the row lacks is set by writing the row whole; Tidy completes every row.
    let src = "| a | b | c |\n|---|---|---|\n| d |\n| e | f |\n";
    assert_eq!(
        apply(src, 1, &set(1, 2, "z")),
        "| a | b | c |\n|---|---|---|\n| d |  | z |\n| e | f |\n"
    );
    // A cell the row has changes in place.
    assert_eq!(
        apply(src, 1, &set(2, 0, "z")),
        "| a | b | c |\n|---|---|---|\n| d |\n| z | f |\n"
    );
    assert_eq!(
        apply(src, 1, &TableOp::Tidy),
        "| a   | b   | c   |\n| --- | --- | --- |\n| d   |     |     |\n| e   | f   |     |\n"
    );
}

#[test]
fn r_3_1_69_extra_cells_survive_every_op() {
    // R-3.1.69: cells past the last column are kept as they are; a column op writes after the
    // last read cell only.
    let src = "| a | b |\n|---|---|\n| c | d | extra | more |\n";
    let tail = "| extra | more |";
    for op in [
        TableOp::InsertColumn { at: 2 },
        TableOp::InsertColumn { at: 0 },
        TableOp::DeleteColumn { col: 0 },
        TableOp::MoveColumn { from: 0, to: 1 },
        TableOp::Tidy,
        set(1, 1, "z"),
        TableOp::Fill {
            row: 1,
            col: 1,
            cells: vec![vec!["p".into(), "q".into()]],
        },
    ] {
        let out = apply(src, 1, &op);
        assert!(out.lines().nth(2).unwrap().ends_with(tail), "{op:?}: {out}");
    }
    assert_eq!(
        apply(src, 1, &TableOp::InsertColumn { at: 2 }),
        "| a   | b   |     |\n| --- | --- | --- |\n| c   | d   |     | extra | more |\n"
    );
    assert_eq!(
        cells_at(&apply(src, 1, &TableOp::DeleteColumn { col: 1 }), 1),
        [["a"], ["c"]]
    );
}

#[test]
fn r_3_1_69_a_table_in_a_quote_keeps_its_markers() {
    // R-3.1.69: the parse reports a table in a block quote, and every op keeps each line's `> `.
    let src = "> | q | r |\n> |---|---|\n> | s | t |\n";
    assert_eq!(cells_at(src, 1), [["q", "r"], ["s", "t"]]);
    assert_eq!(
        apply(src, 1, &TableOp::InsertRow { at: 2 }),
        "> | q | r |\n> |---|---|\n> | s | t |\n> |  |  |\n"
    );
    assert_eq!(
        apply(src, 1, &set(1, 1, "x")),
        "> | q | r |\n> |---|---|\n> | s | x |\n"
    );
    assert_eq!(
        apply(src, 1, &TableOp::Tidy),
        "> | q   | r   |\n> | --- | --- |\n> | s   | t   |\n"
    );
    // And a table in a task's description keeps its indentation.
    let src = "- [ ] task\n  | a |\n  |---|\n";
    assert_eq!(
        apply(src, 2, &TableOp::InsertRow { at: 1 }),
        "- [ ] task\n  | a |\n  |---|\n  |  |\n"
    );
}

#[test]
fn r_3_1_69_line_endings_are_kept() {
    // R-3.1.4, R-3.1.69: CRLF lines stay CRLF; a new line ends as the table does.
    let src = "| a | b |\r\n|---|---|\r\n| c | d |\r\n";
    assert_eq!(
        apply(src, 1, &TableOp::InsertRow { at: 2 }),
        "| a | b |\r\n|---|---|\r\n| c | d |\r\n|  |  |\r\n"
    );
    assert_eq!(
        apply(src, 1, &TableOp::Tidy),
        "| a   | b   |\r\n| --- | --- |\r\n| c   | d   |\r\n"
    );
    // A table ending the file without a line break: a row appended goes after a new one.
    let src = "| a |\n|---|\n| c |";
    assert_eq!(
        apply(src, 1, &TableOp::InsertRow { at: 2 }),
        "| a |\n|---|\n| c |\n|  |"
    );
    assert_eq!(
        apply(src, 1, &TableOp::DeleteRow { row: 1 }),
        "| a |\n|---|"
    );
    assert_eq!(apply(src, 1, &set(1, 0, "x")), "| a |\n|---|\n| x |");
    let src = "| a |\n|---|\n| b |\n| c |";
    assert_eq!(
        apply(src, 1, &TableOp::MoveRow { from: 2, to: 1 }),
        "| a |\n|---|\n| c |\n| b |"
    );
    // Mixed endings: each line keeps its own.
    let src = "| a |\r\n|---|\n| b |\r\n| c |\n";
    assert_eq!(
        apply(src, 1, &TableOp::MoveRow { from: 1, to: 2 }),
        "| a |\r\n|---|\n| c |\r\n| b |\n"
    );
}

#[test]
fn r_3_1_69_row_ops_touch_only_their_lines() {
    // R-3.1.69, R-3.1.25
    let src = "| h |\n|---|\n| 1 |\n| 2 |\n| 3 |\n";
    let e = edit_table(src, 1, &TableOp::InsertRow { at: 2 }).unwrap();
    assert_eq!((e.span, e.insert.as_str()), (Span::new(18, 18), "|  |\n"));
    assert_eq!(e.caret, TableCell { row: 2, col: 0 });
    let e = edit_table(src, 1, &TableOp::DeleteRow { row: 2 }).unwrap();
    assert_eq!((&src[e.span.range()], e.insert.as_str()), ("| 2 |\n", ""));
    assert_eq!(e.caret, TableCell { row: 2, col: 0 });
    let e = edit_table(src, 1, &TableOp::DeleteRow { row: 3 }).unwrap();
    assert_eq!(e.caret, TableCell { row: 2, col: 0 });
    let e = edit_table(src, 1, &TableOp::MoveRow { from: 3, to: 1 }).unwrap();
    assert_eq!(&src[e.span.range()], "| 1 |\n| 2 |\n| 3 |\n");
    assert_eq!(e.insert, "| 3 |\n| 1 |\n| 2 |\n");
    assert_eq!(e.caret, TableCell { row: 1, col: 0 });
    let e = edit_table(src, 1, &TableOp::MoveRow { from: 1, to: 2 }).unwrap();
    assert_eq!(&src[e.span.range()], "| 1 |\n| 2 |\n");
    // Deleting the last body row leaves a header-only table.
    let src = "| h |\n|---|\n| 1 |\n";
    assert_eq!(
        apply(src, 1, &TableOp::DeleteRow { row: 1 }),
        "| h |\n|---|\n"
    );
    assert_eq!(cells_at("| h |\n|---|\n", 1), [["h"]]);
}

#[test]
fn r_3_1_69_column_ops_and_carets() {
    // R-3.1.69: column ops rewrite every line, padded (§Q2 (a), assumed 2026-12-02, not
    // confirmed), alignments moving with their columns.
    let src = "|a|bb|\n|:-|-:|\n|ccc|d|\n";
    let e = edit_table(src, 1, &TableOp::MoveColumn { from: 1, to: 0 }).unwrap();
    assert_eq!(e.insert, "| bb  | a   |\n| --: | :-- |\n| d   | ccc |\n");
    assert_eq!(e.caret, TableCell { row: 0, col: 0 });
    let e = edit_table(src, 1, &TableOp::InsertColumn { at: 1 }).unwrap();
    assert_eq!(
        e.insert,
        "| a   |     | bb  |\n| :-- | --- | --: |\n| ccc |     | d   |\n"
    );
    assert_eq!(e.caret, TableCell { row: 0, col: 1 });
    let e = edit_table(src, 1, &TableOp::DeleteColumn { col: 1 }).unwrap();
    assert_eq!(e.insert, "| a   |\n| :-- |\n| ccc |\n");
    assert_eq!(e.caret, TableCell { row: 0, col: 0 });
    let e = edit_table(src, 1, &TableOp::DeleteColumn { col: 0 }).unwrap();
    assert_eq!(e.caret, TableCell { row: 0, col: 0 });
    // Moving a column onto itself changes nothing.
    let e = edit_table(src, 1, &TableOp::MoveColumn { from: 1, to: 1 }).unwrap();
    assert_eq!((e.span.len(), e.insert.as_str()), (0, ""));
}

#[test]
fn r_3_1_69_tidy_aligns_and_is_idempotent() {
    // R-3.1.69
    let src = "|a|bb|\n|:-|-:|\n|ccc|d|\n|日本語|\n";
    let tidy = apply(src, 1, &TableOp::Tidy);
    assert_eq!(
        tidy,
        "| a      | bb  |\n| :----- | --: |\n| ccc    | d   |\n| 日本語 |     |\n"
    );
    let e = edit_table(&tidy, 1, &TableOp::Tidy).unwrap();
    assert_eq!((e.span.len(), e.insert.as_str()), (0, ""));
    assert_eq!(e.caret, TableCell { row: 0, col: 0 });
    let center = apply("|a|\n|:-:|\n", 1, &TableOp::Tidy);
    assert_eq!(center, "| a   |\n| :-: |\n");
}

#[test]
fn r_3_1_69_align_rewrites_only_the_delimiter_cell() {
    // R-3.1.69: the dash run keeps its length when it has three or more; aligned stays aligned.
    let src = "| a   | b   |\n| --- | --- |\n";
    let e = edit_table(
        src,
        1,
        &TableOp::Align {
            col: 1,
            alignment: Alignment::Center,
        },
    )
    .unwrap();
    assert_eq!(&src[e.span.range()], "| --- | --- |\n");
    assert_eq!(e.insert, "| --- | :-: |\n");
    assert_eq!(e.caret, TableCell { row: 0, col: 1 });
    let right = |col| TableOp::Align {
        col,
        alignment: Alignment::Right,
    };
    assert_eq!(
        apply("| a     |\n| :---- |\n", 1, &right(0)),
        "| a     |\n| ----: |\n"
    );
    assert_eq!(apply("|a|\n|-|\n", 1, &right(0)), "|a|\n|--:|\n");
    assert_eq!(
        apply("| a   |\n| -   |\n", 1, &right(0)),
        "| a   |\n| --: |\n"
    );
    assert_eq!(
        apply(
            "|a|\n|:-:|\n",
            1,
            &TableOp::Align {
                col: 0,
                alignment: Alignment::None
            }
        ),
        "|a|\n|---|\n"
    );
}

#[test]
fn r_3_1_69_fill_overwrites_and_grows() {
    // R-3.1.69: a paste fills from the cell rightward and downward, adding rows and columns.
    let src = "| a | b |\n|---|---|\n| c | d |\n";
    let fill = |row, col, cells: &[&[&str]]| TableOp::Fill {
        row,
        col,
        cells: cells
            .iter()
            .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
            .collect(),
    };
    // Within the table: the rows filled are written whole; new rows are appended.
    let e = edit_table(src, 1, &fill(1, 1, &[&["x"], &["y|z"]])).unwrap();
    assert_eq!(&src[e.span.range()], "| c | d |\n");
    assert_eq!(e.insert, "| c | x |\n|  | y\\|z |\n");
    assert_eq!(e.caret, TableCell { row: 2, col: 1 });
    // Growing columns rewrites every line, padded.
    let e = edit_table(src, 1, &fill(0, 1, &[&["p", "q", "r"], &[], &["s"]])).unwrap();
    assert_eq!(
        e.insert,
        "| a   | p   | q   | r   |\n| --- | --- | --- | --- |\n| c   | d   |     |     |\n|     | s   |     |     |\n"
    );
    assert_eq!(e.caret, TableCell { row: 2, col: 3 });
    assert_eq!(
        invalid(src, 1, &fill(0, 0, &[&[]])),
        "cells: nothing to fill"
    );
}

#[test]
fn r_3_1_69_refusals_name_the_field() {
    // R-3.1.69: never guessed (§Q3: the header row cannot be deleted, assumed 2026-12-02, not
    // confirmed).
    let src = "Text\n\n| a | b |\n|---|---|\n| c | d |\n";
    assert!(invalid(src, 1, &TableOp::Tidy).starts_with("table_line"));
    assert!(invalid(src, 4, &TableOp::Tidy).starts_with("table_line"));
    assert!(invalid(src, 3, &set(2, 0, "x")).starts_with("row: 2"));
    assert!(invalid(src, 3, &set(0, 2, "x")).starts_with("col: 2"));
    assert!(invalid(src, 3, &TableOp::InsertRow { at: 0 }).starts_with("at: 0"));
    assert!(invalid(src, 3, &TableOp::InsertRow { at: 3 }).starts_with("at: 3"));
    assert_eq!(
        invalid(src, 3, &TableOp::DeleteRow { row: 0 }),
        "row: 0 is the header row"
    );
    assert!(invalid(src, 3, &TableOp::DeleteRow { row: 2 }).starts_with("row: 2"));
    assert!(invalid(src, 3, &TableOp::MoveRow { from: 0, to: 1 }).starts_with("from: 0"));
    assert!(invalid(src, 3, &TableOp::MoveRow { from: 1, to: 0 }).starts_with("to: 0"));
    assert!(invalid(src, 3, &TableOp::InsertColumn { at: 3 }).starts_with("at: 3"));
    assert!(invalid(src, 3, &TableOp::DeleteColumn { col: 2 }).starts_with("col: 2"));
    assert!(invalid(src, 3, &TableOp::MoveColumn { from: 0, to: 2 }).starts_with("to: 2"));
    assert!(
        invalid(
            src,
            3,
            &TableOp::Align {
                col: 5,
                alignment: Alignment::Left
            }
        )
        .starts_with("col: 5")
    );
    assert!(
        invalid(
            src,
            3,
            &TableOp::Fill {
                row: 3,
                col: 0,
                cells: vec![vec!["x".into()]]
            }
        )
        .starts_with("row: 3")
    );
    assert_eq!(
        invalid("| a |\n|---|\n", 1, &TableOp::DeleteColumn { col: 0 }),
        "col: 0 is the table's last column"
    );
    // A table on a list item's marker line is no table for the parse, so none for the ops.
    assert!(invalid("- [ ] w | v\n  -|-\n", 1, &TableOp::Tidy).starts_with("table_line"));
    // Too many columns.
    let wide = new_table(MAX_TABLE_SIZE, 1).unwrap();
    assert!(invalid(&wide, 1, &TableOp::InsertColumn { at: 0 }).starts_with("at: 1001"));
}

#[test]
fn r_3_1_69_new_table_shape() {
    // R-3.1.69: the header, the delimiter, rows - 1 empty body rows, padded to three, no final
    // line break.
    assert_eq!(
        new_table(2, 3).unwrap(),
        "|     |     |\n| --- | --- |\n|     |     |\n|     |     |"
    );
    assert_eq!(new_table(1, 1).unwrap(), "|     |\n| --- |");
    let t = new_table(3, 4).unwrap();
    assert_eq!(
        cells_at(&format!("{t}\n"), 1),
        vec![vec![String::new(); 3]; 4]
    );
    for (c, r) in [
        (0, 1),
        (1, 0),
        (MAX_TABLE_SIZE + 1, 1),
        (1, MAX_TABLE_SIZE + 1),
    ] {
        assert!(
            matches!(new_table(c, r), Err(FormatError::InvalidTable(_))),
            "{c} {r}"
        );
    }
    assert!(new_table(MAX_TABLE_SIZE, 2).is_ok());
}

#[test]
fn r_3_1_69_table_op_json() {
    // R-3.1.69: the shapes the app sends and receives.
    let op: TableOp =
        serde_json::from_str(r#"{"kind":"set_cell","row":1,"col":0,"text":"x"}"#).unwrap();
    assert_eq!(op, set(1, 0, "x"));
    let op: TableOp =
        serde_json::from_str(r#"{"kind":"align","col":2,"alignment":"center"}"#).unwrap();
    assert_eq!(
        op,
        TableOp::Align {
            col: 2,
            alignment: Alignment::Center
        }
    );
    let op: TableOp = serde_json::from_str(r#"{"kind":"tidy"}"#).unwrap();
    assert_eq!(op, TableOp::Tidy);
    let op: TableOp =
        serde_json::from_str(r#"{"kind":"fill","row":0,"col":0,"cells":[["a","b"]]}"#).unwrap();
    assert!(matches!(op, TableOp::Fill { .. }));
    for kind in [
        r#"{"kind":"insert_row","at":1}"#,
        r#"{"kind":"delete_row","row":1}"#,
        r#"{"kind":"move_row","from":1,"to":2}"#,
        r#"{"kind":"insert_column","at":0}"#,
        r#"{"kind":"delete_column","col":0}"#,
        r#"{"kind":"move_column","from":0,"to":1}"#,
    ] {
        let op: TableOp = serde_json::from_str(kind).unwrap();
        assert_eq!(serde_json::to_string(&op).unwrap(), kind);
    }
    let e = edit_table("|a|\n|-|\n", 1, &set(0, 0, "b")).unwrap();
    assert_eq!(
        serde_json::to_value(e).unwrap(),
        serde_json::json!({
            "span": { "start": 0, "end": 4 },
            "insert": "|b|\n",
            "caret": { "row": 0, "col": 0 }
        })
    );
}

#[test]
fn r_3_1_69_a_table_after_frontmatter_and_a_bom() {
    // R-3.1.4, R-3.1.69: lines count from the file's start.
    let src = "\u{FEFF}---\ntitle: T\n---\n| a |\n|---|\n";
    assert_eq!(
        apply(src, 4, &set(0, 0, "b")),
        "\u{FEFF}---\ntitle: T\n---\n| b |\n|---|\n"
    );
}
