---
title: 'Tasks are added and edited in place in every task list'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.7"]         # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/tasks/TaskEditing.test.tsx"
  - "app/src/shell/capture.test.ts: R-3.7.15: the # project picker"
  - "app/src/shell/tasks/TaskList.test.tsx: R-3.6.17: the task detail panel"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

"I think we also need a way of editing existing tasks without opening the enclosing note, as well as
adding them under each view (inbox, today, upcoming, and each project). Furthermore: we should be
able to create a new project with a task, by adding #<project-name>, if the name does not match an
existing project, create a new one, otherwise, add it to the project in question." (product owner,
2026-11-27, trying the first local build). The design is
docs/proposals/projects-tasks-notes-ux.md §3 "App"; the product owner answered its questions with
"agree to all." (2026-11-27): §Q7 (a) an unknown `#Name` shows a "New project" chip and is made on
save, §Q8 (a) your own views' rows take the fields their query fixes, §Q9 (a) the panel's fields save
as they change.

## Decision

- Every task list has an "Add task" row above it (SPEC R-3.6.44): the capture field of quick capture
  (chips, `>`, `@` and `#` pickers), saved through the core's `capture` with the list's defaults
  (`CaptureRequest.defaults`, which the core gives with each list as `TaskQueryResult.defaults`):
  Today due today, a project page that project, your own views what their query fixes, the Inbox and
  Upcoming none. A grouped list offers a row of its own under each heading ("+" beside it): a day in
  Upcoming due that day, a project heading that project, "No due date" and "No project" the list's
  defaults without that field; Overdue and completion days none. Enter saves and keeps the row open;
  Escape closes it. A typed date, priority or `#Name` wins over the defaults (the core's rule).
- `#` in capture and in every row picks a project (R-3.7.15): the picker lists the vault's projects
  whose title, key or folder name has every word typed, ignoring case and accents, those starting
  with it first; an unknown name's chip reads "New project: Name" and saving says the project was
  made (R-3.6.18).
- A row's title edits in place on a click, as `e` does; the meta line, Enter and the "Details" action
  open the detail panel. On hover or focus a row shows actions: due date, priority, project, Details
  and "…" (open in note, promote to note, delete; delete is undoable from its toast) (R-3.6.14,
  R-3.6.47).
- The detail panel edits every field, each saving as it changes through the core's ops: title,
  description (`set_description`), due date and time, start, priority, project, assignees, repeat
  and reminders (`update_task`) (R-3.6.17).

## Alternatives turned down

- Creating an unknown `#Name` silently on save (§Q7 b), or asking in a dialog on save (§Q7 c): a typo
  should be visible before it becomes a project, without an extra step.
- Never taking fields from your own views (§Q8 b), or no row in them (§Q8 c).
- An Edit mode with Save and Cancel in the panel (§Q9 b): every other place saves as it changes.
- A `+project` or `>project` syntax instead of `#` (proposal §4, §Q6 c): the product owner asked for
  `#`, and Todoist users expect it.

## Conventions taken during the build

- The top row is collapsed to an "Add task" button until clicked; heading rows open from the "+".
- The row says what it gives a new task ("New tasks here: due Sat 28 Nov, project Website").
- No "Add task" row in a list shown with "Done" (a new task is open and would not show there).
- The repeat field is a structured control (doesn't repeat, every day, every weekday, weekly on
  chosen days, every N days/weeks/months/years, monthly on a day, yearly on a date, counted from
  completion) that writes the canonical `@every` value; reminders are added with the platform's date
  and time field. Neither depends on the capture grammar, so they work the same in every locale.
- The project field has no "None": a task leaves a project by being moved, as triage does *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*.
- Delete, the row actions and the `#` picker stay out of the tab order inside the listbox, as the row's
  checkbox does; the keys (R-3.6.14) remain the keyboard path.
