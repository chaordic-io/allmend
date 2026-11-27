---
title: A lone time beside a capture start phrase stays text
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [capture]              # one or two of the spec's areas, e.g. invoicing
spec: ["3.7"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/capture/tests.rs: a_lone_time_beside_a_start_phrase_stays_text"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 18 (vault-core capture): "A lone time next to a start phrase becomes a due date
before the start date." On Wednesday 10:00, "Draft talk starting monday 9am" gave start 2026-11-30
and due 2026-11-26T09:00: `start()` takes only a date, and the left-over "9am" was placed as a due
time today or tomorrow. The product owner answered "Take the recommendation" on 2026-11-27: "Leave
the time as text in that case; record it in R-3.7.5."

## Decision

With a start phrase (or a typed `@start`) and no due date, a time on its own stays text in the
title, as it already does with an `every` phrase. A due date without a time still takes the time.
R-3.7.5.

## Alternatives turned down

- Keep placing the time today or tomorrow as the due date: a task due before it starts.
- Place the time on the start date as the due date: guesses that the user meant a deadline, where
  the more likely meaning is a start time, which `@start` (a date) cannot hold.
