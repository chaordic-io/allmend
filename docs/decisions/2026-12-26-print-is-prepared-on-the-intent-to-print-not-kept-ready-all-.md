---
title: 'Print is prepared on the intent to print, not kept ready all the time'
date: 2026-12-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [docs/SPEC.md R-3.6.52]
tests: [app/src/shell/print/print.test.tsx, app/src/test/e2e/print.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: open-vaults-and-unknown-projects/07
---

## Trigger

The product owner, 2026-12-26: "print/pdf works in browser after warning" (iPad Safari), and chose
"Print straight away where possible" (docs/proposals/open-vaults-and-unknown-projects.md, task 07).
Safari asks before printing when `window.print()` isn't called from the user's tap; the print
awaited the print view's preparation and its images first.

## Decision

The print view is prepared on the intent to print: pointer over, pointer down or focus on a
note's or a list's "…" menu, focus in the command palette, and Mod pressed alone (before the P of
Mod+P). It stays mounted, hidden, while it is current (the same printable; for a note the same
`version()`: its text, the chips' link states, the remote images loaded). A print whose view is
current and loaded calls `window.print()` within the tap or key press; otherwise a bar says
"Getting the print ready…", then "Ready to print" with Print, whose tap prints. Measured in the
built app: a note prepared and loaded 1–12 ms after Mod in Chromium and WebKit. The print view
takes the paper only while `data-printing` is set, so the browser's own Print never prints the
hidden view.

## Alternatives turned down

- Keeping the print view ready all the time: renders each note a second time (with its diagrams)
  on every open and typing pause for people who never print, and updates React from background
  timers in every test.
- Always a second tap: one tap more on every platform; the owner chose straight away where
  possible.
