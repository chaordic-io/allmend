---
title: 'The detail panel sets a due time through set_due_time, which keeps the date and offset'
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.14, R-3.6.17]   # the docs/SPEC.md section(s)
tests: [r_3_6_14_set_due_time_keeps_the_date_and_writes_utc, "TaskEditing.test.tsx saves the dates, time and priority"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding app-ui-tasks#1: the detail panel's time field sent `update_task` with
`due = <date>T<time>`, built in the UI. A due date with an explicit offset
(`@due(2026-11-28T15:00+01:00)`, allowed by 01 "Dates and times") lost its offset when the time was
changed, and became a floating time.

## Decision

A new op `set_due_time { task, time: "HH:MM" | null }` replaces only the time of the task's `@due`:
the date stays, and so does an explicit offset; `null` keeps the date alone. A task without a due
date, or a time not written `HH:MM`, is `invalid`. The detail panel's time field uses it, so the UI
never builds a date value itself (R-3.6.17).

## Alternatives turned down

- Exposing the offset on `TaskRow` and building `<date>T<time><offset>` in the UI: the UI would still
  write the format, which only vault-core does.
- An optional time on `set_due`: `set_due` is used by every reschedule (keys, drag, picker) and keeps
  the time; one op with two meanings is harder to read.
