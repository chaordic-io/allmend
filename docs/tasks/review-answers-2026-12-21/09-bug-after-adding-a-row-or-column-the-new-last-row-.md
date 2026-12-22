---
title: 'Bug: after adding a row or column, the new last row and column of a table can''t be clicked into'
proposal: docs/proposals/review-answers-2026-12-21.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/editor, app/src/test/e2e, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [app/src/shell/editor/tableEditor.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Reported by the product owner, 2026-12-21: "in the visual editor of tables, it seems when cursor is
outside table, it is not possible to click into the last row, nor last column of a table to edit. I
have this after creating a 3x3 table, then adding a row and a column (could also be the column/row
add?)"

Likely cause (check it first): `TableWidget.toDOM` (app/src/shell/editor/tableGrid.ts, around line 245)
attaches the container's `mousedown` listener once, calling `this.onMouseDown` on the widget that made
the DOM. When a row or column is added, CodeMirror reuses the DOM through `updateDOM` on the new widget,
which redraws the cells (`fill`), but the listener still calls the old widget, whose `spec` has the old
size: `this.spec.rows[r]?.[c]` is `undefined` for the new last row and column, so the click opens no
cell. Fix it so every listener reaches the widget currently drawn in that container (for example a
`WeakMap` from container to widget, set in `toDOM` and `updateDOM`), and check the other closures made
once in `toDOM` or kept by `fill`'s in-place update (cell handles, menus) for the same stale `this`.

Done: a regression test in tableEditor.test.tsx that fails without the fix (a 3×3 table, add a row and
a column by the edge handles and by the menus, then click a cell of the new last row and of the new
last column with the cursor outside the table: its cell editor opens), and if the e2e table suite
(app/src/test/e2e/tables.e2e.ts) can show it, the same journey there.


## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
