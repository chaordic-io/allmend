---
title: 'A closed task takes its subtasks with it, and a ticked subtask stays under its open parent'
date: 2026-12-01
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, queries]          # one or two of the spec's areas, e.g. invoicing
spec: ["3.2", "3.6", "3.10"] # the docs/SPEC.md section(s)
tests:
  - "crates/vault-core/src/index/tests.rs: r_3_2_41_an_open_task_under_a_closed_one_counts_as_closed_with_it"
  - "crates/vault-core/src/index/tests.rs: r_3_2_41_a_closed_task_s_subtree_counts_as_closed"
  - "crates/vault-core/src/index/tests.rs: r_3_2_41_to_do_keeps_a_ticked_subtask_under_its_open_parent_and_done_leaves_it"
  - "crates/vault-core/src/index/tests.rs: r_3_2_41_a_ticked_subtask_shows_only_under_its_parent_in_the_same_group"
  - "crates/vault-core/src/index/tests.rs: r_3_2_41_to_do_and_done_split_every_tree_by_its_closed_tasks (property)"
  - "crates/vault-core/src/session/tests/subtrees.rs: r_3_2_41_to_do_shows_a_ticked_subtask_under_its_open_parent"
  - "crates/vault-core/src/session/tests/subtrees.rs: r_3_2_41_ticking_a_parent_takes_its_subtree_out_of_to_do_and_reopening_brings_it_back"
  - "crates/vault-core/src/session/tests/subtrees.rs: r_3_2_41_a_ticked_mid_level_task_takes_its_own_subtasks_with_it"
  - "crates/vault-core/src/session/tests/subtrees.rs: r_3_2_41_closing_then_reopening_a_task_restores_the_list_and_the_file (property)"
  - "crates/vault-mcp/tests/mcp.rs: r_3_2_41_query_tasks_and_agenda_take_a_closed_task_s_subtree_as_closed"
  - "crates/vault-core/src/session/tests/subtrees.rs: r_3_2_41_a_limit_never_leaves_a_ticked_subtask_without_its_parent"
  - "crates/vault-core/src/session/tests/subtrees.rs: r_3_2_41_a_link_chip_to_a_task_closed_with_its_tree"
  - "app/src/shell/tasks/Subtasks.test.tsx: R-3.2.41: keeps a ticked subtask under its open parent in To do, and a ticked parent takes its subtree with it"
  - "app/src/shell/tasks/Subtasks.test.tsx: R-3.2.41: a ticked subtask keeps its own subtree under it in To do, and Done leaves the open tree out"
  - "app/src/test/e2e/people.e2e.ts: R-3.6.67 … R-3.2.41: a ticked parent takes them with it"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-01: "So at the moment, if I tick one option in a nested todo, it
disappears. If I tick the parent, the parent disappears, and the remaining sub-tasks all of a
sudden get raised to top-level tasks in the TODO view. I don't think this is right? I think the
right behaviour would be: * Tick top-level (regardless), all the sub-tasks disappear with the
top-level. * Tick sub-task only, sub task is ticked, but because the top-level is still unticked,
the ticked sub-tasks remains in view, even on "To do" filter, because the top-level task is not yet
done (basically, the filter out should only be applicable to top-level tasks, and sub-tasks should
never remain visible or pop to top-level if their parent has been ticked)."

Asked whether this holds core-wide (every list, count, search, MCP and the CLI) or in the app's
task lists only; no answer yet, so the recommended core-wide answer was built, marked assumed.

## Decision

- A task closes with its tree (SPEC R-3.2.41): an open task under a done or cancelled task, at any
  depth, counts everywhere as having the status and completion of the nearest closed task above it.
  `is:open` and the implied open filter leave it out; `is:done`, `is:cancelled`, `done:` and the
  Done lists take it as that task's; it has no in-between status, is never blocked and never an
  open blocker; the counters, project open counts, agenda, Inbox, people list and Agents count it
  so. The index reads it from one rule (`TaskRef::settled`), so the app, CLI and MCP agree and
  none works it out again.
- Derived, never written: ticking a task writes only its own line; its subtasks keep their
  checkboxes; reopening it brings the subtree back as it was. Rows and hits give the line's own
  `status`; a row gives the completion it counts with, so a Done list grouped by completion day
  keeps a closed tree together. A parent's progress ("2/3") still counts its direct subtasks by
  their own checkboxes.
- A list's status choice applies by tree (R-3.10.18, R-3.6.45, R-3.6.67): To do shows a whole tree
  while its tasks above are open, a ticked subtask ticked under its open parent (when the parent is
  in the list, in the same group, and the rest of the query matches it); a closed task takes its
  subtree out of To do, so nothing is lifted to the top. Done shows closed trees under their closed
  task and leaves out a ticked subtask of an open parent (its tree is not done). Other filters
  (tag, project, assignee, search words) filter rows as before: a subtask whose open parent they
  filter out still shows on its own with "in: <parent>".
- Assumed (2026-12-01, not confirmed): the core-wide scope (a), and Done leaving out a ticked
  subtask of an open parent.
- Assumed (2026-12-01, not confirmed; review question vault-core-query-index, recommended option
  2): the status choice goes by the top-level task, so the whole tree of an open top-level task
  stays in To do. A task closed with a ticked subtask of an open parent (an open task under a
  ticked mid-level task) shows under it in To do, closed (its row carrying the completion it
  counts with), and Done leaves it out. Before, it landed in Done on its own, with no closed task
  above it there, while its ticked parent showed in To do. Turned down: that (a tree that is not
  done showing partly in Done), and listing it in neither To do nor Done (only in All).
- Assumed (2026-12-01, not confirmed; review question vault-core-session, recommended option): a
  link chip (R-3.6.96) to a task closed with its tree shows the line's own checkbox, as rows and
  hits do, so it matches the row the task opens to. Turned down: the counted status (done or
  cancelled as the closing task has it), and a separate "closed with its parent" state in the chip.
- Assumed (2026-12-01, not confirmed; from a review finding): a list's `limit` counts the rows its
  query matches itself, and the ticked subtasks To do shows under them come with their parents, so
  a list may show more rows than its limit. Before, the limit cut first and then dropped subtasks
  whose parent was cut, so a limited list could show fewer rows than its limit, even none, while
  open tasks remained.

## Alternatives turned down

- (b) Task lists only: the app's lists group by tree, while the queries, counts, MCP and the CLI
  keep treating an open subtask of a done task as open. Turned down as the recommendation: an
  agent's `query_tasks`, the agenda and the stats would keep reporting work the person considers
  finished, and two notions of "open" would disagree (E2).
- Today's behaviour (a subtask whose parent is done in To do lifted to the top with "in: <parent>";
  a ticked subtask leaving To do): what the owner reported as wrong.
- Writing the subtasks' status when the parent is ticked (completing the subtree): the owner keeps
  "Complete all subtasks" for that; writing would lose which subtasks were really done, and
  reopening the parent could not bring the subtree back as it was.
- A ticked subtask of an open parent shown in Done as well as To do: a task would show in two of
  To do and Done; the owner's rule is about trees, and a tree that is not done is To do.
- A ticked subtask shown in To do on its own (with "in: <parent>") when its parent is not in the
  list: a done task would linger in Today or Overdue under no open row; it shows only under its
  parent.

## Conventions taken during the build

- `group: status` groups a row by its own checkbox (as the row shows it), so the app's headings and
  a merge of several vaults agree with the core's order.
- The nearest closed task above gives the status and completion (a cancelled task under a done one
  closes its open subtasks as cancelled).
