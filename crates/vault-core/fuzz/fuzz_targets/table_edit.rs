// SPDX-License-Identifier: AGPL-3.0-or-later
//! The table ops (R-3.1.69): any text and any op on whatever table the parse finds, and no
//! panic; an edit it returns is whole lines of the table, and the result still has a table on
//! the same line.
#![no_main]

use std::ops::Range;

use libfuzzer_sys::fuzz_target;
use vault_core::format::{Alignment, BlockKind, ParsedNote, TableOp, edit_table};
use vault_core::paths::VaultPath;

/// The op the first bytes pick, with `cell` as its text.
fn op(b: &[u8; 4], cell: &str) -> TableOp {
    let (x, y) = (usize::from(b[1] % 8), usize::from(b[2] % 8));
    let alignment = [
        Alignment::None,
        Alignment::Left,
        Alignment::Center,
        Alignment::Right,
    ][usize::from(b[3] % 4)];
    match b[0] % 10 {
        0 => TableOp::SetCell {
            row: x,
            col: y,
            text: cell.to_owned(),
        },
        1 => TableOp::InsertRow { at: x },
        2 => TableOp::DeleteRow { row: x },
        3 => TableOp::MoveRow { from: x, to: y },
        4 => TableOp::InsertColumn { at: x },
        5 => TableOp::DeleteColumn { col: x },
        6 => TableOp::MoveColumn { from: x, to: y },
        7 => TableOp::Align { col: x, alignment },
        8 => TableOp::Tidy,
        _ => TableOp::Fill {
            row: x,
            col: y,
            cells: cell
                .split('\n')
                .map(|r| r.split('\t').map(str::to_owned).collect())
                .collect(),
        },
    }
}

/// Each table's first line and its block's byte range, and where the parse's lines start
/// (after `\n`, `\r\n` or a lone `\r`, and the first after a leading byte order mark, R-3.1.4).
fn tables(text: &str) -> (Vec<(u32, Range<usize>)>, Vec<usize>) {
    let path = VaultPath::new("f.md").expect("a valid path");
    let note = ParsedNote::parse(path, text);
    let tables = note
        .blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Table)
        .map(|b| (b.line, b.span.start..b.span.end))
        .collect();
    (tables, note.lines().iter().map(|l| l.start).collect())
}

fuzz_target!(|data: &[u8]| {
    let Some((head, rest)) = data.split_first_chunk::<4>() else {
        return;
    };
    let rest = String::from_utf8_lossy(rest);
    // The note, then after a NUL the op's text.
    let (text, cell) = rest.split_once('\0').unwrap_or((&rest, "x|y"));
    let op = op(head, cell);
    let (found, starts) = tables(text);
    // A line's start, or the end of the text.
    let at_line = |at: usize| at == text.len() || starts.binary_search(&at).is_ok();
    for (line, block) in found {
        if let Ok(e) = edit_table(text, line, &op) {
            // Whole lines of the table, nothing outside it.
            assert!(
                block.start <= e.span.start && e.span.end <= block.end,
                "{op:?} on {text:?} edits {e:?} outside the table {block:?}"
            );
            assert!(
                at_line(e.span.start) && at_line(e.span.end),
                "{op:?} on {text:?} edits {e:?}, not whole lines"
            );
            let out = format!(
                "{}{}{}",
                &text[..e.span.start],
                e.insert,
                &text[e.span.end..]
            );
            assert!(
                tables(&out).0.iter().any(|(l, _)| *l == line),
                "{op:?} on {text:?} gave {out:?}"
            );
        }
    }
});
