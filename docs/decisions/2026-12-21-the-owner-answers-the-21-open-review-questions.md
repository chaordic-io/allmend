---
title: The owner answers the 21 open review questions
date: 2026-12-21
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, ux]           # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/review-answers-2026-12-21.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Before building docs/proposals/app-sync.md through the build loop ("Build out the entire sync/web
proposal, as intended, to the end running our discipline process", product owner, 2026-12-21), 21
review questions were open and held back the tasks in their units. Asked on 2026-12-21, the owner
answered: "Take all recommendations" (Q1–Q18, Q20), Q19 "Claude Code + Copilot in CI", Q21 "Check,
keep if unsure". A 22nd question (the Changes feed's "One agent" filter) was asked the same day:
"Handle only on clashes".

## Decision

Each question takes the answer written under it in docs/proposals/review-answers-2026-12-21.md:
the reviewers' recommended option for Q1–Q20 and Q22, and for Q21 (which had none) the shell looks at the
other app's config before dropping a connection record it doesn't recognise, and keeps the record
when it can't remove the connection safely. They are built as that proposal's tasks, each with a
regression test and the spec change it names.

## Alternatives turned down

The other options listed under each question in the proposal. For Q19, keeping the tests skipping
(nothing checks the command rows against the real programs) and installing all five CLIs (the most
licence exceptions and supply-chain surface). For Q21, dropping the record as today (a connection
left in the other app with nothing in Allmend to remove it).
