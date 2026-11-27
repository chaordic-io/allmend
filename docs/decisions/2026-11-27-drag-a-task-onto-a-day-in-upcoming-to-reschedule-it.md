---
title: 'Drag a task onto a day in Upcoming to reschedule it'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/tasks/TaskEditing.test.tsx: R-3.6.46: drag to reschedule in Upcoming"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

"for dated tasks, we should also allow drag and drop in the "Upcoming" view to a new date section to
reschedule." (product owner, 2026-11-27). Designed in docs/proposals/projects-tasks-notes-ux.md §3
"Drag to reschedule in Upcoming"; "agree to all." (product owner, 2026-11-27).

## Decision

- In Upcoming (in To do), a task dragged onto another day's section, its heading or any row in it,
  gets that day as its due date through the core's `set_due`, keeping its time (SPEC R-3.6.46).
  Today and Tomorrow are targets like any day; Overdue is not; "No due date" clears the date. The
  drop never reorders within a day; a toast names the new day with one Undo; keyboard users keep
  `t`, `m` and `d`.
- This narrows docs/decisions/2026-11-27-drag-to-reorder-only-in-task-lists-that-show-file-order.md
  for Upcoming only: the drag there reschedules, it still never moves the line.

## Alternatives turned down

- Making "No due date" no target (the proposal's other reading): the product owner did not object to
  clearing, the recommended behaviour.
- Rescheduling by drag in every list grouped by due date (your own views with `group: due`): the
  request names Upcoming; other lists may follow if asked.
