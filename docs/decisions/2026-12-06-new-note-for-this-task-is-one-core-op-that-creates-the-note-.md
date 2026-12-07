---
title: New note for this task is one core op that creates the note and links it into Context
date: 2026-12-06
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.6.159", "R-3.6.160", "R-3.6.161"]
tests: ["crates/vault-core/src/session/tests/task_notes.rs", "app/src/shell/tasks/TaskNotes.test.tsx", "app/src/test/e2e/taskNotes.e2e.ts"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/task-comments-and-notes.md step 3. The product owner (2026-12-06): "when adding a
task, and/or in the context menu: an easy way to attach/create notes that the task links to", then
"go" on the recommendations (§Q5 (a): the task's project folder, else the folder of its note).

## Decision

- "New note for this task" is one op, `new_note_for_task { task }` (`session::api::Op`,
  `ops::new_note_for_task`): the core titles the note as "Promote to note" does (tags and link
  brackets out; R-3.1.53), picks the folder (the task's project's, through the index's
  `task_project`, else its note's), numbers a taken name, and appends the link to the task's
  `Context:` list through `set_context`, all in one write; `created` is the note. The app sends the
  op and opens `created`.
- "Link a note…" needs no new core op: the app asks the core for the link's text (`linkFor` from
  the task's note) and sends `set_context` with it in `add`.
- `[[` in a capture field reuses the core's `suggest` (notes and headings) and the Outcome field's
  `insertLink`; the capture parser already keeps `[[…]]` as text (R-3.7.2).

## Alternatives turned down

- `create_note` then `set_context` from the app: the note's title would have to be cleaned of tags
  and link brackets in TypeScript (markdown parsing outside vault-core, against "One implementation
  of the format"), the project's folder looked up in the UI, and the two writes undone separately.
- A `for_task` field on `create_note`: changes an op other callers use, for one caller.

## Conventions taken during the build

- A title with nothing left after cleaning gives `Untitled` (as `create_note` does), not the
  `invalid` promote gives: the person asked for a note, not to move the task.
- "Link a note…" and "New note for this task" are offered on every task, closed ones too, after
  "Give this to an agent": linking context to a done task is harmless and useful for the record.
- The note picker lists notes only (no headings, no tasks): the request is about notes.
