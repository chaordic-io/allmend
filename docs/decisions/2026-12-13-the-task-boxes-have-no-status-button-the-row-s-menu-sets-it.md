---
title: 'The task boxes have no status button; the row''s menu sets it'
date: 2026-12-13
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.57, R-3.6.44, R-3.6.167]
tests: [app/src/shell/tasks/StatusMenu.test.tsx, app/src/shell/tasks/TaskDescription.test.tsx, app/src/test/e2e/taskDescriptions.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

After 0.1.3 the product owner wrote: "On the input we released with v0.1.3, I think we can remove
the "Status" button there, as we already have one on the individual task line. This would also
allow us to nicely align Cancel and Save with the input line above it, rather than have "Save" sit
to the right of the bottom of the line." Asked whether the box for adding a task should keep it:
"No, same input for update or add."

## Decision

The task boxes of a list (an "Add task" row, "Add subtask", and a task edited in place) have no
status button. The title field, the description and Cancel and Save share one width, so Save's
right edge lines up with the field's.

- Editing a task in place no longer writes a status; the row's status menu (and `s`, and the opened
  task's status) sets it.
- A new task added in a list still takes the list's status (a status group's "+", a view fixing
  `status:`); the note under the field names it with the list's other defaults ("New tasks here:
  tag #board and status Waiting"). A `@status(…)` typed in the text sets one, as before.
- Quick capture, a separate window with no row to fall back on, keeps its status button.

## Alternatives turned down

- Keep the status button in the box for adding a task only (a new task has no row yet): turned down
  by the product owner, "same input for update or add".
- Keep the button and align Cancel and Save with it: the field would stay narrower than the box,
  and the row already offers the status.

## Conventions taken during the build

- The list's status is named in the existing "New tasks here" note rather than as a chip in the
  field: the note already names the list's date, project, tag and priority.
