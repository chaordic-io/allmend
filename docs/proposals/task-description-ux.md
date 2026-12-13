---
title: Task descriptions on request, read first, with files
status: building
date: 2026-12-12
area: [ux]
decisions: [2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o, 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> user's call.

## Request (verbatim)

Product owner, 2026-12-12: "One thing: the description box below adding a new todo or editing an
existing one is quite hideous, it almost looks like a UX regression. Also, it is not clear how to
exit to actually get the Description written? Any thoughts on making it prettier? Todoist is quite
nice, in that it doesn't show the box by default, but rather has a plus-button, that allows a user
to either add a description or file attachment. I think this is better. Likewise, on existing
todos, the description shouldn't be immediately editable, just shown (together with attachments)
if the todo is clicked into. Can we follow the todoist UI patterns more herE?"

Then: "This is what we originally should have done. Please proceed and implement it - this will be
release v0.1.2".

## Summary

The description box built on 2026-12-11 (docs/proposals/task-description-field.md) goes away
where it got in the way: adding a task shows the title alone, with "Description" and "Attach file"
to ask for more; the title edited in place is the title alone; the opened task reads the
description as text, with its files under it, and edits it on request with Save and Cancel. Rows
get a paperclip with the number of files. The interaction follows Todoist's pattern in Allmend's
own look.

## Assumptions

None: the four questions were answered (§Q-a).

## Purpose fit

Section 0: tasks and notes in plain files, for people and agents. Files attached to a task are
linked from its description lines, so they stay in the markdown that agents and other apps read
(R-3.10.12); nothing new is stored elsewhere.

## 1. Current state

- "Add task", "Add subtask" and the title edited in place always showed a two-line bordered box.
- Edited in place, focus leaving both title and box cancelled both: a description typed there was
  dropped without a word. The Ctrl/Cmd+Enter hint was for screen readers only.
- The opened task's description was always a text box, links shown as raw `[[…]]`, saved on blur.
- Attachments were listed in the opened task (R-3.6.39) but couldn't be added from a task.

## 2. Requirements and sources

R-3.6.167 (descriptions), R-3.6.39 (attachments), R-3.6.14 (edit in place), R-3.6.38 (adding
files to a note), R-3.10.12 (a task's attachments are the files linked from it), "never lose an
edit".

## 3. Design

As decided in decision 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o and
written in SPEC R-3.6.167 and R-3.6.39. Conventions:

- The add row's buttons are text buttons, quiet until pointed at; the box is borderless until it
  has focus *(convention)*.
- The opened task's empty description reads "Add details", the existing placeholder text
  *(convention)*.
- Files picked where a task is added go into the task's note's attachments after the capture; a
  refused file is said in a toast and the task is kept *(convention)*.
- The row's paperclip counts the files the detail lists, the task's subtree included, so the two
  agree *(convention)*.

## 4. Options considered

See the decision's "Alternatives turned down".

## 5. Tests and verification

`app/src/shell/tasks/TaskDescription.test.tsx` (adding, attaching, editing in place, the opened
task, the paperclip), `TaskFields.test.tsx` (the real core's write keeps comments, context and
Outcome), `AddSubtask.test.tsx`, `TaskEditing.test.tsx`; the core's count in
`crates/vault-core/src/session/attach.rs` (a property test: the row's count is the detail's);
`app/src/test/e2e/taskDescriptions.e2e.ts` on web and desktop.

## 6. Build steps

One step: the app, the core's count, the 12 catalogues, the tests; then 0.1.2.

## Q. Questions for the user

- Q1. The title edited in place edits the title alone; the description only in the opened task?
  Recommended: yes.
- Q2. Focus leaving the opened task's description box saves it? Recommended: yes; Cancel and
  Escape discard.
- Q3. Attached files go to the vault's attachments folder, linked on the task's description lines?
  Recommended: yes.
- Q4. A paperclip with a count on rows with attachments? Recommended: yes.

## Q-a. Answers

Product owner, 2026-12-12: "This is what we originally should have done. Please proceed and
implement it" — Q1–Q4 as recommended.

## Q-b. Attach and "Link a note" (2026-12-13, before the tag)

Product owner: "One question, we should probably unify the attach with \"link note to todo\". Is
it? if not, how do we streamline it into a nice UX?" Proposed: one Attach menu (File…, Note…, New
note) everywhere; one "Attached" list; one paperclip count; files in the task's `Context:` list
with the notes. Questions: (1) files in the `Context:` list? (2) one count? (3) in 0.1.2? All
recommended yes. Answer: "yes to all, but should be visible similar to todoist attachments when
clicking in", and "Also don't forget to make it consistent across cli and mcp for agents".
Recorded in decision 2026-12-13-a-task-s-files-and-notes-are-attached-in-its-context-list
(replacing Q3's description lines) and SPEC R-3.6.39, R-3.3.49, R-3.3.68.

## Built

- 2026-12-12: the description on request, the title-only edit in place, the opened task's
  read-then-edit description, "Attach file", the row's paperclip (R-3.6.167, R-3.6.39).
- 2026-12-13: one Attach menu (File…, Note…, New note) where a task is added and in the opened
  task, files and notes in the `Context:` list (the core's `attach_to_task`, for the app, the CLI's
  `attach --task` and MCP's `add_attachment` with `task`), the "Attached" cards, `get_task`'s and
  `show`'s attached files and notes, one count on the row.
