---
title: A task is never given a project that does not exist silently
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [tasks]                # one or two of the spec's areas, e.g. invoicing
spec: [R-3.7.15, R-3.10.8, R-3.3.45, R-3.3.57] # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/unknown_projects.rs, crates/vault-mcp/tests/mcp.rs, crates/vault-cli/tests/cli.rs, app/src/shell/CaptureDialog.test.tsx, app/src/shell/tasks/TaskEditing.test.tsx, app/src/shell/tasks/TaskList.test.tsx, app/src/shell/editor/NoteEditor.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/open-vaults-and-unknown-projects.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-26: "creating a task into a project that does not exist, puts it
irrevocably into "inbox", while being tagged with a project that does not exist, rather than asking
whether to create a new top-level project with the new name (should ask if there is no existing
project, and if the answer is "no", dont tag the task." On the routes: "I wrote it as #projectname
in the input." and "I tried both. Neither had effect." (adding a task and editing one). The trace
(docs/proposals/open-vaults-and-unknown-projects.md §1) found that a typed `@project(x)` in capture,
the add rows, the editor, `allmend edit --project`, MCP `update_task` and `create_task` `fields`
wrote any value, and that a title edit kept `#Name` as a tag.

## Decision

The owner answered the proposal "Yes to all" (§Q3, §Q5, §Q7, §Q8):

- A task is never given a project that does not exist silently. Capture reports an unknown project
  in its preview (a new `#Name`, or a typed `@project(key)` with `token: true`); the save carries
  the answer, `unknown_project: create | drop`, with an optional `project_name`: `create` makes a
  top-level project (or in the folder asked for) and files the task there, `drop` saves the task
  without a project and without the `#Name`. A typed token naming no project without an answer is
  refused (`invalid`, field `unknown_project`); a new `#Name` without an answer is created as before
  (the app asks the folder first).
- A typed `@project(key)` naming an existing project files the task there as `#Name` does (§Q5).
- A project made from a token is named as the user says, prefilled with the token's value, and keeps
  that value as its key so the token matches (§Q8); `create_project` takes the key.
- A title edit reads its first new `#Name` (not a tag the task has) as capture does, and saves with
  the same answer (`edit_title`, previewed by `title_project`).
- Agents and the CLI: a project that does not exist is refused with `not_found` naming the field
  (MCP `create_task` `project`, `fields.project` and `@project(...)` in its text, `capture`,
  `update_task` `fields.project`; `allmend add`, `allmend edit --project`, `--set project=`), and the
  agent makes it first (§Q7). Notes written as text (`write_note`, `edit_note`, the editor) keep
  their tokens as written.

Spec: SPEC R-3.7.15, R-3.10.8, R-3.3.45, R-3.3.57; docs/spec/03-agents-mcp-cli.md.

## Alternatives turned down

- Agents and the CLI create the unknown project silently (§Q7 (b)): an agent's typo would make
  a project nobody asked for.
- A typed `@project(key)` naming an existing project stays where it is with the token, as before
  (§Q5 "as now"): the task showed in the Inbox though it belongs to the project.
- A project made from a token takes the value as it is for its name (§Q8 (b)): keys are short and
  lowercase, names are what people read.
- A dropped project keeps `#Name` as a plain tag: the owner said "if the answer is "no", dont tag
  the task".

## Conventions taken during the build

- ~~`drop` in capture puts the task in the Inbox even when the list it was added in has a project.~~
  Replaced by the owner's answer, 2026-12-26 (App, below): `drop` files it in the list's project.
- A typed `@project(...)` is found by key only, as the index reads the token; a field `project`
  (MCP, CLI, the session's `update_task`) is found by key, else by title or folder name, and is
  written as the key, as `create_task`'s `project` already was (R-3.3.45).
- A typed `@project(key)` makes a `#Name` in the same capture text stay text (R-3.7.14: a phrase
  for a field a typed token sets).
- In a title edit only the first `#Name` that is not a tag of the task is read; the other tags,
  old and new, stay tags. A task that gets the project as triage gives it (R-3.1.48): a top-level
  Inbox task moves into the project, any other gets `@project(key)`.

## App

Built 2026-12-26 (task open-vaults-and-unknown-projects/03): one question, "Create project “Name”?",
with a name field (prefilled with the `#Name` or the token's value), the folder (Top level first),
**Create project**, **Don't add a project** and Cancel, replaces the folder question in quick
capture and the "Add task" rows, and is asked by "Add subtask" for a typed token, by a title edited
in place (the row and the detail panel; `edit_title` after `title_project`), and by the note editor
when the cursor leaves a line whose task has a `@project(key)` naming no project (§Q6; No removes
the token with `update_task`, and a line answered or dismissed is not asked about again while it
reads the same). The owner, 2026-12-26: Don't add a project in a project list's own Add task row
keeps the task in that list's project ("No" only means "don't make Newname"); the core files a
dropped capture with the list's project, replacing the Inbox convention above. The project picker
gets **No project** (`clear_project`) and **Create “text”** (a top-level project, then the task
is set to it). "Keep as text" on a tap stays on every device (§Q9).
