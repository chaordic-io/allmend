---
title: Upcoming lists every dated task and a By project view
date: 2026-11-26
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, queries]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.3, R-3.6.30]    # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/session/tests.rs upcoming_lists_every_dated_task_overdue_first_and_by_project_lists_every_task
  - app/src/shell/tasks/groups.test.ts
  - app/src/shell/tasks/TaskList.test.tsx "R-3.6.30: grouped lists"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-26: "It would be good if we could have upcoming show all dated tasks
chronologically, including today, I guess it will? Also, good to have views of tasks per project,
whether they have a deadline or not." Asked whether overdue tasks stay in Today only or also show
in Upcoming, and whether a "By project" view should be a default: "Overdue at top of upcoming,
marked as overdue. projects as a default view. make changes now."

This answers the build assumption "Upcoming = `due:next7d is:open`" (docs/proposals/build-assumptions.md).

## Decision

- **Upcoming** (`views/Upcoming.md` as `vault init` writes it, and the default when the file is
  missing) is `has:due is:open`, `sort: due, p`, `group: due`: every open task with a due date, with
  no end date, chronologically. Overdue tasks come first.
- **Grouped lists show headings** (R-3.6.30). By due date: one "Overdue" heading, in the overdue
  colour, above every task due before today; then Today, Tomorrow, each later day, and No due date.
  By project: the project's title, and No project. This applies to every grouped list, so Today
  (`group: project`) now shows project headings too.
- **By project** is a default view: `vault init` writes `views/By project.md` (`is:open`,
  `sort: due, p`, `group: project`), listing every open task, dated or not, under its project. It
  appears under Views in the sidebar.
- Existing vaults keep their own `views/Upcoming.md`; `init` never overwrites a file.

## Alternatives turned down

- Upcoming limited to the next 7 days (the build's assumption): the product owner wants every dated
  task.
- Overdue tasks only in Today: the product owner wants them at the top of Upcoming, marked.
- A separate "Overdue" view or sidebar place: the heading in Upcoming covers it.
- Project pages only (no By project view): the product owner asked for it as a default view.

## Conventions taken during the build

- Each task row carries its list's grouping (`group: "due" | "project" | null`), so the UI heads
  groups without parsing queries (E12: one parser, in the core).
- All overdue days share one heading, instead of one heading per past day.
- Undated tasks in By project sort after dated ones within a project (the existing `sort: due`
  rule: no date last).
