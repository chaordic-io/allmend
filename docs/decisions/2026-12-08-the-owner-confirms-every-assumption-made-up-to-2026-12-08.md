---
title: The owner confirms every assumption made up to 2026-12-08
date: 2026-12-08
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, format]       # one or two of the spec's areas, e.g. invoicing
spec: ["3"]                  # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

After the ready rule and claim-to-complete commits (631eab7, bde12be), shown the open list (the
review questions and the assumptions taken on the recommended answers), the product owner
answered on 2026-12-08: "agree to all assumptions."

## Decision

Every assumption made up to 2026-12-08 is confirmed as built. That is:

- the 184 markers `discipline assumptions` listed at bde12be, in docs/SPEC.md (165), docs/spec/
  and docs/proposals/ (`git show bde12be:docs/SPEC.md` keeps them as they were). Each
  `assumed <date>, not confirmed` became `confirmed 2026-12-08`, with the text around it
  unchanged; proposals that quoted the marker say the rule was assumed on its date and confirmed
  2026-12-08;
- the same marks in docs/decisions/, now `assumed <date>, confirmed by the owner 2026-12-08`
  (decisions are history, so the first date stays), and in two comments of the Makefile and
  deny.toml;
- the six product decisions an agent had taken alone, now `decided-by: together` with the owner,
  each with a line naming this decision: 2026-11-28 the sidebar's projects filter,
  2026-11-30 context packs' fixed rules, 2026-12-02 PDF pages cut short by a text cap,
  2026-12-02 agent model client rows, 2026-12-03 the vault menu's Open recent / Open folder,
  2026-12-04 step 12k's questions;
- the assumptions listed in .agents/work/main.md "Open for the owner", among them the most recent:
  the ready rule (people unrestricted, agents' completions refused, `force` overrides, overdue
  repeats catch up one occurrence at a time, the vault zone falls back to the session's), claim to
  complete (a subtask needs its own claim, any instance of the agent may complete, a parent is
  refused while another holds an open subtask), a second stop signal stops allmend-server at once
  with exit 130, the chosen vault everywhere, and task comments and notes §Q1–5.

Nothing changes in behaviour: everything confirmed is already built and tested.

Not covered: the review questions still open (`discipline review questions`); they are not
assumptions and nothing was built on them. Code comments and test names that cite a rule as
"assumed <date>" were left as they are, as at the earlier confirmations (the spec is the
reference; they name the date the rule was taken).

## Alternatives turned down

- **Remove the markers without a trace.** Kept `confirmed 2026-12-08` in their place instead, so a
  reader sees the rule was a confirmed assumption and when.
- **Rewrite every code comment as well** (about 250 mentions). Churn in tested code for no change in
  behaviour; the earlier confirmations (2026-11-27, 2026-11-28, 2026-12-03) did not either.
