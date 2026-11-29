---
title: Narrow task rows keep their layout while the pointer is down
date: 2026-11-29
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.47]             # the docs/SPEC.md section(s)
tests: [app/src/shell/tasks/TaskList.test.tsx, app/src/shell/tasks/pressHold.test.ts, "app/src/test/e2e/shell.e2e.ts (390 px click)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

A bug found 2026-11-29, caused by that morning's narrow-row change (R-3.6.47, below 768 px: the
selected or focused row shows its actions on a line of their own): in a narrow window a click on
the row below the selected one was lost, and so was the first click on a row after a dialog (the
due-date dialog) had closed.

Root cause, reproduced at 390 px in Chromium and WebKit on the demo page: the row is selected on
mousedown (`TaskRowView`'s `onMouseDown`), and the browser moves focus on mousedown too. The
previously selected row (or the row whose button had focus, which is where a closed dialog
returns focus) lost its line of actions, the rows below moved up by about 30 px, and mouseup
landed elsewhere; the click went to the common ancestor and did nothing. The same cause lost the
first click on a hovered row's own action button: on mousedown the row became selected and
focused, and its actions jumped from over the row's end to their own line, away from the pointer.

## Decision

While the pointer is down in a task list, every row keeps the layout it had when it went down:
on mousedown the list notes which rows had their line of actions (the selected one and the one
focus is in) and marks each row `task--hold-line` or `task--hold-off`; the narrow CSS for those
classes (only where a pointer hovers, `(max-width: 767px) and (hover: hover)`) pins each row's
actions where they were. The hold ends on a later task after mouseup (also after dragend,
pointercancel or blur), so the click the browser dispatches right after mouseup lands on what it
was aimed at; then the rows follow the new selection and focus. What rows show is unchanged
(`app/src/shell/tasks/pressHold.ts`).

## Alternatives turned down

- Selecting on click instead of mousedown: focus still moves on mousedown, so the row whose button
  had focus (after a dialog) still lost its line; and a drag starting on a row would no longer
  select it first.
- Preventing the mousedown's default to keep focus where it was: it stops text selection and, in
  some engines, dragging, and changes what a click on a button focuses.
- Reserving the actions line's space on every row: rows would be about 30 px taller at phone width,
  which R-3.6.47's narrow rule exists to avoid.
- Showing the line on hover too: a hovered row would still grow under the pointer as it moves.
