---
title: 'A To do, Done and All toggle on every task list'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, queries]          # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.10"]        # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/tasks/TaskEditing.test.tsx: R-3.6.45: the status toggle"
  - "app/src/shell/tasks/statusMemory.test.ts"
  - "app/src/shell/tasks/groups.test.ts: head a list shown with Done by completion day"
  - "crates/vault-core/src/session/tests/lists.rs: r_3_10_18_the_status_choice_replaces_the_status_term"
  - "crates/vault-core/src/session/tests/lists.rs: r_3_10_18_done_lists_of_several_vaults_merge_newest_first"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

"for each view of tasks, I think we should be able to toggle between view all, view completed, view
open (not sure about "view open" as wording, suggest)." (product owner, 2026-11-27). Suggested "To do
· Done · All" with six points of behaviour (docs/proposals/projects-tasks-notes-ux.md §3 "Status
toggle on every task list"); "agree to all." (product owner, 2026-11-27).

## Decision

- Every task list (Inbox, Today, Upcoming, project pages, your own views, `query` blocks) has a
  segmented control "To do · Done · All" (SPEC R-3.6.45), default To do, remembered per list on the
  device. The choice is sent to the core (`queryTasks(…, status)`), which replaces the query's own
  status term; a view whose query names another status (`status_fixed`) shows no control.
- Done lists done and cancelled tasks (cancelled ones greyed, with a "cancelled" mark), newest
  completion first; a list grouped by due date is grouped by completion day (Today, Yesterday, then
  dates). Drag-to-reorder and drag-to-reschedule are offered in To do only.

## Alternatives turned down

- "View open" as the wording (the product owner's own doubt): "To do" reads as a list of what is left.
- A global setting for all lists: lists are used for different things (Today's done tasks are a
  record of the day, a project's are clutter).

## Conventions taken during the build

- The choice is stored in the browser's storage under `taskStatus:<list>` (lists by name: `today`,
  `project:<vault>:<key>`, `view:<vault>:<path>`, `block:<query>`); storage that refuses means To do.
- Done shows no "Add task" row; All does.
- An empty Done list says "Nothing done here yet".
- Core side (R-3.10.18): the choice replaces a top-level `is:open` or the implied one; any other
  status term makes the list `status_fixed`. "All" is written as every status, since a filter
  without a status term lists open tasks only (R-3.2.4). Done sorts by the new `sort: completed` and
  groups by the new `group: done` (R-3.2.25), so lists of several vaults merge in completion order.
