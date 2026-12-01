---
title: 'Agent scorecards are built on the proposal''s recommended options, assumed'
date: 2026-12-01
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, agents]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.42, R-3.2.43, R-3.2.44, R-3.2.45, R-3.3.109, R-3.3.110, R-3.6.132, R-3.6.133]
tests: [crates/vault-core/src/history/scorecard/tests.rs, crates/vault-core/src/session/tests/scorecards.rs, app/src/shell/insights/Scorecards.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Row 11 of the queue (agent scorecards, docs/proposals/agent-scorecards.md). The product owner has
not answered the proposal's §Q1–6. Their standing instruction: "For ambiguities, highlight them to
me, but take your recommendation among suggestions". So each question takes its recommended
option, marked `(assumed 2026-12-01, not confirmed)` in the spec, and is reported.

## Decision

Built on option (a) of each question, all assumed and not confirmed:

- **§Q1 (a):** agents only get a scorecard; people keep insights' plain counts (R-3.2.42).
- **§Q2 (a):** no overall score and no ranking: separate metrics with counts and ranges; the
  Insights table sorts only when the person picks a column (R-3.2.44, R-3.6.133).
- **§Q3 (a):** cost is "not reported" for now; a usage line agents may write comes later
  (R-3.2.44, R-3.6.132).
- **§Q4 (a):** a rate is hidden under 5 cases ("too few to say"), shown with its 95% Wilson range
  under 30; undo and reopen count within 14 days, rework within 7 (R-3.2.42 to R-3.2.44).
- **§Q5 (a):** agents are compared on the same work by default (projects and tags where each took
  5 or more tasks), with a switch for all work and a banner when the work differs (R-3.2.45,
  R-3.6.133).
- **§Q6 (a):** an agent may read its own scorecard (and the others') through MCP and the CLI,
  read-only, the same numbers a person sees (R-3.3.109, R-3.3.110).

The presentation follows decision 2026-11-30-the-pitch-a-shared-workspace-that-works-the-way-you-already-:
plain words where people work ("Track record", "handed back", "format problems", no "lint" or
"MCP" in the app), counts first, questions as a fact never coloured good or bad.

## Alternatives turned down

- The other options of §Q1–6 (people scored too, an optional summary score, an MCP usage tool,
  stricter or configurable thresholds, all work by default, no agent access): each is the
  proposal's non-recommended option; they stay open to the owner's answer.

## Conventions taken during the build

- The proposal didn't settle, also assumed (in the spec): a subtask added under a finished task
  is not counted as a reopen (needs the tree in history); the change metrics (undone, reworked,
  lint) cover all of an agent's work, project, tag and same-work filters narrow the task metrics
  only; the card's wording and "How this is counted"; the comparison sits on the People and agents
  tab (insights' Built note), with a "Sort by" choice and the column set of R-3.6.133.
