---
title: 'One search field for search, quick open and commands; the notes tree filters by typing'
date: 2026-11-29
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]
spec: []
tests: []                    # the tests that pin it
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
