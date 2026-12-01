---
title: 'On macOS Cmd+W closes the active tab, and the window only when one tab is left'
date: 2026-12-01
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.109]                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---
## Trigger

Tabs and split view (notes round, step 7) give `Mod-W` to closing the shown tab on the desktop. On
macOS the desktop shell's default app menu (Tauri's `Menu::default`) has "Close Window" on Cmd+W,
and a native menu's key takes it before the page, so Cmd+W closed the window, not the tab (an open
question in docs/proposals/notes-round.md step 7 and R-3.6.109). Recommended: as browsers and VS
Code do, Cmd+W closes the active tab, and the window only when one tab is left. Product owner,
2026-12-01: "Command+W: agreed."

## Decision

On macOS the app's menu carries its own "Close Tab" item on Cmd+W, which tells the page to close
the shown tab; with one tab left it closes the window (as the window's close button does). The
window keeps "Close Window" in the menu without that key (Shift+Cmd+W, as browsers have it).
On Linux and Windows `Ctrl-W` keeps R-3.6.109's rule (closing the last tab leaves one tab showing
Today): closing the only window there quits the app, which this answer did not cover.

## Alternatives turned down

- Leave Tauri's default menu (Cmd+W closes the window, tabs close by their button, Delete or the
  command): the owner agreed to the recommendation instead.
- A menu without "Close Window" at all: windows would lose the standard item.

## Where

R-3.6.109 (tab shortcuts); app/src-tauri (the macOS menu); the build follows the insights commit.
