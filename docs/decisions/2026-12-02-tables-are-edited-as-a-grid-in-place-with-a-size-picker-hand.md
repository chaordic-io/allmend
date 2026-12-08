---
title: 'Tables are edited as a grid in place, with a size picker, handles and menus'
date: 2026-12-02
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - app/src/shell/editor/tableGrid.test.ts
  - app/src/shell/editor/table.test.ts
  - app/src/shell/editor/tableClipboard.test.ts
  - app/src/shell/editor/tableEditor.test.tsx
  - app/src/shell/editor/TableSizePicker.test.tsx
  - app/src/shell/ui/AnchoredPopover.test.tsx
  - app/src/shell/editor/FormatToolbar.test.tsx
  - app/src/test/e2e/tables.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-01: "One thing that is not very nice visually though: currently
adding/editing a markdown table is pretty bare bones. Is there any way of making it nicer?", then
"How about visual editing of tables, visual table in place, "add column", "add row" actions
somehow, when adding a table, select how many rows and columns to start with?", and on the design
written up in docs/proposals/visual-tables.md: "This is the right shape. Pre-release."

## Decision

- A pipe table stays drawn as a grid wherever the cursor is, and its cells are edited in place
  (SPEC R-3.6.65). Its source shows only in Source mode or for the one table switched to "Edit as
  text" until the cursor leaves it.
- "Insert table" (toolbar and "/" menu) opens a size picker (R-3.6.66).
- "+" handles on the edges and between rows and columns; a "⋯" menu per row, per column and for the
  table; spreadsheet keys; paste of cells from a spreadsheet or a web page; the table's actions in
  the command palette while a cell is focused (R-3.6.65).
- The file stays a standard GFM pipe table, changed by the core's table ops (R-3.1.69).

The proposal's detail questions (§Q1–§Q9) were not answered; they are built on their recommended
answers and marked in the spec "(assumed 2026-12-02, confirmed by the owner 2026-12-08)" (main session's instruction,
2026-12-02): §Q1 (a) an 8 × 8 picker grid and fields to 20 × 100; §Q2 (a) padding only where an op
rewrites every line; §Q3 (a) the header row always there; §Q4 (a) Enter moves down a cell; §Q5 (a)
HTML and tab-separated cells paste as text only; §Q6 (a) typing undoes in bursts, each structural
action is one step; §Q7 (a) a conflict inside a table goes after it; §Q8 (a) no MCP or CLI table
tools; §Q9 (a) handles always shown on touch screens, long press for the row menu.

## Alternatives turned down

- Text editing only, as before (docs/proposals/tables.md §4; decision
  2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts): the owner finds it bare
  bones; the reason it was turned down (a writer costs minimal writes) is met by the padding policy.
- A table syntax of our own, a third-party table editor, a whole-grid `contenteditable`: see the
  proposal's §4.
