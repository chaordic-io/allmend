---
title: The search assumptions of step 1 are confirmed as built
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [queries, ux]          # one or two of the spec's areas, e.g. invoicing
spec: ["3.2", "3.6"]         # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/search/tests.rs
  - app/src/shell/search/Search.test.tsx
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building ranked search (step 1 of docs/proposals/search-and-rag.md) took three rules the spec and
the proposal left open; they were marked `(assumed 2026-11-28, not confirmed)` in SPEC R-3.2.29 and
in docs/decisions/2026-11-28-ranked-search-runs-on-tantivy-with-its-index-per-device-in-m.md, and
put to the product owner. The product owner confirmed all three as built on 2026-11-28 (recorded in
the session's work file, .agents/work/main.md: "Search assumptions confirmed (web keeps simple
search until app sync)").

## Decision

- A search request without a status choice (MCP `search`, `mimirbase search`) gets every task,
  open and done.
- The app's search page sends its own status choice and starts at To do (R-3.6.55).
- The web build has no ranked index until app sync brings a server-side one: its search and quick
  open use ranked search's API with the suggestion search's matching (R-3.2.24), every hit scored 0
  in path order. This narrows the proposal's answer 4(a) ("an in-browser index if Tantivy runs in
  wasm, else the simple search"), since Tantivy runs in wasm32 only without its incremental writer.

The spec states them as settled rules in SPEC R-3.2.29, citing this decision.

## Alternatives turned down

- **Only open tasks when no status is chosen** (as the app's search page starts): not taken; the
  conservative reading was that a caller who names no status misses nothing.
- **Tantivy in the web build with single-segment rebuilds**: every edit rebuilds the whole index and
  the WASM grows by about 1.2 MB gzipped (the ranked-search decision, "Alternatives turned down").

## Conventions taken during the build

- None: no behaviour changed; only the markers went.
