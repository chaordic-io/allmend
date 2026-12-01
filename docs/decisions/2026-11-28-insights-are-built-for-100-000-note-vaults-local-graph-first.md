---
title: 'Insights are built for 100,000-note vaults, local graph first'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, queries]          # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.36, R-3.2.37, R-3.2.38, R-3.2.39, R-3.2.40]
tests: [crates/vault-core/src/index/graph_tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-28, asking for Obsidian-like link visualisation plus stats on notes and
tasks, "a later, but perhaps pre-sync thing", and "I think we should prepare for large vaults".
Proposal docs/proposals/insights.md; answer to its §Q1–6: "your recommendations."

## Decision

- Scale target 100,000 notes, 500,000 tasks, 1,000,000 links, with the budgets of the proposal's
  §3.1, pinned by a benchmark on a generated vault.
- The local graph and note health are built first; then the Insights page (global graph, stats).
- The global graph clusters above 2,000 notes in the filtered set (tuned by the spike).
- In a shared vault every member sees the people-and-agents stats, as everything in a vault is
  visible to its members.
- Charts are our own SVG for the few chart types; the graph renderer is chosen by the spike (step 0).
- Queued in "later", before app sync.

## Alternatives turned down

- 10,000 notes as the target (R-3.2.28's): too small for years of daily notes and agent logs.
- The stats page first; never clustering the global graph; owners only for people/agent stats; a
  charting library for four chart shapes; building it sooner.
