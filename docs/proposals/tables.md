---
title: Tables — GitHub-style pipe tables, parsed by the core and drawn in the live view
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-28
area: [format, ux]
decisions: [2026-11-28-morning-answers-notes-tree-projects-agents-md-print-licences, 2026-11-28-second-morning-answers-attachments-capture-history-vault-purge-tables, 2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the user's
> call. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

Morning question 4 of the overnight run: "Tables: the core doesn't parse them; rendering needs a
format decision." Recommended: a proposal on GitHub-style pipe tables, rendered in the live view.
Product owner, 2026-11-28: "Take recommendations on all."

## Summary

- **Format:** GitHub Flavored Markdown pipe tables, as written by people, agents and every other
  markdown tool; nothing of our own. The file stays the source of truth, written as typed.
- **Core:** the parse reports a table block (its span, its rows and cells with their spans, the
  column alignments), so the live view, print and agents read one parse (CLAUDE.md "one
  implementation of the format").
- **Live view:** off the cursor, a table draws as a grid; on any of its lines it shows its source,
  as quotes and code blocks do today (R-3.6.53). Editing is in the text: no grid editor in step 1.
- **Print:** tables print as grids (R-3.6.52).
- **Tasks in tables:** a `- [ ]` can't be inside a table cell in GFM, so tables never hold tasks.
- **Effort:** about half a day in 3 steps (§6).

## Assumptions

None beyond §Q.

## Purpose fit

Section 0: notes people and agents both write. Agents write pipe tables constantly (comparisons,
status summaries); today they show as rows of pipes. No non-goal is touched (our own format, but
the GFM table syntax is the common one, so nothing is invented).

## 1. Current state

- crates/vault-core/src/format/mod.rs:566 parses with `Options::ENABLE_STRIKETHROUGH` only, so a
  pipe table is paragraphs of text; the live view (app/src/shell/editor/specs.ts, livePreview.ts)
  draws it as plain lines; print likewise.
- Code blocks, quotes and rules already go core → specs → live view (decision
  2026-11-27-the-live-view-renders-quotes-rules-and-code-blocks), the path tables would take.

## 2. Requirements and sources

- GitHub Flavored Markdown spec, section 4.10 "Tables (extension)", https://github.github.com/gfm/#tables-extension-
  *(verify)*: a header row, a delimiter row (`---`, `:---`, `---:`, `:---:` for alignment), body
  rows; leading and trailing pipes optional; `\|` escapes a pipe in a cell; inline markup in cells.
- pulldown-cmark's `Options::ENABLE_TABLES` implements it *(verify against the pinned version)*.

## 3. Design

- **Parse (R-3.1.64's blocks):** a `table` block with `span` (line-aligned, as other blocks),
  `alignments`, and `rows`, each with `cells` and each cell's text span; inline styles in cells as
  elsewhere. Round trip unchanged: the core never rewrites a table (minimal writes).
- **Live view:** a block widget replacing the lines while the cursor is outside, columns aligned as
  the delimiter row says, inline markup drawn; a click on a cell puts the cursor in that cell's
  text. Wide tables scroll inside the note, never the page sideways *(convention)*.
- **Toolbar:** an "Insert table" action writing a 2×2 skeleton *(§Q2)*.
- **Print:** a grid, header row repeated on each printed page *(convention)*.
- **Agents:** the guide's formatting part mentions pipe tables (in the build step that adds them).

## 4. Options considered

- **A table editor (grid UI writing the markdown):** later, if editing in the text proves painful;
  it needs a writer that keeps the user's spacing, which is the hard part.
- **Our own table syntax:** turned down: agents and other tools write GFM already.
- **Leave tables as text:** turned down by the answer to morning question 9.

## 5. Tests and verification

- Property: parse then write leaves a table byte for byte; every cell's span lies inside its row's
  line; a table never yields a task.
- Golden cases from the GFM spec's table examples *(verify)*; CRLF; escaped pipes; ragged rows.
- App: the widget off-cursor, source on-cursor, a click into a cell; print; e2e journey.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Core: `ENABLE_TABLES`, the `table` block in the parse, property and golden tests; spec R-3.1.64 | ~1.5 h |
| 2 | Live view widget and print grid; "Insert table" if §Q2 says so | ~2 h |
| 3 | Agent guide line; e2e journey; spec 06 | ~0.5 h |

## Q. Questions for the user

1. **Accept pipe tables as designed (draw off the cursor, edit as text)?** Options: (a) yes
   *(recommended)*; (b) also a grid editor now (about a day more).
2. **An "Insert table" button in the toolbar?** Options: (a) yes, a 2×2 skeleton *(recommended)*;
   (b) no, typed only.
3. **Where in the queue?** Options: (a) after statuses + priority *(recommended: small, and agents
   write tables today)*; (b) after version history.

## Q-a. Answers

§Q1 (a), §Q2 (a) "Insert table", §Q3 (a) after statuses + priority (product owner, 2026-11-28: "Take your
recommendations. I want tables yes.").

## Built

Built 2026-11-29 (step 3b), in one step instead of three:

- **Core** (crates/vault-core/src/format/mod.rs): `Options::ENABLE_TABLES`; a `table` block in
  `blocks` with `alignments`, `rows` (line, span, one trimmed cell span per column) and `escapes`
  (R-3.1.64, R-3.1.69). A table on a list item's marker line is no block, and `[[Note\|text]]` in a
  cell is no link (both assumed 2026-11-29, in R-3.1.69). Golden corpus `tables.md` (the GFM
  examples and our edge cases), unit tests, properties (round trip, cells inside their row's line,
  no task in a table) and an index test.
- **Bridges:** the WASM and desktop bridges pass the parse through as it is; tests pin a table
  coming across (crates/vault-wasm/js/test/wasm.test.ts, app/src-tauri/tests/core_bridge.rs).
- **Live view and print** (R-3.6.65): a grid widget off the cursor's lines, source on them, a click
  mapped into the cell's text (decision 2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts),
  scrolling inside the note; print draws the same grid with its header row repeated per page.
- **Toolbar** (R-3.6.66): "Insert table", an empty two-column skeleton (an assumption, marked in R-3.6.66); catalogue key
  `format.table` in all 12 locales.
- **Agents:** the AGENTS.md block says pipe tables are supported (guide version 6); docs/spec/01
  and 06 describe tables.

### Verified against the primary sources

- GFM spec 0.29-gfm section 4.10 (cmark-gfm's test/spec.txt): examples 198 to 205 are golden
  cases (crates/vault-core/src/format/tests.rs `r_3_1_69_the_gfm_spec_table_examples`, and
  tests/format/golden/tables.md); all match: alignment colons, optional outer pipes, `\|` in a
  cell, a code span and strong text, the table broken by a quote and by a blank line with a
  pipeless line as a row, a header and delimiter row of unequal cells being no table, short rows
  padded and long ones cut, a header-only table.
- pulldown-cmark 0.13.6 (the pinned version, src/firstpass.rs and src/scanners.rs): a header row
  is a paragraph's first line with a pipe, and only one starting with `|` interrupts a paragraph
  (cmark-gfm also splits a paragraph's last line off as the header: a divergence we keep, written
  into R-3.1.69; the GFM spec's examples don't cover it); the delimiter row needs
  a pipe and a `-` and only ` :-|`, so `Title` over `---` stays a setext heading and `***` a rule;
  body rows end at a blank line or anything that interrupts a paragraph; `\|` and `\\|` drop their
  backslashes in the first pass (inside code spans too); missing cells are empty events after the
  row's line break (we clamp them to the line's end); excess cells give no events.
- Enabling tables changed no existing golden or property expectation: the vault-core tests all
  passed with `ENABLE_TABLES` alone before any table code. What it does change, by GFM's reading
  of text that is a table: a line after a table that starts a list is a list item (`2. [ ] x`
  after a table is a task, where after a paragraph it was lazy text), and text in cells past the
  last column is not read for links and tags.

