---
title: 'CI reports the TypeScript timing tests'' times too'
date: 2026-12-12
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [quality]              # one or two of the spec's areas, e.g. invoicing
spec: ["6", R-3.6.49, R-3.6.102, R-3.6.125] # the docs/SPEC.md section(s)
tests: [app/src/test/budget.test.ts, app/src/test/timingFiles.test.ts] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

CI's gate failed on the WASM frame budgets (crates/vault-wasm/js/test/wasm.timing.test.ts): the
median parse of a 2,000-line note took 18.8 ms against 16 ms, with 500 formulas 20.9 ms; about 9
and 12 ms on the reference machine. The owner, 2026-12-12: "I think the performance tests are very
liable to fail randomly on weak, randomly assigned CI boxes on free GH Actions. Any thoughts on how
to mitigate, without compromising our local performance checks?" Offered the extension below; the
owner: "Yes, go ahead".

## Decision

Decision 2026-12-08-ci-reports-the-scale-benchmarks-times-the-budgets-are-enforc, extended from the
Rust scale benchmarks to every TypeScript timing test (`*.timing.test.ts` in the app and the WASM
bridge). They check their times through `withinBudget` (crates/vault-wasm/js/test/budget.ts, the
twin of test_support::bench::within; the app re-exports it from src/test/timing.ts): a time over
its budget fails, unless `ALLMEND_SCALE_BUDGETS=report`, when a `perf: over budget (reported
only)` line is printed instead; any other value fails. The tests' checks of what they computed run
either way. Only CI's gate step (check.yml) sets the variable; app/src/test/budget.test.ts fails if
the Makefile, release.yml, mise.toml or the setup script set it, so `make check` on the reference
machine enforces every budget at each verified point. The budgets themselves are unchanged.

## Alternatives turned down

- Larger budgets on CI: 16 ms would stop meaning one frame, and a runner's speed varies from run to
  run, so it would still fail at random.
- Retrying a timing test until it passes: it hides real regressions ("every failure is ours").
- Skipping the timing tests on CI: their checks of what was computed would stop running there too.
- Larger or self-hosted runners: they cost money and are still not the reference machine.
