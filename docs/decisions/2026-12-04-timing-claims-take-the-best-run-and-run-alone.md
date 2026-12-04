---
title: 'Timing claims take the best run and run alone; app tests wait for React to be quiet'
date: 2026-12-04
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154, R-3.6.125, R-3.6.102, R-3.2.40, R-3.3.96]
tests:
  - app/src/test/settle.test.tsx (a chain longer than four rounds settles inside act)
  - app/src/shell/insights/LocalGraph.timing.test.ts, app/src/shell/editor/math.timing.test.ts (best of 5)
  - crates/test-support/src/bench.rs (first_and_best_of)
  - crates/vault-core/src/history/activity/tests.rs (the agent week: counted in the normal run, timed in `make scale`)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 12k, the tests that failed under load in the gate of 2026-12-03 (load about 20, other
sessions' gates beside it): LocalGraph.timing "300 nodes within 200 ms" (1.9 s), LocalGraph's
first test at its `findByRole` (1,925 ms against the 1 s wait), a TaskSection test past its 5 s,
TaskList's "carries its link too" (an act warning), `scale_r_3_2_40…` (neighbourhood about 260 ms
against 200 ms) and `r_3_3_96_a_week_of_one_agent_within_budget` (8.7 s against 8 s).

## Decision

- **A timing is judged by the best of its runs** (`best` in app/src/test/timing.ts;
  `first_and_best_of` in test_support): the work timed is the same each run and a busy machine
  only ever adds to it, so the fastest run is the nearest to what the code costs. A median still
  moved with the load.
- **Timing files run one at a time** in the gate (`--no-file-parallelism` for app/ and the WASM
  adapters): a timing taken while another file runs measures the machine.
- **A timed benchmark runs in `make scale` only** (release build, one test at a time): the agent
  week's timing moved there (`scale_r_3_3_96…`), its counting stays in the normal run; in the
  parallel, coverage-instrumented debug run it measured the machine.
- **Waits are bounds, not measurements:** findBy*/waitFor wait up to 3 s (setup.ts), inside the
  test's own 5 s; the TaskSection test that draws 200 rows three times has 15 s, and finds a row
  by its text instead of computing the names of all 200.
- **`settle()` waits until React is quiet:** macrotask rounds inside act until two in a row commit
  nothing (counted through a DevTools hook installed before React DOM loads,
  app/src/test/reactCommits.ts), at most 50, instead of a fixed four. On a loaded machine React's
  own scheduling of work begun outside act (while a findBy waited) can take more than four rounds;
  the last update then landed outside act. Not reproduced on demand (0 of 12 runs at four times
  the CPU contention, 0 of 40 before): this is the mechanism the code allows, and the fix removes
  it whatever the cause of the delay.

## Alternatives turned down

- **Larger budgets:** the spec's budgets are claims about the code; the load is the machine's.
- **The thread's CPU time instead of wall time:** removes preemption but not a shared cache or
  memory bandwidth, and needs a platform call per language; the best run handles both well enough.
- **Retrying a failed timing:** hides a real regression as well as a busy machine.

## Open

- `scale_r_3_2_40…`'s deepest neighbourhood (a hub at depth 3, the whole 100,000-note reach)
  measured 283–297 ms as the best of 3 on 2026-12-04 with the host's load about 5 from outside
  this session: over its 200 ms bound without preemption, so either the host was slower that day
  or the operation is; to be measured on an idle machine before the bound or the code changes.
