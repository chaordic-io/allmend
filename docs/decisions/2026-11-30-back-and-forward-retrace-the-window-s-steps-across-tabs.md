---
title: Back and forward retrace the window's steps across tabs
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.110, R-3.6.2]
tests:
  - app/src/shell/layout/layout.test.ts (an address made for an open tab shows in that tab; any other in the active tab)
  - app/src/shell/layout/Workspace.test.tsx (Back returns to the tab a step was made in; the address at start opens in the active tab)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's step 7 (docs/proposals/notes-round.md §Q26 (a), §3.7 "Routing"): the address
stays the active tab's route, and "Back and forward move within the active tab (as a browser tab
does)". The step's brief asked for back and forward to "behave sensibly (decide, record it)". The
app has one address bar and one browser history for all its tabs.

## Decision

- **The address is the active tab's route** (R-3.6.110). Every way the app navigates already sets
  the address (`location.hash`), so a followed link, the sidebar or a `#/notes/<path>` address
  opens in the shown tab without any of them changing.
- **Each step is a history entry marked with its tab** (`history.state.allmendTab`): following a
  link, showing another tab, opening one. The app marks an entry the browser made (a link) with the
  active tab when it lands, and pushes its own entry when the active tab or its place changes.
- **Back and Forward retrace those steps**: an entry made in a tab that is still open shows its
  place in that tab again and makes the tab (and its pane) active; an entry of a closed tab, or one
  not made by the app, opens in the active tab. So Back after showing another tab returns to the
  tab before, and Back after following a link in a tab returns that tab to where it was.
- **At start** an address that names a place opens in the restored layout's active tab; one that
  names none (an empty address) shows the restored layout, whose active tab then gives the address,
  replacing the entry the app was opened at.

## Alternatives turned down

- **A history per tab, as browser tabs have**: one browser history serves all of the app's tabs; to
  give each its own, the app would have to rewrite the browser's history on every tab switch
  (`history.go` round trips), which the browser's own Back button and the desktop webview don't
  follow reliably, and Back would stop at a tab's first entry while the browser still had more.
- **Tab switches leaving no history entry**: Back after a switch would then change the shown tab to
  the previous tab's older place, which reads as the tab having navigated by itself.
- **An address naming the whole layout** (§Q26 (b)): shareable layouts are not asked for, and every
  existing link and the CLI's `--gui` would change.
