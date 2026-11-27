---
title: Drag-to-reorder only in task lists that show file order
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                     # the docs/SPEC.md section(s)
tests: ["app/src/shell/tasks/TaskList.test.tsx: R-3.6.16: drag to reorder"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 35 (app-ui-tasks): "Dragging in a sorted or grouped list moves the line in the file,
but the list order does not change." In Upcoming or By project a drop moved the markdown line (maybe
into another note) and the refreshed list put the task back in date order. The product owner answered
"Take the recommendation" on 2026-11-27: offer drag-to-reorder only in lists that show file order.

## Decision

A task list offers drag-to-reorder only when it shows file order: the core's answer has no `sort:`
keys and no row has a `group`. The project page and the Inbox offer it; Today, Upcoming, By project
and any view or `query` block with a `sort:` or `group:` line do not (rows are not draggable and are
never drop targets).

## Alternatives turned down

- Allow the drag everywhere and move the line only (a drop the user can't see).
- In grouped lists, let a drop on another group set that group's due date or project: a new edit the
  answer did not ask for.
