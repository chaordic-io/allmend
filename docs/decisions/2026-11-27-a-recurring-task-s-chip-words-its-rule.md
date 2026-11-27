---
title: 'A recurring task''s chip words its rule'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/tasks/recurrence.test.ts"
  - "app/src/shell/tasks/TaskEditing.test.tsx: R-3.6.13: the recurring chip"
  - "app/src/shell/tasks/TaskList.test.tsx: show the checkbox with priority colour, title with marks, due chip, place and assignee"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

"Remember recurring tasks as well: when one is clicked done, the next instance should be created. And
we should highlight them in views as recurring." (product owner, 2026-11-27). Designed in
docs/proposals/projects-tasks-notes-ux.md §3 "Recurring tasks"; "agree to all." (product owner,
2026-11-27).

## Decision

- A recurring task's row shows a chip "↻ every Monday": the rule in words in the UI's locale, with
  the date the next instance would be due in its tooltip ("Repeats every Monday. Next: Mon 7 Dec")
  (SPEC R-3.6.13). The detail panel shows the same words under its repeat field. Completing one keeps
  writing its next instance and naming its date in the toast (R-3.1.47, R-3.6.15).
- The core gives the rule as data (`TaskRow.recurrence`: the canonical rule, what it repeats on,
  whether it counts from completion, the next date); the words are catalogue messages and Intl's day
  and month names, so no rule text is parsed in the UI and no locale is special-cased.
- A rule the core can't read keeps the plain repeat mark.

## Alternatives turned down

- The bare ↻ mark (what was built): it said a task repeats, not when.
- Wording the rule in the core: the words belong in the UI's catalogues, written per market.
