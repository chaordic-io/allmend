---
title: 'Task rows are memoised, the list hands them stable handlers, and the press hold applies only where rows move'
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154, R-3.6.47, R-3.6.14]
tests:
  - app/src/shell/tasks/TaskList.test.tsx (R-3.6.154: a key or a click renders the two rows the selection moves between; a write whose reload changed no row renders no row)
  - app/src/shell/tasks/stableRows.test.ts (unchanged rows and tree rows keep their objects)
  - app/src/shell/tasks/pressHold.test.ts (at a desktop's width a press holds nothing)
  - app/src/test/e2e/perf.e2e.ts (select by click and by key, fold, tick: timed in the release builds)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 12k (product owner 2026-12-03: "highlighting in the task view … a slightly perceptible
lag"). The timing harness measured a click selecting a row at 25–50 ms with about 1,200
components rendered over 9 commits, an arrow key at about 340 components, a fold at 8,273 and a
tick at 5,000–16,000, on the large vault (app/scripts/perfVault.ts). Nothing in app/src was
memoised: the selection lives in TaskList, so every change of it rendered every row in view; and
the narrow-row press hold (R-3.6.47) marked every row on mousedown and again after mouseup at any
width, two more renders of every row per click.

## Decision

- A row is its own memoised component (`TaskListRow`): it renders again only when what it shows
  changes (its task, its place in the tree, selected, held, edited, a drop target, a menu open).
- The list hands every row the same `handlers` object: a ref set after each commit to that
  render's handlers, read only when an event fires, so a row's props stay equal while its events
  still see the list's latest state.
- A reload's unchanged rows keep the objects shown before (`keepSameRows`, compared by key and
  fields), and so do the tree rows (`keepSameTree`); the title link states keep their map when the
  answer is the same. Without this, the core's new row objects after every write made every
  memoised row render again.
- The press hold applies only where the rows' actions move (`(max-width: 767px) and (hover:
  hover)`, the stylesheet's own query); elsewhere a press sets nothing.

Measured (web Chromium, release build): a click selecting a row 26 → 5 ms with 32 components; an
arrow key 8 → 4 ms with 31.

## Alternatives turned down

- **`React.memo` with a comparator that ignores function props:** a row would keep the handlers
  of the render it was last drawn in, and its events would act on stale list state (a drop
  checking an old `dragging`). The ref read at event time has no such gap.
- **`useCallback` for each handler per row:** the handlers close over the row and its index, so
  each row would still get new functions whenever the list's state changed.
- **A selection store outside React (only the two rows subscribe):** fewer renders still, but a
  second state mechanism beside React's for one list; memoised rows already render only the two.
- **Comparing rows field by field without JSON:** the row type has nested fields (marks, parent,
  progress) that change over time; one JSON text per row object, kept in a WeakMap, is simple
  and was cheap enough to vanish in the profile.
