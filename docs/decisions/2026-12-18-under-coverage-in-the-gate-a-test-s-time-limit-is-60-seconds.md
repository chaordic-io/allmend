---
title: 'Under coverage in the gate, a test''s time limit is 60 seconds'
date: 2026-12-18
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [tooling]              # one or two of the spec's areas, e.g. invoicing
spec: []                     # the docs/SPEC.md section(s)
tests: [app/src/test/testTimeout.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

`make check` failed on 2026-12-18 with two app tests past Vitest's 5 s limit: Subtasks "starts a
long list with its parents folded" and Views "pages the feed". Alone each takes about 0.45 s. The
same two timed out in CI's gate on 2026-12-14 under -j8 on a 4-core runner. In `make check`'s
parallel pass, `app-test` (Vitest under coverage, a worker per core) runs beside the Rust coverage,
the smoke tests and the other checks, so a heavy test gets a sliver of a CPU.

## Decision

Under `--coverage` (the gate's `app-test`), `testTimeout` and `hookTimeout` are 60 s
(`app/vite.config.ts`). Every other run keeps Vitest's 5 s and 10 s, so a slow test still shows
while developing. This follows decision
2026-12-13-the-checks-run-side-by-side-what-measures-time-runs-alone: the parallel pass measures no
time, and a 5 s wall-clock limit there measured the machine's load. Timing claims stay in the timed
pass. `app/src/test/testTimeout.test.ts` pins both values.

## Alternatives turned down

- Fewer Vitest workers in the gate: slower on an idle machine, and still no bound on what the
  other checks take.
- Longer limits on the two tests alone: the next heavy test would fail the same way.
- `app-test` in the timed pass: about 90 s more on every gate.
- Running the gate again until it is green: not a fix (CLAUDE.md).
