---
title: A click in a drawn table cell maps through its text parts
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format, ux]
spec: [R-3.1.69, R-3.6.65, R-3.6.66]
tests: [app/src/shell/editor/table.test.ts, crates/vault-core/src/format/tests.rs, crates/vault-core/tests/format/props.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 3b, tables (docs/proposals/tables.md, accepted): "a click on a cell puts the cursor in that
cell's text". The grid shows each cell's text with its syntax hidden (`**`, a cell's `\|`
backslash), so a point in the drawn text is not a point in the source.

## Decision

- The core gives every cell's text span (trimmed; a blank cell's empty span one space in, so
  typing there reads `| x |`) and the backslashes a cell's `\|` drops (`table.escapes`).
- The editor's table spec carries, per cell, its range and its parts: the same inline parts print
  lays a line out with (app/src/shell/editor/inlineParts.ts, moved out of print/layout.ts), the
  text parts with the source offset where they start, all counted from the table's start so the
  spec maps with the table on an edit.
- The widget draws each text part as a `span` with its part index. A click asks the browser where
  the caret is (`document.caretPositionFromPoint`, with the editor's shadow root); when that is a
  text node in the clicked cell, the cursor goes to that part's source offset plus the caret's
  offset (text parts are source slices, so it maps one to one), never past the cell's text; when
  the browser can't tell (no API, a click on padding or an embed), it goes to the end of the
  cell's text.
- The table's block widget wins over inline syntax replacements starting at its first character
  (a row without its outer pipe starting with `**`), which the decoration builder otherwise kept
  in order of their start.

## Alternatives turned down

- Cursor always at the start (or end) of the cell: simpler, but a click into a long cell lands far
  from the word clicked; kept only as the fallback.
- `caretRangeFromPoint` as a second source: deprecated, and in WebKit it doesn't see into shadow
  roots, so it would return the editor's host and fall back anyway.
- Counting characters in the drawn text and mapping back by skipping hidden syntax in the app:
  that is reading markdown in the UI (CLAUDE.md "one implementation of the format").
- The core rewriting a table (aligning its pipes): turned down by the proposal (minimal writes).

## Conventions taken during the build

- A table on a list item's marker line (`- [ ] a | b` over a delimiter row) is no block, so the
  item's checkbox and marker keep drawing; marked assumed in R-3.1.69.
- Empty skeleton cells, so "Insert table" writes no words in any language into the file; marked
  assumed in R-3.6.66.
