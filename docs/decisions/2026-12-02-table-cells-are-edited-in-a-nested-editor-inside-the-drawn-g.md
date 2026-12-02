---
title: Table cells are edited in a nested editor inside the drawn grid
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - app/src/shell/editor/tableGrid.test.ts
  - app/src/shell/editor/tableEditor.test.tsx
  - app/src/test/e2e/tables.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/visual-tables.md, accepted by the product owner on 2026-12-01 ("This is the right
shape. Pre-release."). Its §3.2 puts a small CodeMirror `EditorView` in the active cell of the drawn
table and names an overlay editor as the fallback; §6 step 1 is a spike that decides between them,
left to the building agent (main session, 2026-12-02: "decide it yourself on the evidence").

## Decision

- **A nested `EditorView` in the active cell** (one at a time), inside the table widget's own DOM
  (R-3.6.65). Its document is the cell's source text. Every change in it is dispatched to the main
  view as the same change at the cell's offset (`userEvent` kept), so the main document stays the
  one truth: saving, the other panes (R-3.6.109), undo and history work as for typing. An outside
  change to the cell's text (an agent, the other pane, undo) is put into the nested editor, its
  caret clamped.
- **`TableWidget.updateDOM`** patches the other cells in place and leaves the active cell's
  editor alone, so a re-parse (a new widget instance with a new key) never rebuilds the grid's DOM.
- The nested editor gets the main view's `root` (the editor's shadow root, decision
  2026-11-25-editor-in-a-shadow-root), has no history of its own (Mod+Z runs the main view's
  undo) and its own keymap for the table keys (R-3.6.65's key table).

**Evidence (the spike, 2026-12-02, a scratch page bundling the app's CodeMirror 6.43 with a shadow
root, a replaced block widget with `updateDOM`, a re-parse every 50 ms, driven by Playwright in
Chromium and WebKit):** across a click into a cell, four typed characters, an outside change before
the table and inside the cell, more typing, a Japanese IME composition (Chromium, CDP
`imeSetComposition` then `insertText`: 日本 landed once, in place), Mod+Z and Escape, the grid's DOM
was built once (`toDOM` 1, `updateDOM` 26), the nested editor was made once, kept the focus
(`activeElement` its content, the main view not focused) until Escape, followed the outside change,
and the main view's undo took the typing back in both. CodeMirror ignores the nested editor's
events, mutations and selection for the main view by design (`eventBelongsToEditor`,
`readMutation` skip widget tiles; `onSelectionChange` reads only its own `contentDOM`'s focus).

## Alternatives turned down

- **An overlay editor positioned over the cell, outside the widget** (§3.2's fallback): needed only
  if the nested view could not live in the replaced block. It can, and an overlay has to follow
  the cell's position on every scroll, wrap and resize, and sits outside the grid for screen
  readers.
- **A `contenteditable` grid, or an editor in every cell** (§4): memory and focus handling per
  cell; slow on large tables.
- **The main cursor in the table's source lines** (R-3.6.65 before this change): shows the pipes
  while editing, the owner's complaint.

## Conventions taken during the build

- The nested editor shows the cell's markup as the main editor shows the cursor's line: syntax
  visible, styled by the same specs clipped to the cell.
