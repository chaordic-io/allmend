---
title: Visual tables — pipe tables edited as a grid in place, with a size picker, handles, menus and spreadsheet paste
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-01
area: [ux, format]
decisions:                   # the docs/decisions/ files this proposal led to
  - 2026-12-02-tables-are-edited-as-a-grid-in-place-with-a-size-picker-hand.md
  - 2026-12-02-table-cells-are-edited-in-a-nested-editor-inside-the-drawn-g.md
  - 2026-12-02-the-core-writes-pipe-tables-through-table-ops-padding-only-w.md
  - 2026-12-02-table-padding-counts-display-width-with-unicode-width.md
  - 2026-12-02-a-merge-conflict-inside-a-pipe-table-puts-its-callout-after-.md
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

The product owner, in three messages on 2026-12-01:

1. "One thing that is not very nice visually though: currently adding/editing a markdown table is
   pretty bare bones. Is there any way of making it nicer?"
2. "How about visual editing of tables, visual table in place, "add column", "add row" actions
   somehow, when adding a table, select how many rows and columns to start with?"
3. "This is the right shape. Pre-release."

The main session answered with the design this proposal writes up and checks against the code:

- A size picker for "Insert table". You sweep over a grid, as in Word or Google Docs.
- The table stays a grid while you edit it, and you type into its cells.
- "+" handles on the table's edges and between its rows and columns.
- A "⋯" menu on each row and each column.
- Spreadsheet keys, and paste from a spreadsheet.
- "Edit as text" for the raw pipes.
- The markdown underneath stays a standard pipe table, changed by core table ops that rewrite only
  the table's lines.
- The estimate given was about 4 developer-days, about 1.5 to 2 days at the project's pace.

The owner's third message confirms the shape and settles the queue place. This is **pre-release
scope**, after PDF search (`.agents/work/main.md` row 11b) and before the publishing pass (row 12).
The questions in §Q are detail choices. They will be built on their recommended answers unless the
owner answers otherwise.

## Summary

- **Insert a table of a chosen size.** "Insert table" in the toolbar and Table in the "/" menu open a
  size picker. You sweep over an 8 × 8 grid, and the size shows as you go ("3 × 4"). Number fields
  allow larger sizes and serve the keyboard and screen readers. Enter inserts. The first row is the
  header.
- **The table stays a grid while you edit it.** A click puts a caret in the cell, and you type there.
  Inline formatting and links work as they do anywhere else (chips, R-3.6.96). This replaces
  R-3.6.65's "source on the cursor's lines". The raw pipes show only through "Edit as text" (one
  table) or Source mode (the whole note).
- **Handles and menus.** A "+" on the right edge adds a column, and a "+" on the bottom edge adds a
  row. A "+" between two rows or two columns inserts one there. Each row and each column has a "⋯"
  menu: insert before or after, move, delete, and alignment for columns.
- **Spreadsheet keys.**
  - Tab and Shift+Tab move between cells. Tab in the last cell adds a row.
  - Enter moves down a cell, and adds a row at the bottom.
  - An arrow key at a cell's edge moves to the next cell.
  - Escape leaves the table, so the keyboard is never trapped in it.
- **Paste from a spreadsheet.** Tab-separated text (Excel, Numbers, LibreOffice, Google Sheets) fills
  cells from the current one, and the table grows as needed. Pasted outside a table, it makes a new
  table. HTML tables from web pages are handled the same way (§Q5).
- **The core does the structural edits.** The new `vault-core` table ops: set a cell, insert, delete
  or move a row or column, align a column, insert a table of a given size, tidy the columns.
  - Each returns one text edit covering only the lines it changes.
  - The ops escape `|` and pad the columns.
  - Typing in a cell stays plain text editing, saved as typing is (R-3.6.20).
  - The file stays a GFM pipe table that any tool reads (R-3.1.69).
- **Padding without merge noise (§Q2, recommended).** Columns are padded when an op rewrites every
  line anyway: a new table, a column op, or "Tidy columns". A cell or row edit rewrites only its own
  row, and never widens the other rows. This keeps minimal writes (R-3.1.25), keeps history diffs
  small, and keeps concurrent edits to different rows mergeable.
- **Accessible.** The grid is a WAI-ARIA grid with cell focus. Moves announce the row and column
  ("Row 3 of 5, Cost"). Every handle and menu can be reached without a mouse. Touch shows the
  handles all the time.
- **About 14 h in nine steps** (§6), about 1.75 days at the project's pace (about 4 developer-days).
  The first step is a 1.5 h spike on the in-cell editor. If it fails, the plan falls back to an
  overlay editor before any other code is written.

## Assumptions

