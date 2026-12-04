---
title: 'Add subtask in a task''s menu: an inline field under the task'
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.10"]        # the docs/SPEC.md section(s)
tests:
  - app/src/shell/tasks/AddSubtask.test.tsx
  - app/src/shell/tasks/tree.test.ts
  - crates/vault-core/src/session/tests/subtask_capture.rs
  - app/src-tauri/tests/core_bridge.rs
  - crates/vault-wasm/js/test/wasm.test.ts
  - app/src/test/e2e/taskMenus.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "it would be good to have an "add sub-task" selection in the
context menu for tasks."

## Decision

SPEC R-3.6.158 (and R-3.10.8 for the core). A task row's "…" menu, and so its right-click menu,
offers **Add subtask** first, on a task that counts as open (R-3.2.41). It opens an inline capture
field in the list under the task's subtree as shown, indented one level deeper than the task.
The field reads text as an "Add task" row does (dates, priority, recurrence, assignees, the status
button), except that `>Name` and `#Name` stay title text and offer no picker. Enter saves the task
as the task's last subtask and keeps the field open and empty; Escape, Cancel or Enter on an empty
field closes it and selects the task's row in the list, which gets the focus back. The list's
defaults for the task's group apply, the project left out, and the field says what they give.

The core: `CaptureRequest.parent` (the app's `TaskRef`, the session's `TaskAddress`) makes a
capture go to `Target::Under` (R-3.1.43, "the last subtask of a task"), which writes only the new
line, after the parent's subtree, at its subtasks' indentation, with a new `@id`. With a parent the
core reads `>Name` and `#Name` as text itself (a read that turns their chips back into text until
none is left), so a save sent before the field's preview caught up can't move the task or make a
project; it ignores the defaults' project and refuses a parent it can't find (`notFound`).

Assumed (2026-12-04, not confirmed), each marked in the spec: offered only on a task that counts as
open (a subtask of a closed task would count as closed at once); the field goes after the task's
subtree as shown, not right under the task's own row, so each new subtask shows right above it;
the group's defaults apply without the project.

## Alternatives turned down

- `TaskTarget` gaining `{ kind: "under", parent: { path, index } }` and the app writing through
  `create_task`: the core's `Target::Under` takes its own task address (a note and an index into
  its parsed tasks), which the app never sees (types.ts already says so of `under` and `before`),
  and `create_task` takes tokens, so the app would have to parse the capture text itself, against
  "one implementation of the format". The capture call with a parent keeps the parsing in the core
  and takes the address the app has.
- The field directly under the task's row, above its existing subtasks: the new subtask goes last,
  so it would appear below the field, far from it in a long subtree.
- Leaving the list's defaults out: in Today a new subtask without a due date would leave the list
  the moment it was added (R-3.6.67 shows only subtasks the list's query matches).
- Offering it on a done or cancelled task, or reopening the task first: a hidden status change the
  owner didn't ask for.
- A key for it in the list's keys (R-3.6.14): not asked for; the menu key or Shift+F10 then Enter
  reach it, since it is the menu's first item.

## Conventions taken during the build

- The menu item comes first in the "…" menu, before Take this.
- The field reuses the capture field's wording ("What needs doing?", "Add", "Cancel"); its label
  names the parent ("New subtask of “…”").
