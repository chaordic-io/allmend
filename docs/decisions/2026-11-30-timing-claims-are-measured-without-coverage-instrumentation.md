---
title: Timing claims are measured without coverage instrumentation
date: 2026-11-30
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, tests]                     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.102]                     # the docs/SPEC.md section(s)
tests: [app/src/shell/editor/math.test.ts, crates/vault-wasm/js/test/wasm.timing.test.ts, app/src/test/timingFiles.test.ts]                   # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---
## Trigger

The notes round's math step pinned R-3.6.102 ("KaTeX draws 500 formulas in under 100 ms") with a
test. The gate runs the app's tests only under v8 coverage (`make app-test`), where the same work
took 100–139 ms (about 40 ms without): v8's precise coverage counts every block run, KaTeX's own
code included, so a timing taken under it measures the instrumentation.

## Decision

A test of a timing claim that coverage can't measure skips itself under coverage
(`it.skipIf(UNDER_COVERAGE)`, `app/src/test/timing.ts`; vite.config sets `ALLMEND_COVERAGE` when
the run has `--coverage`), and `make app-test` runs its file again without coverage, so the gate
still pins the claim at its real bound. Frame-budget tests of our own code that pass under coverage
(16 ms, `src/test/frameCost.ts`) stay in the coverage run.

The same holds for the WASM bridge's frame budgets (R-3.6.49, R-3.6.102 in
`crates/vault-wasm/js/test/wasm.timing.test.ts`): under `make wasm-js-test`'s coverage the 2,000-line
note with 500 formulas took a median of 16.0 ms against about 12 ms without (2026-12-01), so they
skip themselves there and the target runs them again without coverage. Both sides use one
mechanism: a timing test lives in a file named `*.timing.test.ts`, which the target runs again
(`npx vitest run .timing.test.`), and one guard test (`app/src/test/timingFiles.test.ts`, over
`app/src` and `crates/vault-wasm/js/test`) fails when a file that uses `UNDER_COVERAGE` is named
otherwise. A title filter (`-t "within one frame"`) was tried for the WASM side and
abandoned: a new or reworded title would have been skipped in both runs without a warning.

## Alternatives turned down

- Raising the bound under coverage (a factor): it would pin a number nobody claimed, and loosen the
  test the rule exists for.
- Leaving it in the coverage run: `make check` would fail on the instrumentation, not the code.
- Moving all timing tests to a separate run: more moving parts for one test; the pattern scales by
  naming further files in the Makefile line.

## Where

R-3.6.102; `app/src/test/timing.ts`; `Makefile` `app-test` and `wasm-js-test`;
`crates/vault-wasm/js/test/wasm.timing.test.ts`, `app/src/test/timingFiles.test.ts`.
