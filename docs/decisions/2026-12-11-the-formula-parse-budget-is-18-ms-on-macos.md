---
title: The formula parse budget is 18 ms on macOS
date: 2026-12-11
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [editor]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.102, R-3.6.49]  # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/js/test/wasm.timing.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from:
---

## Trigger

The first full gate run on the product owner's Mac (an M1 Max, 2026-12-11) failed only in
`make wasm-js-test`: the parse of a 2,000-line note with 500 formulas had a median of 16.1 to
16.5 ms against R-3.6.49's 16 ms (one run in four passed), also with the machine otherwise quiet.
The same test passes on the Linux desktop the budgets were set on. The product owner: "A Mac is
slower than my Linux desktop, genuinely. Can the budget be increased by 2ms for MacOS only?"

## Decision

- On macOS (`process.platform === "darwin"`) the formula parse test's budget is 18 ms; everywhere
  else it stays 16 ms. Only this test: the other frame-budget tests pass on the Mac at 16 ms and
  keep it.
- The measurement is unchanged: median of 15 runs after 3 warm-up runs, release WASM build.

## Alternatives turned down

- Loosening the budget everywhere: the Linux desktop meets 16 ms, so a slower parse there would go
  unnoticed.
- Optimising the formula parse first: not measured yet how much is to be won; the miss is about
  half a millisecond on one machine class, and the owner chose the budget instead.
- Reporting timings only on the Mac (as CI does for the scale benchmarks, decision
  2026-12-08-ci-reports-the-scale-benchmarks-times-the-budgets-are-enforc): a slower parse on the
  Mac would then never fail anywhere.
