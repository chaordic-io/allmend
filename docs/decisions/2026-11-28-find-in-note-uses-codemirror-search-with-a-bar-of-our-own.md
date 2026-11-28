---
title: Find in note uses @codemirror/search with a bar of our own
date: 2026-11-28
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6 R-3.6.56", "3.6 R-3.6.54", "3.6 R-3.6.55"]
tests: ["app/src/shell/editor/findPanel.test.tsx", "app/src/shell/search/Search.test.tsx", "app/src/test/e2e/search.e2e.ts"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Search step 1 (docs/proposals/search-and-rag.md) builds find and replace in the open note
(R-3.6.56): "a bar above the text with the find field, match count, previous and next, match case,
whole word, and replace and replace all ... *(convention: CodeMirror's search panel, localised)*".

## Decision

- `@codemirror/search` 6.7.2 (MIT, Marijn Haverbeke; its only dependency, `crelt`, was already in
  the tree through `@codemirror/autocomplete`) is pinned exactly in app/package.json. 6.7.3 was
  three days old when this was decided, so the build uses the release before it.
- Its search state and commands do the work: `findNext`, `findPrevious`, `replaceNext` and
  `replaceAll` dispatch ordinary transactions, so a replacement is undone with the editor's undo
  and saved through the editor's normal change path, like typing.
- The bar is our own panel (`createPanel`, app/src/shell/editor/findPanel.ts), not CodeMirror's
  default one, because the default has no match count, which R-3.6.56 asks for. It shows only what
  the rule lists: find, the count, previous, next, match case, whole word, replace, replace all and
  close. No regexp toggle and no "select all matches". Its words, and CodeMirror's own screen
  reader announcements ("current match", "replaced $ matches"), come from the catalogues through
  `EditorState.phrases`. The count uses the catalogue's plural rules.
- The keys are CodeMirror's find keys only: Mod+F, F3 and Mod+G (Shift for previous), and Escape.
  Its "go to line" (Mod+Alt+G) and "select next occurrence" (Mod+D) are not bound. Mod+F anywhere
  on an open note's page (outside a dialog) opens the bar; elsewhere it is the browser's find.

## Alternatives turned down

- CodeMirror's default panel: it has no match count, and its regexp and "all" controls are not in
  R-3.6.56.
- A find bar in React outside the editor: it would duplicate CodeMirror's search state and
  highlighting, and would have to keep a second copy of the query in step with the editor.

## Conventions taken during the build

- Quick open (R-3.6.54): with the field empty, the recent notes are the Notes tab's "Recent"
  (app/src/shell/notes/recent.ts, the last 5 notes opened on this device), then the other notes in
  `listNotes` order, 20 in all. `Mod+Enter` opens the note as Enter does, because the app has one
  note pane (split view is listed under "Later" in 06).
- The search page keeps its text in the address (`#/search?q=…`, replaced in place rather than
  added to history). Its other filters are not kept; the status choice is remembered like a list's
  (R-3.6.45, list key `search`), with "To do" as the default. It asks for 50 hits.
- The sidebar's search field opens the search page with its text when Enter is pressed. It does
  not search as you type.
- "Save as view" saves only the field's text (R-3.6.55), not the kind, folder or status filters.
  It writes to the vault the vault filter names, else the first open vault, then opens the new view.
