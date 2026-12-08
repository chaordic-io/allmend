---
title: The core writes pipe tables through table ops, padding only where every line is rewritten
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.1"]                # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/format/table_edit/tests.rs
  - crates/vault-core/tests/format/table_props.rs
  - crates/vault-core/fuzz/fuzz_targets/table_edit.rs
  - crates/vault-core/src/session/tests.rs
  - crates/vault-wasm/js/test/wasm.test.ts
  - app/src-tauri/tests/core_bridge.rs
  - app/src/core/tauri.test.ts
  - app/src/core/wasm.test.ts
  - app/src/test/coreParse.test.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner on 2026-12-01: "currently adding/editing a markdown table is pretty bare bones.
Is there any way of making it nicer?", then "How about visual editing of tables, visual table in
place, "add column", "add row" actions somehow, when adding a table, select how many rows and
columns to start with?", and "This is the right shape. Pre-release." (docs/proposals/visual-tables.md,
accepted). The grid needs something that writes table syntax; until now the core never rewrote a
table (R-3.1.69 as it stood), and two earlier documents had turned a writer down for costing
minimal writes (docs/proposals/tables.md §4; decision
2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts). The proposal's step 2 builds
the core half; its §Q2, §Q3 and §Q8 are unanswered and built on their recommended answers.

## Decision

- `vault_core::format::table_edit`: `TableOp` (`set_cell`, `insert_row`, `delete_row`, `move_row`,
  `insert_column`, `delete_column`, `move_column`, `align`, `tidy`, `fill`), `edit_table(text,
  table_line, op) -> TableEdit { span, insert, caret }` and `new_table(columns, rows)`, pure
  functions over the note's text. Exposed as `session::edit_table` / `new_table`, the WASM
  `editTable` / `newTable`, the desktop `core_edit_table` / `core_new_table`, and
  `CoreApi.editTable` / `newTable`. Not MCP or CLI tools (§Q8 (a), assumed 2026-12-02, confirmed by the owner 2026-12-08).
- One replacement over the smallest run of whole lines that changes, every byte outside it as it
  was (R-3.1.25). The parse locates the table and its cells; the ops split each line at its
  unescaped pipes and refuse a table whose pipes and the parse's cells disagree. Every edit is
  applied, parsed again and checked to read back as the table on the same line with the intended
  cells and alignments before it is returned; a cell op whose in-place write would not read back
  (a list marker at the start of a row without outer pipes, a trailing `\` before a pipe) is written
  as the whole row instead, and anything that still would not read back is refused
  (`Unrepresentable`).
- Padding policy (§Q2 (a), assumed 2026-12-02, confirmed by the owner 2026-12-08): an op that rewrites every line (a
  column op, `tidy`, a `fill` that adds columns, a new table) pads each column to its widest cell
  (display width, at least three); a cell or row op pads only the row it writes, to the columns'
  width when the table is aligned, with single spaces otherwise; a cell wider than its column gets
  one space each side and the other rows stay as they are.
- The header row is never deleted or moved (§Q3 (a), assumed 2026-12-02, confirmed by the owner 2026-12-08); the last
  column is never deleted; refusals are `FormatError::InvalidTable` naming the field, `invalid`
  across the bridges.

## Alternatives turned down

- **Table ops in TypeScript, in the app.** No bridge round trip, but a second writer of table syntax
  beside the core (CLAUDE.md "one implementation of the format", E12). The core is a synchronous
  call in the web build and a fast IPC call on desktop, and typing in a cell doesn't go through it.
- **Pad every row on every edit (§Q2 (b)).** The raw markdown always lines up, but one widened cell
  rewrites every row: history diffs become the whole table, and any concurrent edit to the table
  conflicts on every line (R-3.1.25 in spirit, R-3.4.13). "Tidy columns" gives that result on
  request.
- **Never pad (§Q2 (c)).** Simplest, but the raw markdown never lines up as other editors and agents
  write it, and a new table would be `| | |`.
- **`@tgrosinger/md-advanced-tables`** (the formatter Obsidian's table plugin used): a text-level
  formatter in JavaScript, not a grid model, and a second markdown writer.
- **Rewriting a cell op's row whole always.** Simpler, but an agent's `|a|b|` would turn into
  `| a | b |` on the first edit, a change the user didn't ask for; only the cell's text changes in a
  table whose pipes don't line up.

## Conventions taken during the build

- "Aligned" means: every line has leading and trailing pipes, every row is complete, every cell
  slot has at least one space on each side, and the pipes sit at the same display columns on every
  line (header, delimiter, body). A row written into an aligned table is padded to the slot widths
  the table already has (its widest-cell width may be smaller when someone padded wider by hand),
  so it lines up exactly.
- Cells are left-justified when padded, whatever the column's alignment.
- A delimiter cell keeps its length on `align` when three or more long, else becomes three; a longer
  cell takes its room from the spaces after it, one kept.
- A new line takes the indentation and `>` markers of the line above it and ends as the header row
  does; extra cells past the last column stay as the row's tail, written after the read cells.
- `move_row` reorders the lines' bytes and keeps the terminators in place; `move_column` onto itself
  and an op that changes nothing return an empty replacement.
- `fill` rows given empty leave their row as it was; the caret goes to the bottom-right of the
  filled block. A `fill` with no cell at all is refused.
- At most 1,000 columns (`MAX_TABLE_SIZE`), a sanity bound; the size picker's own limits are the
  app's.
- A table in a block quote is reported by the parse (checked by a golden test), so the ops keep each
  line's `> ` rather than refusing it.
