---
title: The build assumptions of phases 1 and 2 are confirmed as built
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [format, sync]         # one or two of the spec's areas, e.g. invoicing
spec: [SPEC 2, SPEC 3]       # the docs/SPEC.md section(s)
tests:
  - "the tests each rule already names; no behaviour changed"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

While building phases 1 and 2 the agents took the most conservative reading wherever the spec and
the decisions were silent, marked each `(assumed 2026-11-25, not confirmed)` (or 2026-11-26) in the
spec and listed them in docs/proposals/build-assumptions.md. The phase 1 and 2 report asked them in
17 groups, each with the option the build took first. The product owner, 2026-11-27: "In the report
doc, I answered all questions."; every group: "Take the recommendation".

## Decision

- Every point in docs/proposals/build-assumptions.md stands as built: where a point offered an
  alternative ("or: ..."), the first option. The spec states them as settled rules and the
  markers are removed from docs/SPEC.md, docs/spec/ and the code comments.
- Where an answer to a review question the same day changed a point, that answer applies instead
  (question 41: paths through a symlink are refused, not only skipped in listings; question 5: new
  vaults record UTC and the app shows the device's zone).
- One point stays open, still marked: when a deleted vault's data is purged (R-3.8.12). The report
  put no option for it.
- Markers dated 2026-11-27, written while applying the answers, are new assumptions and stay for
  the next round of questions.

## Alternatives turned down

The alternatives named in docs/proposals/build-assumptions.md, for example: adding the creator to an
agent's actor name, an idle expiry for device tokens, vaultd initialising a vault on first MCP use,
en-US parsing for locales without a capture grammar, and comparing `due` by clock time.

## Conventions taken during the build

- None: no behaviour changed; only the markers went.
