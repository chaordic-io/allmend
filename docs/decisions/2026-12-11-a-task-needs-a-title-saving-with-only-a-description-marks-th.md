---
title: A task needs a title; saving with only a description marks the title instead
date: 2026-12-11
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.167, R-3.6.158]   # the docs/SPEC.md section(s)
tests: [app/src/shell/tasks/TaskDescription.test.tsx, app/src/shell/tasks/AddSubtask.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question app-ui-tasks#3 (what Enter on an empty subtask title does when the description box
holds text) was put to the product owner, 2026-12-11: "I think a task/subtask without a title is
invalid, so should not be saved. If we filled in a description, but not a title, should highlight
the title field as being empty/wrong, rather than close/save."

## Decision

- A task or subtask is never saved without a title. Saving ("Add", Enter in the title, Ctrl/Cmd+Enter
  in the description box) with an empty title and a description marks the title invalid
  (`aria-invalid`, the error colour), says "Give the task a title. The description is kept." under
  it, puts the focus there and keeps the field and its text. Typing a title clears the mark.
- "Add" is offered once either field holds text, so pressing it with only a description says what is
  missing instead of doing nothing.
- "Add subtask" never closes while its description holds text: Enter on an empty title marks it
  instead, and a parent closing meanwhile keeps the field with its note (text is never thrown away).
- The title edited in place, emptied and saved, is marked the same way; the edit stays open.
  (Before, an emptied title saved as no change.)

## Alternatives turned down

- Closing the field (the earlier "Enter on an empty field closes it"): it threw the description away.
- Saving the description as an untitled task, or using its first line as the title: the owner holds
  that a task without a title is invalid.
