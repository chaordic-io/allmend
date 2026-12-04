---
title: Every repeat gets a first due date unless one is given
date: 2026-12-04
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [capture]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.7.5, R-3.7.8]     # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/capture/tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04, asked whether every recurring task typed without a date or day gets
an initial due date (it did not: only rules placed in their period, "on the last day", did), then:
"Every repeat should get a default first due date, Unless, we give it an explicit due date. Does
this make sense? So mostly as you say."

## Decision

In quick capture, a line with a repeat (a rule phrase or a typed `@every`) and no due date gets
its first due date from today: the first day the rule falls on, today included. "daily", "every 2
weeks", "monthly" and the other intervals are due today; "every monday" the next Monday (today on
a Monday); "every month on the 1st" the next 1st; a placed rule as before. A time with no date
joins that first due date and moves it to the rule's next day once the time has passed today.

A due date given wins: a date phrase, a typed `@due`, "starting <date>" (the first day the rule
falls on from that date, R-3.7.8), or the defaults of the list the task is added in (Today's add
row gives today). A typed `@start` without a due date gets none, so no due date before the start is
made up.

This replaces the phase-1 assumption "'every …' with no date sets no `@due`"
(docs/proposals/build-assumptions.md) and the narrower reading in
2026-12-04-capture-reads-repeat-words-and-positions-and-starting-is-a-r (only placed rules).

## Alternatives turned down

- No first due date without a date (the phase-1 assumption): an important recurring task then
  shows in no dated list until someone sets one.
- A first due date only for rules that name their day (weekdays, "on the 1st", placed rules), not
  for intervals ("every 2 weeks"): the owner asked for every repeat; an interval has no better
  anchor than today.
