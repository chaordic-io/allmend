---
title: A project's open-task count counts top-level tasks only
date: 2026-12-04
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.60, R-3.6.61]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/index/tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "on the 'number of tasks number' in the task bar: I think only
top-level tasks should be counted, not sub-tasks", then "Mark project done should have the same
count as the side bar, only top-level tasks, not sub-tasks."

## Decision

`ProjectSummary.open_tasks` (`Index::open_task_counts`) counts a project's open tasks that are no
subtask of a task in that same project, its sub-projects' included: a subtask whose parent is in
the project is part of the parent's work; one filed into another project by its own `@project`
(an Inbox subtask triaged there, R-3.1.48) counts for that project, so "Mark done" never hides an
open task it did not count (review questions vault-core-session#1 and vault-core-query-index#1,
answered by the main session with the owner's reason). The sidebar's count
(R-3.6.60), the Projects page's rows and the "Mark project done" / "Archive project" dialog's
"N open tasks will be hidden" (R-3.6.61) all show this one number, as do `allmend projects` and the
MCP project list. "Complete them" still completes every open task, subtasks included.

## Alternatives turned down

- A second count beside the old one, top-level for the sidebar only: the owner wanted the dialog
  to agree with the sidebar, which left no use for the old number.
- Counting every open task (the old count): a subtask is part of its parent's work, and counting
  it made a project with one task broken into steps look busier than it is.
