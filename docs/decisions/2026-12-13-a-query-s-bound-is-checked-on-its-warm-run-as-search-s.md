---
title: 'A query''s bound is checked on its warm run, as search''s'
date: 2026-12-13
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [queries]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.28]
tests: [crates/vault-core/src/index/tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Moving R-3.2.28's time bounds out of the coverage run (decision
2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone) put its queries into a
release-build benchmark for the first time; until then they were checked only in debug builds, at
20 times the budget. There a list of every open task (47,500 tasks) missed the 50 ms: 65 ms
sorted by title, 60 ms by due date. The core was made faster (each note's project looked up once
per query rather than by a scan of every project for every task; the sort orders row numbers,
stably, without comparing paths): later runs now take about 41 ms, but the first run after the
index is built still takes 51–57 ms, most of it the allocator claiming fresh memory for 47,500
result rows. Asked whether to time queries warm, as search is, or to cut the first run further
by sharing the rows' strings with the index, the product owner answered: "Time it warm like
search, first run reported".

## Decision

R-3.2.28's bound on a query is checked on its warm run, as a search's is
(decision 2026-12-02-search-benchmarks-check-their-bound-on-the-warm-run-and-repo): `make scale`
runs each of its queries once (reported), then five more times, and the fastest of those must be
under 50 ms (`test_support::bench::first_and_best_of`; the second run still paid for the
allocator, about 55 ms). The queries: a filtered list, and every open task sorted by title, by due
date, and by project within project groups.

## Alternatives turned down

- Keep the bound on the first run and share the result rows' path and title text with the index
  (`Arc<str>`): types used across the core, the WASM and Tauri bridges and the multi-vault merge,
  for perhaps 8–10 ms, with no certainty the first run would then stay under 50 ms.
- Loosen the bound for lists of every task: the spec's 50 ms is for a query, and the test that
  ran these lists was written against it.

## Tried and abandoned

- Comparing titles without folded copies (ASCII lower-cased byte by byte while comparing):
  slower, 65 ms; each of the sort's comparisons cost more than the copies saved.
- Folding each title once, when the index reads it: no measurable gain (51–54 ms either way),
  so not kept.
