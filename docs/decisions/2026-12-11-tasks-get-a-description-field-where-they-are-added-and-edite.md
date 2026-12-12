---
title: Tasks get a description field where they are added and edited, and its first line under each row
date: 2026-12-11
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.167, R-3.10.8, R-3.6.17]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/lists.rs, app/src/shell/tasks/TaskDescription.test.tsx]
superseded-by: docs/decisions/2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o.md  # its box where tasks are added and edited in place; the row line stands
---

## Trigger

Product owner, 2026-12-11: "clicking into a task, or adding a task on the task view, it would be
nice if a small description field also came into view so description code be added straight to the
todo (in a separate field). Furthermore, the description, or at least a snippet of it visible as
small text below the todo, similar to todoist." The recommendations (docs/proposals/
task-description-field.md §Q) were accepted: "yes, I think this works."

## Decision

- "Add task", "Add subtask" and the title edited in place show a "Description" box under the title:
  Enter a new line, Ctrl/Cmd+Enter saves, Tab between title and box, `[[` suggests notes, text
  written as typed, blank lines dropped (R-3.6.167).
- A capture takes `description` lines and writes them in the same save (R-3.10.8).
- Every task row shows the first line of the task's prose under its title, small and muted, one line
  with an ellipsis, in every list, always; the core gives it as preview parts (`TaskRow.description`).
- The detail panel's description box drops empty lines too: it sent a blank line between paragraphs,
  which the core refuses (a description is its non-blank lines, R-3.1.20), so such an edit failed.

## Alternatives turned down

- The snippet as raw markdown: `[[Note|text]]` reads badly in one small line; the link card's line
  is the core's existing way to show a line without its syntax.
- The whole description under the row, or a setting to hide the line: Todoist shows one line; no
  setting was asked for.
- Reading dates and tags in the description as the title's are: it is prose about the task.
