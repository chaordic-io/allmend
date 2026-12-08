---
title: 'One search field for search, quick open and commands; the notes tree filters by typing'
date: 2026-11-29
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]
spec: [R-3.6.1, R-3.6.3, R-3.6.11, R-3.6.41, R-3.6.54, R-3.6.55]
tests:
  - app/src/shell/search/Search.test.tsx "R-3.6.54: the one field"
  - app/src/shell/search/readField.test.ts
  - app/src/shell/notes/NotesTree.test.tsx "R-3.6.41: the tree filters by typing"
  - app/src/shell/notes/TreeFilter.test.ts
  - app/src/shell/Shell.test.tsx "the top bar's magnifying glass opens the one field"
  - app/src/test/e2e/search.e2e.ts, app/src/test/e2e/shell.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-29: "Two UI things: Commands, search, and filter notes, when on filter kind of
all look the same. Not sure if filter is superfluous? Same thing, in more compact view with sidebar
gone, we have a magnifying glass in the corner, which I read as "search", but it is in fact
commands. Any thoughts on how to make this nicer, more obvious?" After the proposal below: "Do
this, I think it's an improvement."

## Decision

1. **One field** at the top of the sidebar, "Search or type a command" (Ctrl/Cmd+K), replacing the
   separate Commands and Search fields: typing lists notes and tasks first (today's quick open),
   then matching commands; a leading `>` lists commands only; the last row is always "Search
   everywhere for “…”", which opens the search page (Ctrl+Shift+F still opens it directly; Ctrl+O
   keeps working as quick open).
2. **No "Filter notes" box:** the notes tree filters by typing while it has focus, showing a
   "Filtering: …" chip with a clear button; a filter icon in the Notes header does the same for
   pointer users.
3. **Narrow windows:** the magnifying glass opens the same one field.

## Alternatives turned down

- Keep three fields and restyle them apart: still three ways to find things.
- Drop tree filtering entirely: it is the one thing search doesn't do (narrow the tree in place),
  useful in big vaults.
- A separate ⌘ button for commands beside the search field: offered; the product owner took the
  single field.

## How it was built

- **The field is a dialog.** The sidebar's field is drawn as a search field and opens the same
  dialog Mod+K opens (as the Commands field did), so the typing goes to one combobox, and the
  narrow layout's magnifying glass opens the same dialog over the page. Mod+O opens it too:
  quick open is this field, with its recent notes while it is empty (SPEC R-3.6.54). "Open note…"
  left the commands (it would open the field it is listed in); "Search" stays, with its shortcut.
- **Tasks in the field** are the open ones (as the search page starts at To do), at most 5 after
  at most 10 notes; Enter on a task opens its note at its line, the one place a task can be
  addressed (assumed 2026-11-29, confirmed by the owner 2026-12-08; the search page opens its details).
- **Typing in the tree** moves into the chip's own field (a real field: IME, Backspace, selection
  work as in any field). The tree's keys are none of them printable, so nothing clashes; `q`
  (quick capture outside fields) types into the filter on a row, as it would in a field
  (assumed 2026-11-29, confirmed by the owner 2026-12-08). A project's Notes tab gets the same, its chip in the
  tree's bar.
