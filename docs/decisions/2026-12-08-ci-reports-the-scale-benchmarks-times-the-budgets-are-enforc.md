---
title: CI reports the scale benchmarks' times; the budgets are enforced on the reference machine
date: 2026-12-08
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [quality]              # one or two of the spec's areas, e.g. invoicing
spec: ["6"]                  # the docs/SPEC.md section(s)
tests:
  - crates/test-support/src/bench.rs (a_budget_fails_unless_only_reported)
  - crates/vault-core/src/lib.rs (benchmarks_are_named_for_make_scale)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

With the runner's disk freed (2026-12-08), CI's gate reached `make scale` for the first time and
6 of 7 benchmarks failed on their time budgets only, every result correct: search warm 66 ms
(budget 50), a scorecard 64 ms (50), the activity's cold read 544 ms (400), the 1,000,000-record
absorb 91 s (60), a three-step neighbourhood 222 ms. The reference machine (Ryzen 7 8845HS) meets
every budget; GitHub's standard runner (4 shared vCPUs) is 1.2 to 2 times slower and varies from
run to run. Offered four options, the product owner chose the recommended one: "yes".

## Decision

The spec's release-build time bounds are budgets for the reference machine, where every verified
point runs `make check`, and fail there. Every scale benchmark checks its times through
`test_support::bench::within(what, took, budget)`; with `ALLMEND_SCALE_BUDGETS=report` (set by
CI's gate job) a time over budget prints `perf: over budget (reported only): …` instead of
failing. The benchmarks' results (counts, answers, first run equals warm run) are asserted either
way. Any other value of the variable fails, so a typo can't switch the budgets off; and
`benchmarks_are_named_for_make_scale` refuses a bare time assert in a `scale_` benchmark, so a new
one can't bypass the switch. SPEC section 6.

## Alternatives turned down

- **Scale the budgets on CI** (×2.5): a shared runner's speed varies between runs, so the step
  would be flaky, and loosening a bound until CI is green is the fix the rules forbid.
- **A larger or dedicated runner:** costs money and is still not the reference machine.
- **Leave `scale` out of CI:** CI would no longer check the benchmarks' results either.
