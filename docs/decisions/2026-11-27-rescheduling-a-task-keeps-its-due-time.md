---
title: Rescheduling a task keeps its due time
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.10"]                     # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/session/tests.rs: r_3_6_14_set_due_keeps_the_time_and_offset_of_the_due_it_replaces, ops_write_through_compare_and_swap_as_the_app"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 27 (app-ui): "Rescheduling a timed task (t, m, or d then Save) quietly drops its
time." A task with `@due(2026-11-28T15:00)` rescheduled with `t`, `m` or the date picker was written
as a bare date, and Save in the date picker with nothing changed still rewrote it as
`@due(2026-11-28)`. The product owner answered "Take the recommendation" on 2026-11-27: keep the time
when only the date changes, an unchanged Save does nothing, recorded in R-3.6.14.

## Decision

- The core's `set_due` op (`Op::SetDue`, `ops::set_due`) sets the date and keeps the time, and the
  offset of a fixed-offset time, that the task's `@due` already has. A task with a bare date or none
  gets a bare date; clearing removes the token, time included. `update_task` keeps writing exactly the
  value it is given (an explicit full value).
- The date picker's Save with the date unchanged closes without sending anything.

## Alternatives turned down

- Keep writing a bare date (the time is lost with no request from the user).
- Let the date picker edit a time too: a larger UI change than the answer asked for.
