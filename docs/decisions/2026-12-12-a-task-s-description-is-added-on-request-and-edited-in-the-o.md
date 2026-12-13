---
title: 'A task''s description is added on request and edited in the opened task'
date: 2026-12-12
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.167, R-3.6.39, R-3.6.14] # the docs/SPEC.md section(s)
tests: [app/src/shell/tasks/TaskDescription.test.tsx, app/src/test/e2e/taskDescriptions.e2e.ts, crates/vault-core/src/session/attach.rs] # the tests that pin it
superseded-by: docs/decisions/2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list.md  # in part: where an attached file is written (its Context: list, not the description) and how attachments show; the rest stands
from: docs/proposals/task-description-ux.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-12, after using 0.1.1: "the description box below adding a new todo or
editing an existing one is quite hideous, it almost looks like a UX regression. Also, it is not
clear how to exit to actually get the Description written? … Todoist is quite nice, in that it
doesn't show the box by default, but rather has a plus-button, that allows a user to either add a
description or file attachment. I think this is better. Likewise, on existing todos, the
description shouldn't be immediately editable, just shown (together with attachments) if the
todo is clicked into." The proposal's recommendations (Q1–Q4, docs/proposals/
task-description-ux.md) were accepted: "This is what we originally should have done. Please
proceed and implement it - this will be release v0.1.2".

Found while looking: the title edited in place opened the description box under it, and focus
leaving both cancelled both, so a description typed there was dropped without a word; the hint
naming Ctrl/Cmd+Enter was for screen readers only.

## Decision

Replaces the description box of decision 2026-12-11-tasks-get-a-description-field-where-they-are-
added-and-edite where tasks are added and edited in place; its row line, capture lines and blank
line rule stand.

- Adding a task ("Add task", "Add subtask") shows the title alone, with two quiet buttons under
  it: "Description", which shows the description box (borderless, focus in it, the keys said
  beside Add), and "Attach file", which picks files shown as removable chips. On Add the task is
  captured with its description, then the files are copied into the vault's attachments folder
  and their links written on lines after the description (one `set_description`). A refused file
  is said in a toast; the task stays.
- The title edited in place (R-3.6.14) is the title alone; the row keeps its description line.
- The opened task shows the description as text with its links (from the core's parse), and its
  attachments under it. A click on the text, "Edit", or "Add details" when there is none, opens
  the box with Save and Cancel: Ctrl/Cmd+Enter saves, Escape and Cancel discard, and focus leaving
  the section saves (never lose an edit); a failed write keeps the box and its text. "Attach file"
  there adds files and links them after the description.
- A row whose task has attachments shows a paperclip with their number (`TaskRow.attachments`,
  counted by the core as the detail lists them).

## Alternatives turned down

- Keeping the always-shown box with a visible hint: it still makes every new task look like a
  form, which was the complaint.
- The description edited in place under the title, saved when focus leaves: two fields under a
  row, and a stray click would write half-typed text into the file.
- Focus leaving the opened task's box discards: it loses typed text; Cancel and Escape are the
  explicit ways to discard.
- A separate attachments field or syntax: files linked from the task's lines are already its
  attachments (R-3.10.12), and agents and other apps see them in the markdown.
