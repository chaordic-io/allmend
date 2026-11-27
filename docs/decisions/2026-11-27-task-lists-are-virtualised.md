---
title: Task lists are virtualised
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                     # the docs/SPEC.md section(s)
tests: ["app/src/shell/tasks/TaskList.test.tsx: R-3.6.14: a long list renders only the rows in view", "app/src/shell/tasks/virtual.test.ts"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 12 (app-ui): "Task lists render every row with no virtualisation or limit, so a broad
view of a 50,000-task vault freezes the UI." The product owner answered "Take the recommendation" on
2026-11-27: virtualise the list (fall back to "Show more" with 200 rows if fixed row heights are not
acceptable), keeping keyboard navigation over the whole list and the R-3.6.30 group headings.

## Decision

A task list of more than 200 items (rows and group headings) renders only the items in and near the
visible band of its scroll container, with spacers for the rest. Row heights are not fixed: each item
is measured once rendered (and when it resizes), with an estimate until then, so no "Show more"
fallback is needed. The selected row is always rendered, so the listbox's `aria-activedescendant`
always exists; `j`/`k` move over the whole list and scroll the selection into view. Every option
carries `aria-setsize` and `aria-posinset`. Shorter lists render every row as before.

The virtualiser is written in the app (`app/src/shell/tasks/virtual.ts` for the arithmetic,
`useVirtualList.ts` for measuring and scrolling), with no new dependency: it is about a hundred lines,
and the list's needs (headings between rows, a pinned selected row) would need adapting a generic
library anyway (E6: dependencies are liabilities).

## Alternatives turned down

- Render every row (the UI freezes on long lists).
- Render the first 200 rows with "Show more": the keys could not reach the rest without clicking.
- A virtualiser library (react-window, TanStack Virtual): a dependency for a small piece of code.
