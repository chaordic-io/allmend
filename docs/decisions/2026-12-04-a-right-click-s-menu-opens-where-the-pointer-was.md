---
title: 'A right-click''s menu opens where the pointer was'
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - app/src/shell/ui/menuAtPointer.test.tsx
  - app/src/shell/ui/AnchoredPopover.test.tsx
  - app/src/test/e2e/taskMenus.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "in the task view, the context menu always pops up at the far end
of the task, not where the cursor is." A task row's right-click opened its "…" menu, which hangs
from the "…" button at the row's far end (R-3.6.148, decision
2026-12-03-right-click-opens-the-app-s-own-menus-never-the-web-view-s).

## Decision

SPEC R-3.6.157. Every menu a right-click opens opens at the pointer: task rows, sidebar places,
projects and recent notes, notes-tree rows. It is kept inside the window: moved left at the right
edge, opened above the pointer at the bottom edge, and, where neither below nor above has room,
its bottom at the window's bottom edge (its top never above the top edge). It is placed by the
size it is drawn at, not only an estimate. Opened by the menu key, Shift+F10 or its "…", a menu
stays where it was (below its button or row). Keys, Escape and the focus's return are unchanged.

Built once: `AnchoredMenu` (app/src/shell/ui/AnchoredPopover.tsx) places every such menu, measuring
the drawn menu in a layout effect and moving it before it is painted; `RowMenu` takes the
pointer's point (`at`) and, given one, renders its menu through `AnchoredMenu` (portalled, fixed)
with the row menu's look; the notes tree's menu moved from its own unclamped `left`/`top` to
`AnchoredMenu`. The sidebar places and recent notes already opened at the pointer
(`useItemMenu`); they gain the drawn-size placement.

## Alternatives turned down

- Open to the pointer's left at the right edge (a mirror, as some desktop menus do): the shift
  keeps the menu under the pointer and is what `AnchoredPopover` already does for popovers;
  marked assumed in the spec, the owner can still choose the mirror.
- Open every menu at the pointer, the "…" button's too: a click on "…" has a natural anchor (the
  button), and a keyboard-opened menu has no pointer; only right-click changes.
- Keep a task row's right-click menu at the row's end and move only the others: that is the
  behaviour the owner reported.

## Conventions taken during the build

- The menu's top-left corner sits 4 px below the pointer (the anchored menus' gap), so the pointer
  never covers its first item.
- A row menu opened at the pointer keeps the row menu's look (`row-menu__list row-menu__list--at`),
  so the task "…" menu looks the same whichever way it opened.
