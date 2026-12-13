---
title: 'The checks run side by side; what measures time runs alone'
date: 2026-12-13
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [tooling]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.28, R-3.6.154]
tests: [scripts/coverage.test.sh, app/src/test/timingFiles.test.ts, app/scripts/notices.test.ts, crates/vault-core/src/index/tests.rs]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-13: "Our checks are increasingly taking very long, are there approaches
or tools we could use to reduce this meaningfully without compromising on thoroughness? I've used
Bazel in the past, but don't want to jump to conclusions." Then: "I think we should try to
implement the faster checks, assuming it is indeed faster." Measured at the time on the reference
machine (16 cores): `make check` 16 min, of it the Rust tests under coverage about 7.5 min with
their 34 test programs run one after another; the web end-to-end journeys 13.4 min, one at a time.

## Decision

- `make check` runs in two passes: `check-parallel`, every step that measures no time, side by
  side (`make -j$(CHECK_JOBS)`, default 8, `--output-sync=target`); then `check-timed`, the steps
  that time themselves against a budget, one after another: `scale` (release-build benchmarks),
  `app-timing` and `wasm-timing` (the `*.timing.test.ts` files, split out of `app-test` and
  `wasm-js-test`). A failure in the first pass stops the gate.
- `make coverage` (scripts/coverage.sh): the workspace's test programs are built once, instrumented
  (`cargo llvm-cov show-env`), then run eight at a time, each in its package's folder as cargo runs
  it, and one `cargo llvm-cov report` checks the same line floor. The programs are exactly those
  `cargo metadata` lists (the script fails if the build disagrees); scripts/coverage.test.sh
  checks the list. Coverage is unchanged (94.15–94.18% of lines).
- `make app-e2e-web`: the web journeys six at a time (`E2E_WEB_WORKERS`), each in its own browser
  context, then the journeys that time frames (`TIMED` in playwright.config.ts, resizing.e2e.ts)
  alone. The desktop journeys stay one at a time (tauri-driver drives one window).
- What measures time is never in a side-by-side pass: a TypeScript budget (`withinBudget`) only in
  a `*.timing.test.ts` file (timingFiles.test.ts fails otherwise), and R-3.2.28's bounds moved from
  the coverage run (20 times the budget, debug) to a `scale_` release benchmark with the spec's own
  bounds (and see decision 2026-12-13-a-query-s-bound-is-checked-on-its-warm-run-as-search-s).
- `CARGO_MAKEFLAGS` is exported empty, so cargo uses its own job count rather than warn about
  make's job server; setup.test.sh runs without make's job-server flags.

Measured: `make check` about 7 min (was 16); coverage 351 s (was 559 s); web journeys 3.7 min
(was 13.4).

## Alternatives turned down

- Bazel: a second build system over cargo and npm, with its own rules to keep in step, for caching
  this gate mostly gets from cargo already; a large change for a gain the simpler steps give.
- cargo-nextest: it runs each test as its own process, and several of our test programs (the
  server's `db` suite, the vault-store suites) start Postgres and SeaweedFS once for all their tests;
  under nextest they would start per test. The custom harnesses (`db`, the app's `menu`) would also
  need their own runs.

## Tried and abandoned

- One `cargo test -p <package> --test <name>` per test program, side by side: slower (11 min). A
  package built on its own resolves its features differently from the workspace build, so each
  recompiled, queueing on cargo's build lock.
- The first side-by-side gate runs found three time checks that had passed only because nothing
  ran beside them: the WASM bridge's frame budgets (`wasm-js-test`'s timing pass), the live
  preview's 500-formula budget in mathPreview.test.ts, and R-3.2.28's index test in the coverage
  run. Each was moved to the timed pass, with a check that keeps it there.
