---
title: 'Editing a task in a list opens the same box as adding one, filled in'
date: 2026-12-13
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.167, R-3.6.14]  # the docs/SPEC.md section(s)
tests: [app/src/shell/tasks/TaskDescription.test.tsx, app/src/test/e2e/taskDescriptions.e2e.ts, app/src/shell/updates/Updates.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-13, after updating to 0.1.2: "Now editing a task in the task view looks
different from creating one. Why?", then "The create task view now looks excellent though." Since
decision 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o a title edited
in place was a bare field, while adding a task shows a framed box. Asked whether editing should
open the same box as adding, filled in, with a click elsewhere no longer cancelling: "Yes, I
think so. We'll have to make it 0.1.3".

## Decision

Replaces "the title edited in place is the title alone" of decision
2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o; the rest of it stands.

- Editing a task in a list (`e`, a click on its title, R-3.6.14) shows, in the row's place, the
  box "Add task" shows: the title field, then the description box with the task's description
  when it has one, otherwise "Description"; "Attach" (file, note, new note, shown as removable
  chips until saved); the status button for an open task; Cancel and Save, with
  "Ctrl/Cmd+Enter saves, Esc cancels" beside them while the description box is shown.
- Enter in the title, Ctrl/Cmd+Enter in the description, or Save writes what changed, in one
  batch (`set_title`, `set_description`, `set_status`, the picked notes into the `Context:` list,
  a new note), then copies the picked files (`attachToTask`). Nothing changed: the box closes and
  nothing is written. A write that fails keeps the box and everything in it.
- Escape or Cancel closes the box, discarding. Focus leaving the box changes nothing: the box
  stays until saved or cancelled, so nothing typed is lost and nothing half-typed is written.
- A title emptied is marked as when adding ("Give the task a title."), nothing written.
- The description is loaded from the task (`getTask`) before it can be edited; until it is, and
  if it can't be, the description is not offered, so a box opened empty never replaces it.
- The opened task keeps its read-first description with Edit (R-3.6.167).

## Alternatives turned down

- Keeping the bare title field: it reads as a different thing from adding, which the owner
  noticed at once.
- Cancelling on a click elsewhere, as the bare field did: the box holds a description and picked
  files now, and losing them on a stray click breaks "never lose an edit".
- Saving on a click elsewhere: turned down on 2026-12-12 ("a stray click would write half-typed
  text into the file").
- Reading the title through the capture grammar, as adding does (dates, projects, tags become
  fields): an edited title is written as typed, as before (R-3.6.13); the link suggestions and
  Mod+K of a title being edited stay (R-3.6.98).

## Conventions taken during the build

- Asking to edit another task while the box holds unsaved changes moves the focus back to the box
  instead of discarding them (assumed 2026-12-13, not confirmed; docs/assumptions/general.md#a5).
- The edited row stays rendered in a long (windowed) list while its box is open, so scrolling
  away loses nothing.