Each is a §Q item. It is built on the recommended answer unless the owner answers otherwise (the
owner's instruction of 2026-12-01). It is written into the spec as `(assumed 2026-12-01, not
confirmed)` until answered.

- The size picker's grid goes to 8 × 8, and its number fields to 20 columns × 100 rows (§Q1).
- Padding is applied only where an op rewrites every line anyway (§Q2).
- A table always has a header row, because GFM requires one (§Q3).
- Enter moves down a cell (§Q4).
- Paste accepts tab-separated text and HTML tables, as text only, with no formatting carried over (§Q5).
- Undo works as elsewhere in the editor: one step per typing burst and one per structural op (§Q6).
- A merge conflict inside a table puts its callout after the table (§Q7).
- Agents keep writing tables as text; the table ops are not MCP tools (§Q8).
- Touch gets the handles all the time; the tablet layout comes with the mobile apps (§Q9).

Already decided, and kept:

- Tables are GFM pipe tables with nothing of our own (R-3.1.69; docs/proposals/tables.md §4, "our
  own table syntax: turned down").
- A table holds no task (R-3.1.69).
- `[[Note\|text]]` in a cell is not read as a link (R-3.1.69, assumed 2026-11-29, not confirmed).
  So a link made in a cell gets no display text, and a `|` in its address is written `%7C`
  (R-3.10.38, review question delta1#2, assumed 2026-11-30, not confirmed). The cell editor calls
  `link_for(…, in_table_cell = true)` as the picker does today (app/src/shell/editor/NoteEditor.tsx:1228).
- A click maps through the cell's text parts (decision
  2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts). The in-cell caret lands the
  same way.

## Purpose fit

Section 0 of the spec: notes that people and agents both write, in plain files. Agents write pipe
tables all the time: comparisons, status summaries, option lists. People can read them today
(R-3.6.65), but changing one means editing pipes by hand, and that is the owner's complaint. This
change makes tables comfortable for people. The file stays exactly what agents and other tools
already read and write. No non-goal is touched: no format of our own, and no spreadsheet features.
Sorting, formulas and types are out of scope.

## 1. Current state

**Core**

- crates/vault-core/src/format/mod.rs:148 has `BlockKind::Table`. :182 has `Table` (`alignments`,
  `rows`, `escapes`). :197 has `TableRow` (`line`, `span`, `cells` as trimmed text spans). The walk
  builds them from pulldown-cmark's events at :1149 to :1163.
- The parse reads tables, but **nothing writes them.** docs/SPEC.md:638 says: "The core never
  rewrites a table: a table is written only as text, as typed (R-3.1.25)."
- Two earlier documents turned down a writer that aligns pipes, because it costs minimal writes:
  docs/proposals/tables.md §4, and the decision 2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts
  ("Alternatives turned down"). §4 says why that reason no longer holds.
- Tests: golden and unit tests at crates/vault-core/src/format/tests.rs:925 to :1143, and the round
  trip property at crates/vault-core/tests/format/props.rs:438.

**Live view**

- app/src/shell/editor/specs.ts:15 defines `TableCellSpec` (a cell's range and inline parts,
  counted from the table's start). :265 `tableSpecs` builds the grid spec from the core's parse.
- app/src/shell/editor/livePreview.ts:438 is `TableWidget`, a real `<table>` with `th scope="col"`.
  - :729 draws it only when the table is not on the cursor's lines (`live`, :663). On any of its
    lines the raw pipes show instead.
  - :514, a mousedown, puts the main cursor in the cell's text through `cellOffset` (:411) and
    `caretPositionFromPoint`. That turns the grid into source.
  - :454: `eq` compares a key made of every cell's parts. There is no `updateDOM` (none in the
    editor at all). So **any edit to a table rebuilds the whole grid's DOM.** A cell editor living
    inside the widget would be destroyed on every keystroke (§3.2, step 1).
- app/src/styles.css:1976 has `.cm-table`. It scrolls sideways, cells are at least 4em wide, and
  the header is on the code background.
- Print draws the same spec (app/src/shell/print/layout.ts:45).

**Insert and the "/" menu**

- app/src/shell/editor/formatting.ts:453 defines `TABLE_SKELETON` (`|  |  |`, `| --- | --- |`,
  `|  |  |`). :460 `insertTable` writes it as a plain text edit in the app.
- It is reached from the toolbar (FormatToolbar.tsx:74, `format.table`, NoteEditor.tsx:383) and from
  the "/" menu's Table item (slashMenu.ts:28, R-3.6.99).
- There is no size choice. The 2 × 2 size is assumed (R-3.6.66, assumed 2026-11-29, not confirmed).

**Keys**

- Tab and Shift+Tab indent list items. Off a list item, Tab moves the focus out of the editor as
  usual (app/src/shell/editor/editorFormat.ts:281; docs/SPEC.md:2912). Tab inside a table must take
  precedence there, and Escape is then the way out (§3.5).
- Undo is CodeMirror's `history()` with its default grouping (NoteEditor.tsx:688).

**Paste**

- NoteEditor.tsx:859 takes over a paste only when the clipboard holds files and no text of its own.
- A copy from Excel or Google Sheets pastes as tab-separated text, which in a note is just text
  with tabs.

**Saving and merging**

- The editor saves the whole text through `write_note` (app/src/shell/editor/sharedNote.ts:145). The
  core merges it with any other writer (R-3.10.6).
- The merge is a line diff3 over atoms (crates/vault-core/src/merge/mod.rs:9 to :13,
  engine.rs:74). So two writers changing different cells of the *same row* conflict.
- A conflict callout (R-3.4.13, docs/SPEC.md:2190) goes "after the local text of the stretch". In a
  table, that means between rows. A quote line ends the table, so the rows below it stop being a
  table. No text is lost, but the grid breaks (§3.7).

**Missing**

Grid editing, a size choice, row and column actions, spreadsheet keys, paste into cells, and any
writer of table syntax in the core.

## 2. Requirements and sources

- **GFM pipe tables.** GFM spec 0.29-gfm §4.10, already verified for the parse (tables.md
  "Verified against the primary sources").
  - The header row and the delimiter row must have the same number of cells.
  - A body row with fewer cells is padded, and extra cells are dropped.
  - `\|` puts a pipe in a cell.
  - There is no multi-line cell and no table without a header row.
  - The ops always write rows with exactly the table's column count, outer pipes on both sides, and
    a delimiter row of at least three `-` per column *(convention; GFM needs one `-`, but three is
    what GitHub, Obsidian and agents write)*.
- **WAI-ARIA Authoring Practices, Grid pattern** (https://www.w3.org/WAI/ARIA/apg/patterns/grid/)
  **(verify)**.
  - `role="grid"`, `row`, `columnheader`, `gridcell`.
  - One cell in the tab sequence, with roving focus.
  - Arrows move between cells. Home and End go to the row's ends; Ctrl+Home and Ctrl+End to the
    grid's ends.
  - Enter or F2 starts editing a cell, and Escape stops. While editing, keys go to the cell's
    content.
  - `aria-rowcount`, `aria-colcount`, `aria-rowindex` and `aria-colindex` where needed.
- **WCAG 2.2 AA** (https://www.w3.org/TR/WCAG22/) **(verify)**.
  - 2.1.2 No Keyboard Trap: Escape must leave the table, and Tab must not be captured without a way
    out.
  - 2.5.8 Target Size (minimum) 24 × 24 CSS px for the handles.
  - 1.4.11 Non-text Contrast 3:1 for the handles, the focus ring and the cell borders of the active
    cell.
  - 4.1.3 Status Messages for "Row added" and similar.
- **What people expect, from Word, Google Docs, Notion and Obsidian's table editor**
  **(verify by trying each before step 4)**.
  - A hover grid for the size, with "rows × columns" shown.
  - "+" at the edges.
  - Tab to the next cell, and Tab in the last cell adds a row.
  - Pasting a spreadsheet range fills cells.
  - Obsidian 1.5 (2023) edits markdown tables in place with a nested editor per active cell. That
    is the pattern §3.2 takes.
- **Clipboard formats.** Excel, LibreOffice, Numbers and Google Sheets put `text/plain` with tabs
  between cells and line breaks between rows on the clipboard, plus `text/html` with a `<table>`. A
  cell with a line break is quoted in the plain text (`"a⏎b"`) **(verify per app in step 6)**. A web
  page's table copies as `text/html` with a `<table>`, and its plain text is often unreliable.
- **Display width for padding.** CJK and emoji take two columns in a monospaced editor. The
  `unicode-width` crate (MIT OR Apache-2.0, unicode-rs) implements UAX #11 East Asian Width
  **(verify licence and maintenance in step 2; a new dependency goes through `cargo deny` and a
  decision)**.

## 3. Design

### 3.1 The core's table ops

The ops are pure functions in a new `crates/vault-core/src/format/table_edit.rs`, beside the parse.
They follow the decision 2026-11-25-vault-operations-are-pure-functions-over-a-noteset-returning
(pure functions returning span edits).

```rust
pub enum TableOp {
    SetCell { row: usize, col: usize, text: String },     // text as the user means it; `|` escaped here
    InsertRow { at: usize },                              // 1..=rows (0 is the header; a row goes after it at the earliest)
    DeleteRow { row: usize },                             // body rows only; the header row can't be deleted (§Q3)
    MoveRow { from: usize, to: usize },                   // body rows only
    InsertColumn { at: usize },
    DeleteColumn { col: usize },                          // refused for the last column
    MoveColumn { from: usize, to: usize },
    Align { col: usize, alignment: Alignment },
    Tidy,                                                 // pad every column to its widest cell
    Fill { row: usize, col: usize, cells: Vec<Vec<String>> }, // paste: grows the table as needed
}
pub fn new_table(columns: usize, rows: usize) -> String;  // header + delimiter + rows-1 body rows, empty cells, padded
pub fn edit_table(text: &str, table_line: u32, op: &TableOp) -> Result<TableEdit, FormatError>;
pub struct TableEdit { pub span: Span, pub insert: String, pub caret: (usize, usize) } // one replacement; the cell to focus after
```

- **One replacement over the smallest run of lines that changes.**
  - `SetCell` rewrites only its row's line.
  - `InsertRow` inserts one line.
  - `DeleteRow` removes one line.
  - `MoveRow` rewrites the lines between the two places.
  - Column ops, `Align` and `Tidy` rewrite every line of the table, which they change anyway.
  - The line ending (LF or CRLF, R-3.1.4) and the table's indentation are kept.
  - Lines past a table's last column are kept as they are (extra cells, R-3.1.69). A column op
    appends after the last read cell only.
- **Cell text is written exactly.**
  - The ops escape a bare `|` as `\|`, and keep an existing `\|` (R-3.1.69 `escapes`).
  - Line breaks in an op's text become spaces. A pipe table has no multi-line cell, and the op is
    refused before any write rather than writing a broken table.
  - Leading and trailing white space is dropped, as the parse drops it.
- **Padding (§Q2, recommended (a)).**
  - A row the op writes as a whole (a new row, a moved row, every row of a column op) has each cell
    padded to that column's current width. The width is the widest cell's display width
    (`unicode-width`), at least three.
  - The table's other rows are never touched, except by an op that rewrites every line anyway.
  - A table whose rows aren't aligned (an agent wrote `|a|b|`) keeps its style. A written row then
    gets single spaces (`| a | b |`), and only `Tidy` aligns it.
  - `SetCell` writes the edited cell padded to the column's width where the text fits. Where it is
    wider, it writes the cell with one space on each side and leaves the other rows alone.
- **Refused, never guessed.**
  - A `table_line` that is not a table's first line, a row or column out of range, deleting the
    header row or the last column, and a table on a list item's marker line all fail as
    `FormatError::Invalid` with the field named.
  - The app re-reads the parse and tries again once.
- **One implementation of the format.** The app never writes pipes or padding itself. The single
  exception is typing in a cell (§3.2), which stays plain text editing, as the toolbar's `**` is
  (R-3.6.50).
- **Exposed** through the WASM bindings (`editTable`, `newTable`, crates/vault-wasm/src/bindings.rs,
  as `linkFor` at :602) and the desktop bridge (app/src-tauri/src/core.rs). `core/api.ts` gets
  `editTable(text, tableLine, op)` and `newTable(columns, rows)`. The CLI and MCP get nothing (§Q8).

### 3.2 Editing in place: the grid stays a grid

- **R-3.6.65 changes.** The grid is drawn whatever the cursor does: the `live` check at
  livePreview.ts:729 goes. Its lines show as typed only in Source mode, or for the one table
  switched to "Edit as text" (§3.6).
- **Two states, as the WAI-ARIA grid has them.**
  - **Navigating**: a cell has focus and a ring, and the arrows move between cells.
  - **Editing**: the cell holds a caret.
  - A click or a typed character starts editing, and so do Enter and F2 on a focused cell. A click
    puts the caret where clicked, through `cellOffset` as today.
  - Escape returns to navigating. Escape again leaves the table: the main cursor goes to the line
    after the table, and the grid stays drawn.
- **The in-cell editor** *(convention; spike in step 1)*.
  - The active cell (one at a time) holds a small nested CodeMirror `EditorView`. Its document is
    the cell's source text, the slice the core's span gives.
  - Every change in it is dispatched to the main view as the same change at the cell's offset. The
    main document stays the one truth (R-3.6.109's one document): saving, sharing with other panes
    and undo all work as they do for typing.
  - Its decorations are the main view's specs clipped to the cell and shifted to its start, which
    are already computed per cell (`TableCellSpec.parts`). So bold, code, tags, math and link chips
    look as they do in the text. A link unfolds when the caret is in it (R-3.6.96).
  - A typed `|` is written `\|`, the one piece of syntax the cell editor writes. It is pinned by a
    test against the core's parse: the row keeps its cell count.
- **The widget must survive edits.**
  - `TableWidget` gets `updateDOM`. A redraw patches the cells in place and keeps the active cell's
    editor and its focus.
  - The active cell is remembered by (row, column) in a state field, so a re-parse or an outside
    change (an agent writing the note, R-3.6.109) redraws the other cells around it.
  - When the active cell's own row changed under it, its editor takes the new text, with the caret
    mapped through the change or clamped to the end.
  - **Fallback** if the spike shows the nested view can't live inside the replaced block (focus,
    IME composition, the shadow root of decision 2026-11-25-editor-in-a-shadow-root): the cell
    editor is an overlay positioned over the cell, outside the widget. Same behaviour, about 1 h
    more.
- **Selections that cross the table.**
  - Shift+arrows or Mod+A from outside select the table as a whole block, and copying gives its
    markdown.
  - A selection inside one cell editor stays in that cell.
  - Selecting several cells (Shift+click, Shift+arrows while navigating) highlights them. Copying
    them gives tab-separated text, so they paste into a spreadsheet. Delete clears them through
    `SetCell` ops in one transaction.
- **Find (Mod+F, findPanel.ts).** A match inside a table opens the matching cell in editing state,
  with the match selected. Replace-all is a plain text change, as today.
- **Print and the reading view** are unchanged: same spec, no handles.

### 3.3 Handles and menus

- **"+" handles.**
  - On hover or focus of the table, a "+" sits on the right edge (adds a column at the end) and on
    the bottom edge (adds a row at the end).
  - Hovering the border between two column headers shows a "+" on that border, which inserts a
    column there. The same goes for the border between two rows, at the row's start.
  - The handles are 24 × 24 px with 3:1 contrast in both themes (WCAG 2.5.8, 1.4.11). Each is a
    `button` with a label ("Add column", "Add row", "Insert column here").
- **"⋯" menus.**
  - Each column header shows a "⋯" button while it is hovered or focused, and on touch always. Its
    items: "Insert column left", "Insert column right", "Move left", "Move right", "Align left",
    "Align centre", "Align right", "No alignment" (a radio group), and "Delete column".
  - Each body row has a "⋯" at its start: "Insert row above", "Insert row below", "Move up", "Move
    down", "Delete row".
  - The header row's menu has "Insert row below" only (§Q3).
  - The table has a menu of its own, on its top-left corner: "Tidy columns", "Edit as text", "Copy
    as markdown", "Delete table".
  - The menus reuse the toolbar's menu component with roving focus (FormatToolbar.tsx:155).
- **Every op is one edit.** No confirmation, because Mod+Z undoes it (§3.8). A focused move follows
  its row or column, so pressing "Move down" repeatedly keeps moving the same row. Deleting the last
  body row leaves a header-only table, which GFM allows.

### 3.4 Inserting: the size picker

- **The picker.** "Insert table" in the toolbar and Table in the "/" menu open a popover anchored
  at the button or the "/".
  - The grid is 8 columns × 8 rows (§Q1). Sweeping highlights from the top-left, and the label reads
    "3 × 4" (columns × rows, rows counting the header), localised.
  - Click inserts.
  - Below the grid are two number fields, "Columns" and "Rows", with steppers and limits of 1 to 20
    columns and 1 to 100 rows (§Q1), and an "Insert" button.
  - Enter inserts from either.
- **Keyboard.** The grid is one focus stop. Arrows grow or shrink the selection, and the label is a
  polite live region. Enter inserts, and Escape closes and returns the focus. Tab goes to the
  fields.
- **What it writes.**
  - `new_table(columns, rows)`, all cells empty, padded to three, on its own lines with blank lines
    kept, as `insertTable` does today (formatting.ts:460).
  - The caret goes into the first header cell, in editing state.
  - The default highlight is 3 × 3 *(convention)*.
  - "Insert table" with a selection of tab-separated text converts that text instead (as paste
    does, §3.6).
- **R-3.6.66 changes.** The 2 × 2 assumption is dropped, and `TABLE_SKELETON` goes away from the
  app.

### 3.5 Keys

Keys while editing a cell:

| Key | Does |
|---|---|
| Tab / Shift+Tab | Next / previous cell, row by row; Tab in the last cell adds a row (`InsertRow`) and goes to its first cell |
| Enter | The cell below, in the same column; on the last row it adds a row (§Q4) |
| Shift+Enter | The cell above |
| Arrow left/right at the cell text's start/end | The previous/next cell (caret at its end/start) |
| Arrow up/down | The cell above/below (on the first/last row: leave the table above/below) |
| Mod+Enter | Insert a row below and go to it |
| Escape | Stop editing (cell stays focused); again: leave the table |
| Mod+Z / Mod+Shift+Z | The main view's undo/redo (§3.8) |

- Keys while navigating are the WAI-ARIA grid's: arrows, Home and End, Ctrl+Home and Ctrl+End,
  Enter or F2 to edit, Delete to clear the cell, and Shift+arrows to select cells.
- Tab while navigating leaves the grid to the next focusable element, so there is no keyboard trap.
- The main editor's Tab (list indent, editorFormat.ts:281) never sees a key from inside a table,
  because a table holds no list (R-3.1.69).
- Arrow down from the line above a table, or up from the line below it, enters the nearest cell in
  editing state. That is the same place the cursor would have gone in the text.

### 3.6 Paste, and "Edit as text"

- **Into a cell.**
  - A clipboard with several cells fills from the current cell rightward and downward through one
    `Fill` op. Missing rows and columns are added. Existing cells are overwritten, and Mod+Z undoes
    it.
  - Which clipboard holds cells:
    - `text/html` with a `<table>`, read by the browser's `DOMParser` (HTML, not markdown, so the
      format rule holds), each cell's `textContent`; only when that one table is essentially all
      the HTML holds (Q-a 10). HTML with other text beside a table pastes as text.
    - Otherwise `text/plain` with a tab in it: lines are rows and tabs are cells, and quoted fields
      follow the spreadsheet convention.
  - Plain text without tabs pastes into the cell as text, with line breaks made spaces.
- **Outside a table.** A clipboard with cells (as above, at least 2 × 2) pastes as a new table, with
  its first row as the header. Mod+Shift+V (paste as plain text) keeps the text as it is. In a
  table shown as text ("Edit as text") the clipboard pastes as plain text, as in Source mode
  (Q-a 11).
- **What carries over (§Q5).** Text only: no bold, links or colours from the source. A line break
  inside a pasted cell becomes a space.
- **"Edit as text".** In the table's menu. That table shows its source, as R-3.6.65 does today,
  until the cursor leaves its lines. Then it is a grid again. Source mode shows every table as
  text, as today.

### 3.7 Merges, history and agents

- **Merges.**
  - Concurrent writers (another device, an agent editing the file, MCP) merge as today (R-3.10.6,
    docs/spec/04-sync.md).
  - With the padding policy of §3.1, a cell edit changes one line. Two writers changing different
    rows merge cleanly. Two changing the same row get a conflict.
  - **§Q7 (recommended (a)):** a conflict whose stretch lies inside a table puts its callout after
    the table's last line rather than between its rows. The table keeps drawing, the remote version
    of the row is quoted under it, and nothing is lost (E13).
  - A cell-wise table merge, like the field-wise task merge, is the alternative (§Q7 (b)).
- **History.** A table op is an editor change saved as typing is (R-3.6.20), recorded with the user
  as actor. Version history (docs/proposals/version-history.md) shows its diff as for any typing. The padding policy keeps
  that diff to the changed lines.
- **Agents.** Agents keep writing pipe tables as text, and the agent guide's line stays (AGENTS.md
  block, guide version 6). A table an agent wrote unaligned stays unaligned until someone picks
  "Tidy columns".

### 3.8 Undo

- §Q6 (recommended (a)): typing in a cell groups into bursts as everywhere else (CodeMirror's
  `newGroupDelay`). Each structural op (insert, delete, move, align, tidy, fill, insert table) is
  one undo step of its own (`isolateHistory`).
- The nested cell editor has no history of its own. Mod+Z goes to the main view. After an undo the
  active cell is mapped back, so the caret lands where the undone change was.

### 3.9 Accessibility

- **Roles.**
  - The drawn table becomes `role="grid"` with `aria-label` from the note ("Table 2 in <note>")
    *(convention)*. Rows are `row`, header cells `columnheader`, body cells `gridcell`.
  - Print keeps the plain `<table>` semantics.
  - `aria-rowcount` and `aria-colcount` count the cells as written, so a header-only table reads
    right.
- **Focus.**
  - One cell is in the tab order (roving `tabindex`). The focus ring is the app's focus token at
    3:1.
  - In editing state the cell's editor has `aria-label` "Row 3, Cost" (the column's header text, or
    "Column 2" for an empty header), and `aria-multiline="false"`.
- **Announcements**, in the app's polite live region (as Toast.tsx:37):
  - Moving cells announces "Row 3 of 5, Cost" through the cell's label. The live region is not
    used for that, so screen readers don't announce it twice.
  - Ops announce their result: "Row added", "Column deleted", "Moved down", "Aligned right",
    "Pasted 3 rows, 4 columns".
- **Handles and menus without a mouse.**
  - The "⋯" of the focused row and column show while a cell is focused, and are reachable by
    keyboard. Alt+Shift+M opens the focused cell's column menu, and Alt+M its row menu
    *(convention; checked for clashes with R-3.6.3's shortcuts in step 4)*.
  - The edge "+" handles are buttons in the tab order after the grid.
  - Every op is also in the command palette ("Table: Add row below", R-3.6.54) while the cursor is
    in a table.
- **The size picker.** One focus stop, arrows to size it, the size in a live region, and number
  fields for any size (§3.4).
- **Contrast and motion.** Theme tokens at 4.5:1 for text and 3:1 for borders and handles, in both
  themes. No animation beyond the app's existing ones, and none under `prefers-reduced-motion`.
- **Checked** by a screen-reader pass with VoiceOver on macOS and NVDA on Windows (step 9), plus
  e2e assertions on the roles and the announcements.

### 3.10 Touch

- The app runs on tablets as a web app today. The mobile apps come later.
- On `(pointer: coarse)` the "⋯" and "+" handles show all the time, as row actions do
  (styles.css:3321), with 44 × 44 px hit areas.
- A tap starts editing a cell. A long press opens the cell's row menu.
- The size picker shows its number fields first.
- Dragging to move rows or columns is out of scope, here and on desktop. "Move" is in the menus.
- The tablet layout and the keyboard toolbar are tuned with the mobile apps (§Q9).

### 3.11 Localisation

- New catalogue keys in all 12 locales, written for each market (CLAUDE.md):
  - the picker's label ("{columns} × {rows}"), "Columns", "Rows" and "Insert";
  - the handles' labels;
  - the menus' items;
  - "Edit as text" and "Tidy columns";
  - the announcements;
  - the cell label ("Row {row}, {column}");
  - the palette commands;
  - the "/" menu keywords, which gain "rows columns".
- About 30 keys. The size label uses `Intl.NumberFormat`, and the "×" sign is per locale.
- Nothing is written into the file in any language: new cells are empty, as today.

## 4. Options considered

- **A grid editor that writes the markdown (chosen).**
  - It was turned down twice: tables.md §4 ("later, if editing in the text proves painful; it needs
    a writer that keeps the user's spacing, which is the hard part"), and the decision
    2026-11-29-a-click-…'s "the core rewriting a table (aligning its pipes): turned down (minimal
    writes)".
  - Both reasons are met now. The owner finds text editing painful (this request). The padding
    policy (§3.1, §Q2) rewrites only lines an op changes anyway, which keeps the user's spacing
    elsewhere.
  - SPEC.md:638 ("the core never rewrites a table") is changed in step 2 to "only through the table
    ops, which rewrite only the lines they change".
- **Pad every row on every edit (§Q2 (b)).**
  - The raw markdown always lines up.
  - But a cell that widens a column rewrites every row. History diffs become the whole table, and
    any concurrent edit to the table conflicts on every line. That breaks minimal writes (R-3.1.25)
    in spirit.
  - Turned down as the default. "Tidy columns" gives the same result when asked for.
- **Never pad (§Q2 (c)).** Simplest, but the raw markdown never lines up, and that is what other
  editors and agents show. Turned down.
- **Table ops in TypeScript.** Faster to call, with no bridge round trip, but it writes table syntax
  outside the core ("one implementation of the format"). Turned down. The core is synchronous in
  the web build (WASM) and a fast IPC call on desktop. Typing doesn't go through it.
- **One editable `contenteditable` grid, or a nested editor in every cell.** Each cell being an
  editor costs memory and focus handling, and a large table (50 × 10) gets slow. Turned down:
  there is one editor, in the active cell.
- **Making the CodeMirror lines look like a grid (hiding the pipes and padding the text)** cannot
  align columns of proportional text across lines, nor wrap a cell. Turned down.
- **A third-party table editor** (`@tgrosinger/md-advanced-tables`, the one Obsidian's plugin used)
  is a text-level formatter, not a grid. It would also be a second markdown writer. Turned down.
- **Character count for padding instead of `unicode-width`.** No dependency, but CJK and emoji
  misalign. The choice is made in step 2 with the crate's check. If it fails, the core counts
  `char`s and says so in the spec.
- **A reusable grid.** The grid component (focus, keys, ARIA, handles) is written without knowledge
  of pipe tables, so a later view can reuse it *(convention)*.

## 5. Tests and verification

**Core** (crates/vault-core/src/format/table_edit.rs tests, tests/format/props.rs)

- **Property: any sequence of ops keeps a valid table.**
  - After 1 to 30 random ops on a random table (random cell text with `|`, `\|`, backticks, CJK,
    emoji, CRLF, ragged rows, no outer pipes), the core's parse of the result has one table at the
    same line.
  - It has as many columns as the ops say, and every cell's text equals the model's. A model of
    rows × columns runs beside the ops.
  - Every cell's text is kept: nothing typed is lost or merged into a neighbour.
- **Property: minimal writes.**
  - Every line outside the returned span is byte-for-byte the input.
  - `SetCell` and the row ops change only the lines §3.1 names.
  - Text outside the table is never touched.
- **Property: round trip.** Parse, then `Tidy`, then parse gives the same cells. `Tidy` twice equals
  `Tidy` once.
- **Golden cases:**
  - an unaligned agent table (`|a|b|`) keeps its style on `SetCell`;
  - an aligned one stays aligned when a cell fits;
  - extra cells past the last column survive column ops;
  - a table inside a block quote keeps each line's `> ` prefix **(verify in step 2 that the parse
    reports a table there; if not, the ops refuse it)**;
  - the refusals.
- **Fuzz:** the existing format fuzz target gains `edit_table` on whatever the parse finds.

**Merge** (§Q7): a regression test of two devices editing the same row. The callout goes after the
table, both versions are kept, and the parse still has the table.

**App** (vitest)

- The widget's `updateDOM` keeps the active cell's editor across a keystroke and an outside change.
- Every key in §3.5, the selection and copy of cells, and find inside a cell.
- Paste of TSV, quoted TSV and an HTML table, into a cell and outside.
- The size picker by mouse and keyboard.
- Undo grouping.
- ARIA roles and labels, and the announcements.
- A typed `|` stays in its cell (checked against the fake core's parse, and in e2e against the real
  one).

**e2e** (Playwright on Linux, macOS and Windows, against the production build; `editorBlocks.e2e.ts`
or a new `tables.e2e.ts`)

- Insert a 3 × 4 table from the picker, type through it with Tab, add and delete rows and columns
  by handle and menu, align, move, paste from a spreadsheet's clipboard, undo each, "Edit as text".
- Check the file on disk after each step: aligned where §Q2 says, and minimal otherwise.
- Screenshots in light and dark, attached as linking.e2e.ts:22 does.

**Manual:** VoiceOver (macOS) and NVDA (Windows) through the picker, the grid and the menus. A
touch pass on an iPad in Safari (web build).

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Spike: a nested `EditorView` in the active cell, `TableWidget.updateDOM` keeping it alive across typing, re-parse and an outside change; IME composition (Japanese), the shadow root, focus in and out. Decides nested vs overlay (§3.2) | 1.5 h |
| 2 | Core: `table_edit.rs` (`TableOp`, `edit_table`, `new_table`), padding (`unicode-width` check and decision), refusals; property, golden and fuzz tests; WASM and desktop bridges, `core/api.ts`, fakes; spec R-3.1.69 (SPEC.md:638) and docs/spec/01 | 3 h |
| 3 | Grid editing: the grid always drawn (R-3.6.65), navigating and editing states, the cell editor with the main specs, keys (§3.5), cell selection and copy, find, undo grouping, ARIA grid and labels; spec R-3.6.65, 06-ux | 3 h |
| 4 | Handles and menus: "+" on edges and between, row, column and table "⋯" menus, the ops wired, announcements, palette commands, menu shortcuts | 2 h |
| 5 | Size picker in the toolbar and "/" menu; `insertTable` through `new_table`; `TABLE_SKELETON` removed; spec R-3.6.66, R-3.6.99 | 1.5 h |
| 6 | Paste: TSV and HTML tables into a cell and outside, `Fill`; "Edit as text"; verify the clipboard formats per app | 1 h |
| 7 | Merge: a conflict's callout after the table (§Q7 (a)); regression test; spec R-3.4.13 | 1 h |
| 8 | Catalogues in 12 locales (~30 keys), decisions (the grid editor and the ops; padding policy; the cell editor), proposal "Built" | 0.5 h |
| 9 | e2e journeys on three OSes, screenshots, screen-reader and touch passes, review loop on the touched units, full gate | 1 h |
|   | **Total** | **≈ 14.5 h** (≈ 1.8 days at the project's pace; ≈ 4 developer-days) |

## Q. Questions for the user

Each will be built on its recommended answer unless the owner answers otherwise.

1. **How large can the size picker go?**
   - (a) *(recommended)* An 8 × 8 sweep grid, plus number fields for up to 20 columns × 100 rows.
     Anything larger is added with the handles or by paste.
   - (b) A 10 × 10 grid (as Word).
   - (c) A 6 × 6 grid, plus the fields.
2. **When are the columns padded so the raw markdown lines up?**
   - (a) *(recommended)* When an op rewrites every line anyway: a new table, a column op, or "Tidy
     columns" from the table's menu. A cell or row edit rewrites only its own row, padded where it
     fits. This keeps history diffs and merges to the changed rows, and other people's and agents'
     concurrent edits merge.
   - (b) After every edit, the whole table: always aligned, but one widened cell rewrites every row,
     and concurrent edits to the table conflict.
   - (c) Never: single spaces always.
3. **Can the header row be turned off?** Pipe tables need one.
   - (a) *(recommended)* No. The first row is always the header, shown bold. "Delete row" isn't
     offered on it.
   - (b) A "Header row" switch that writes an empty header row and hides it in the grid. Other tools
     and GitHub would show an empty header.
4. **What does Enter do in a cell?**
   - (a) *(recommended)* Moves to the cell below, adding a row on the last row, as in a spreadsheet.
     Shift+Enter moves up.
   - (b) Leaves the table, with Tab only for moving.
   - (c) A line break in the cell, written `<br>`. The live view draws no HTML today, and other
     tools vary.
5. **Is pasting a table from a web page (HTML) in, and what carries over?**
   - (a) *(recommended)* In. Tab-separated text and HTML tables both paste as cells, text only:
     formatting and links are dropped, and a line break in a cell becomes a space.
   - (b) Only tab-separated text from spreadsheets.
   - (c) Also keep bold, italic and links from HTML (about 1 h more).
6. **How much does one undo take back?**
   - (a) *(recommended)* A typing burst in a cell, as everywhere else in the editor. Each table
     action (add, delete, move, align, tidy, paste, insert table) is one step of its own.
   - (b) A whole cell's edit at once, committed when you leave the cell.
7. **Where does a merge conflict inside a table go?** Two people or agents changed the same row at
   the same time.
   - (a) *(recommended)* The conflict callout goes after the table. The table keeps drawing, both
     versions are kept, and the other one is quoted under it (≈ 1 h).
   - (b) A cell-by-cell merge of tables, so only edits to the same cell conflict (≈ 0.5–1 day more).
   - (c) As today: the callout between the rows, which breaks the table into text until resolved.
8. **Should agents get the table actions as MCP tools?**
   - (a) *(recommended)* Not now. Agents write pipe tables as text well, and the ops stay
     app-facing.
   - (b) MCP and CLI tools (`table_set_cell`, `table_add_row`, …), recorded with the agent as actor
     (≈ 2 h).
9. **Phones and tablets?**
   - (a) *(recommended)* The handles always shown on touch screens, tap to edit, long press for the
     row menu, number fields first in the picker. The tablet and phone layout is tuned with the
     mobile apps.
   - (b) Do the mobile tuning now (≈ 0.5 day more).

## Q-a. Answers

The design's shape and the queue place: "This is the right shape. Pre-release." (product owner,
2026-12-01). The §Q items are pending, and are built on their recommended answers unless answered.

Built on 2026-12-02 on the recommended answers, each **assumed, not an owner's answer**, and marked
in the spec "(assumed 2026-12-02, not confirmed)" (main session, 2026-12-02: "build each on its
recommended answer (a)"):

1. §Q1 (a) assumed: an 8 × 8 sweep grid, fields to 20 columns × 100 rows (R-3.6.66).
2. §Q2 (a) assumed: padding only where an op rewrites every line (R-3.1.69).
3. §Q3 (a) assumed: the header row always there, never deleted (R-3.1.69, R-3.6.65).
4. §Q4 (a) assumed: Enter moves down a cell, adding a row on the last (R-3.6.65).
5. §Q5 (a) assumed: tab-separated text and HTML tables paste as cells, text only (R-3.6.65).
6. §Q6 (a) assumed: typing undoes in bursts, each structural action is one step (R-3.6.65).
7. §Q7 (a) assumed: a merge conflict inside a table puts its callout after the table (R-3.4.13).
8. §Q8 (a) assumed: no MCP or CLI table tools (R-3.1.69).
9. §Q9 (a) assumed: handles always shown on touch screens, long press for the row menu (R-3.6.65).

Two review questions, decided by the main session on 2026-12-02 on their recommended answers, each
**assumed, not an owner's answer**, and marked in the spec "(assumed 2026-12-02, not confirmed)":

10. Review question app-ui-editor@1186e738/tableClipboard.ts:134 assumed: `text/html` makes cells only
    when its one table is essentially all that was copied (the HTML's shown text, white space aside, is the table's);
    paragraphs from an email or a page laid out in tables paste as ordinary text. Turned down:
    any `<table>` making cells (a layout table turned an email's paragraphs into a grid).
    Spreadsheets' tab-separated `text/plain` still makes cells (R-3.6.65).
11. Review question app-ui-editor@1186e738/tableGrid.ts:906 assumed: in a table shown as text ("Edit
    as text"), a paste is the clipboard's plain text, as in Source mode: no second table after it, no fill. Turned down: a
    new table after the one shown as text (R-3.6.65).

## Built

<!-- Conventions taken during the build, so they can be revisited. -->

Steps 1–8 built on 2026-12-02; step 9's journeys are written (app/src/test/e2e/tables.e2e.ts), their
runs on the three OSes, the screen-reader and touch passes and the review loop are the main
session's.

- **Step 1, the spike:** a nested `EditorView` in the active cell works in Chromium and WebKit inside
  the shadow root (focus kept, IME composition, outside changes, undo through the main view);
  decision 2026-12-02-table-cells-are-edited-in-a-nested-editor-inside-the-drawn-g. The overlay
  fallback was not needed.

**Reusable pieces** *(convention; the "Lists → tasks" feature reuses them)*:

- **Anchored popover and menu**: app/src/shell/ui/AnchoredPopover.tsx. `AnchoredPopover` (a
  non-modal dialog at an `Anchor`, portalled to the body, placed below or above, Escape gives the
  focus back, a press outside closes it, read by the event's path so presses in the editor's shadow
  root count) and `AnchoredMenu` (the app's one menu, app/src/shell/Menu.tsx `MenuList`, at an
  anchor). Neither knows about tables.
- **Menu component**: `MenuList` gained radio groups among plain actions (`MenuItem.group`) and
  separators (`MenuItem.separator`); existing menus are unchanged.
- **Touch rule**: app/src/shell/ui/touch.ts. `TOUCH_MEDIA` = `(hover: none), (pointer: coarse)`
  (the task rows' rule widened by the proposal's coarse pointer), `useTouch()`, `isTouch()` and
  `onLongPress(element, handler)` (500 ms held still within 10 px; the click after it is
  swallowed). CSS repeats the media query ("The touch rule" in styles.css): controls shown on hover
  show always, with 44 px hit areas.
- **Palette (Mod+K's one field) commands for what is focused or selected**:
  app/src/shell/contextCommands.ts. An owner publishes its commands while they apply
  (`publishContextCommands(owner, commands | null)`); the one field lists them after the app's own,
  in Actions (Shell.tsx `useContextCommands`). Each note editor is one owner (its table commands).
- **Polite announcements**: the note editor's live region (NoteEditor.tsx), fed through
  `TableHooks.announce`; a repeated text is said again.

**Conventions taken where the proposal was silent:**

- A typed character on a focused (navigating) cell starts editing and is added at the end of the
  cell's text; nothing is replaced (spreadsheets replace; this never loses text).
- Leaving a table that starts or ends the note (Escape, or an arrow past its edge) adds an empty
  line there, so the cursor never types into the table's first or last row.
- The palette's table commands are full sentences naming the table ("Insert table row below")
  rather than "Table: Add row below", as the palette's other commands read.
- "Tidy columns" is "Spalten angleichen", "Égaliser les colonnes" and so on: it evens the columns'
  widths in the file, which "align" would confuse with a column's alignment.
- The cell's own editor shows its markup as the cursor's line does (delimiters visible, styled),
  from the main view's specs clipped to the cell; a link chip unfolds at the caret.
- Copying a single focused cell (navigating) copies its text; several selected cells copy as
  tab-separated text; their text is what the grid shows (`\|` as `|`, a link as its text).
- The "+" between rows is at a row's bottom-left, the "+" between columns at a header cell's right
  border; both are pointer handles (`tabindex=-1`), their keyboard equivalents the menus' Insert items.
- A refused op (the table changed meanwhile, asked again once) is announced and writes nothing.
- The table's own menu is on its top-left corner, labelled "Table actions"; row and column menus
  "Row actions" and "Column actions".
