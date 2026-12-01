---
title: The tab layout is per-device UI state in local storage
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.107, R-3.6.108, R-3.6.111]
tests:
  - app/src/shell/layout/layout.test.ts (any sequence of actions keeps the invariants and survives storage unchanged; the stored layout read back)
  - app/src/shell/layout/Workspace.test.tsx (comes back after a restart; a note gone since is dropped)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The notes round's step 7, tabs and split view (docs/proposals/notes-round.md §3.7, §Q24 (a), built
as an assumption under the owner's autonomous rule). The proposal says the layout is per-device UI
state kept "in app storage (`deviceSettings`, as Recent and the sidebar tab, R-3.6.1)"; how it is
held while the app runs and how it is stored was left to the build.

## Decision

- **One pure model, one store.** `app/src/shell/layout/layout.ts` holds the layout as plain data
  (one or two panes, each with its tabs and its shown tab, the active pane, the divider, an id
  counter) and every change as a pure function (open, beside, close, move, cycle, split or join,
  follow an address, retarget after a rename). The shell holds it in React state
  (`useLayoutModel`, `app/src/shell/layout/useLayout.tsx`); nothing else keeps a copy.
- **Stored as addresses, in local storage under `layout`**, through `deviceSettings` (no vault
  file, never synced). A tab is stored as its route's address (`formatHash`) and read back with the
  one route parser (`parseHash`), so a stored tab is exactly a place the address bar could hold; a
  tab whose address no longer parses is dropped, as is a pane left empty, and anything malformed
  starts the app on one tab. Restored note tabs are checked once the vaults are open; a note gone
  or a vault no longer open drops its tab.
- **One tab alone is not restored**: the app then opens on Today or the address's place, as R-3.6.2
  always had it; only a layout of two or more tabs comes back.
- **Only the shown tab of each pane is drawn**; an inactive tab is its route and its note's cursor
  line, nothing more, so many tabs cost no memory.
- **Phones keep the panes**: below 768 px only the active pane's shown tab is drawn and the tabs
  are listed in the one field, but the second pane is kept, so a wider window shows the split again.

## Alternatives turned down

- **A layout file in the vault**: it would sync one device's window layout to a phone and churn
  history on every tab switch (the proposal's §4 already turned it down).
- **Storing routes as objects**: a second, unchecked shape of a route on disk; the address is
  already the one serialised form every route has.
- **A module-level store** (as the print registry was): it would outlive the shell between tests
  and between two shells, and hide changes from React.
- **Closing the second pane into a tab on phones** (the proposal's wording): it destroys the user's
  split on a window resize or a rotated tablet; keeping it costs nothing.

## Conventions taken during the build

- Ids are `p<n>` and `t<n>` from one counter kept with the layout; the first layout is `p1`, `t2`.
- The divider is the left pane's share, clamped to 20–80 %, moved 5 % per arrow key.
- Split needs a window at least 1,360 px wide (1,100 px beside the 260 px sidebar).
