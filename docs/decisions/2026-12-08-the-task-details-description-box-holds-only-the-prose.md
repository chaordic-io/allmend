---
title: 'The task details'' description box holds only the prose'
date: 2026-12-08
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.61, R-3.6.17, R-3.1.20, R-3.1.71, R-3.1.72, R-3.1.78, R-3.1.89]
tests:
  - crates/vault-core/src/ops/remove_tests.rs (r_3_1_61_*)
  - crates/vault-core/src/session/tests/files.rs (r_3_1_61_editing_the_detail_s_description_keeps_the_lists, r_3_1_61_clearing_the_detail_s_description_keeps_the_lists)
  - app/src/shell/tasks/TaskFields.test.tsx
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Found while building task comments (2026-12-08): the task details' description box showed every
description line, the `Comments:` list with its bullets, an older `Log:` list, the `Context:` list
and the `Outcome:` line included, raw. Two failures followed. Editing a word in the box made the
save fail: `set_description` rewrote all the lines, the bullets read back as subtasks, and the
write was refused (`invalid`). Clearing the box deleted the comments, the context list and the
Outcome with the text, which is data loss. Asked which way to go, with "the box shows and edits
only the prose; `set_description` replaces only the prose and keeps the structured lists" as the
recommendation, the product owner answered "recommendations".

## Decision

- A task's **prose** is its description lines outside the blocks the core reads as data: the
  `Comments:` and `Log:` lists (R-3.1.89), the `Context:` list (R-3.1.72), the `Outcome:` line
  (R-3.1.71) and, on a run's task (one with `@procedure`), the `Inputs:` lines (R-3.1.78). Each
  block is found by its own reader (`ParsedNote::structured_description`), so a marker in a code
  block is prose.
- The task detail's `description` (`get_task` in the app, `TaskDetail`) is the prose. The box
  shows and saves the prose alone; the comments, the context list and the Outcome have their own
  sections, which stay as they are.
- `set_description` replaces the prose and keeps every block byte for byte. It is a minimal edit:
  the prose lines it starts and ends with that the new lines start and end with too stay as
  written; the old lines between are removed and the rest of the new lines written where the first
  of them was. Without old prose the new lines go directly under the task line, above the blocks.
  `[]` removes the prose and keeps the blocks.
- **Placement of prose split around a block** (agent's choice, reversible): the new prose is
  written where the old prose's first changed line was; the other changed prose lines are removed.
  So prose above a list stays above it, and an edit that only changes a line below the list
  changes it there.
- The read-back stays: the prose must read back as exactly the lines given, every block as written
  with the same comments, context entries, Outcome and inputs, and every other task's description
  unchanged; otherwise the write is `invalid` and nothing is written.
- MCP's `get_task` and the CLI's `show` still give every description line (they have no
  description writer), and the MCP and CLI have no `set_description`; nothing changes there.

## Alternatives turned down

- **The box shows everything raw** (as before): editing one word was refused whenever the task had
  comments or a context list, and clearing the box deleted the comments, the context and the
  Outcome. Lists the core writes and reads as data are not free text to retype.
- **The box shows everything, `set_description` keeps the blocks when the lines given still hold
  them**: the person would still see bullets they cannot change there, and deleting a comment by
  deleting its lines would bypass the comment's own rule (only its author deletes it).
- **Write the new prose at the end of the description, or above the first block**: moves the
  person's words away from where they wrote them when the prose was split around a block, a larger
  diff than needed.

## Conventions taken during the build

- A run's `Inputs:` is a block too, only on a run's task (with `@procedure`); on any other task the
  same lines are prose. The detail panel has no section for the inputs yet, so in the app they are
  seen in the note (assumed 2026-12-08, not confirmed).
- A changed line is written trimmed at the indentation described above, as before; an unchanged
  line keeps its own indentation.
