---
title: A description field where tasks are added and edited, and its first line under each task row
status: building             # proposal | accepted | building | built | dropped
date: 2026-12-11
area: [ux]
decisions: [2026-12-11-tasks-get-a-description-field-where-they-are-added-and-edite.md]
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"One further refinement: clicking into a task, or adding a task on the task view, it would be nice
if a small description field also came into view so description code be added straight to the todo
(in a separate field). Furthermore, the description, or at least a snippet of it visible as small
text below the todo, similar to todoist." (product owner, 2026-12-11)

## Summary

- Adding a task or a subtask in a list, and editing a title in place, show a small "Description"
  box under the title; what is typed there becomes the task's description (its indented lines).
- Every task row shows the first line of its description in small muted text under the title, one
  line, cut with "…".
- The core gives each row that line (links as their text, markup markers dropped, as the preview
  card shows a line) and takes a description with a capture, so the UI writes no markdown.
- Effort: about half a day, one verified point (batched with the CI fixes of 2026-12-11).

## Assumptions

None open: the owner accepted the recommendations of §Q on 2026-12-11 ("yes, I think this works").

## Purpose fit

Section 0's first user keeps tasks and their context together; a description is where the context
of a task goes, and today it can be written only in the detail panel and is invisible in lists.
Writing it at capture and seeing it in the list makes tasks faster to add and to read, as in the
task managers the product is measured against (Todoist).

## 1. Current state

- A task's description is its indented lines (R-3.1.20); its prose is those outside the comments,
  context, Outcome and inputs blocks (R-3.1.61), edited only in the detail panel's box
  (app/src/shell/tasks/TaskFields.tsx, `set_description`).
- Task rows (app/src/shell/tasks/TaskRowView.tsx) show the title and a meta line; `TaskRow`
  (crates/vault-core/src/session/api.rs) carries no description.
- "Add task" and "Add subtask" share `CaptureRowForm` (app/src/shell/tasks/CaptureRowForm.tsx), one
  capture field; the inline title edit is `TitleInput`, one input.
- The detail panel's box sends its lines as typed; the core refuses a blank line in a description
  (`set_description`, R-3.1.20 counts only non-blank lines), so a blank line between paragraphs
  fails the save.

## 3. Design

- **Core:** `TaskRow.description`: the first non-blank prose line as preview parts (text, links as
  their text, embeds by name; list, heading and style markers dropped) cut to 120 characters, empty
  without prose. `CaptureRequest.description`: lines written under the new task with
  `set_description` in the same save; its change is in `CaptureResult.changes`, so Undo of the
  capture undoes both. Blank lines are dropped by the core *(convention)*.
- **App:** a "Description" box (a textarea, two lines, growing to six) under the title in the add
  rows and in the inline edit. In the description, Enter starts a line and Ctrl/Cmd+Enter saves;
  Tab moves between title and description; `[[` suggests notes. Text in it is written as typed: no
  dates, tags or projects read from it. In the inline edit the box loads the task's prose; saving
  writes the description first, then the title, in one apply. Escape, or focus leaving both
  fields, cancels as before.
- **Row:** the description line under the title, `task__description`, muted, small, one line with
  an ellipsis; its full text in its `title`. In every task list.

## 4. Options considered

- A snippet as written (raw markdown): `[[Note|text]]` reads badly in a small line; the preview
  card's line is the core's existing way to show a line without its syntax.
- Several lines of description under the row: Todoist shows one; lists stay scannable.
- A setting to hide it: none asked for; can be added if wanted.
- Parsing the description for dates and tags as the title is: a description is prose; a date in
  it is about something else.

## 5. Tests and verification

- Core: the row's line (prose only, comments and context left out, links as text, cut), capture
  with a description (written under the task, blank lines dropped, one Undo), property test that a
  capture's description round-trips through the task's prose.
- App: component tests for the add row's box (keys, sent lines), the inline edit (loads, saves,
  cancels), the row's line, the shared blank-line helper (and the detail panel with a blank line).
- E2E (web and desktop): add a task with a description, see the line, edit it in place; screenshots.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Spec (R-3.6.13, R-3.6.17, 06-ux), decision | 30 min |
| 2 | Core: `TaskRow.description`, `CaptureRequest.description`, tests | 1 h 15 |
| 3 | App: add rows, inline edit, row line, blank-line helper, tests, catalogues | 2 h 30 |
| 4 | E2E, screenshots, review loop, full gate, commit | 2 h |

## Q. Questions for the user

1. **The field:** (a) a small Description box under the title when adding a task or subtask and
   when editing a title in place; Enter in the title saves; in the box Enter is a new line,
   Ctrl/Cmd+Enter saves, Tab moves between them; `[[` suggests notes; text kept as typed
   *(recommended)*; (b) only when adding.
2. **The line under the row:** (a) the description's first line, small and muted, one line with
   "…", links as their text, comments, context and Outcome never shown *(recommended)*; (b) the
   whole description.
3. **Where:** (a) every task list, always on, no setting *(recommended)*; (b) with a setting.

## Q-a. Answers

Product owner, 2026-12-11, to all three as recommended: "yes, I think this works."

## Built

- The row's line drops markers as the preview card's line does (`**`, list bullets), links as
  their text, a cut line ending in "…" from the core *(convention)*.
- In the inline edit the box is disabled until the task's prose is read, so nothing typed is lost;
  the description is written before the title in one apply, so a task without an `@id` is still
  found by its line *(convention)*.
- After a save from the box, focus goes back to the title for the next task, as after Enter
  *(convention)*.
- The box's key hint is for screen readers (`task.descriptionHint`); the box's name and placeholder
  are the panel's "Description".
