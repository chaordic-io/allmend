---
title: 'Find the intermittent failures: allmend-server exiting before ready in syncclient, and a coverage run''s failing test program'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/attachments/Attachments.test.tsx, app/src/shell/tasks/TaskList.test.tsx, app/src/shell/search/PdfSearch.test.tsx, app/src/shell/updates/Updates.test.tsx, scripts/coverage.sh, scripts/coverage.test.sh, crates/test-support, crates/vault-core/tests/syncclient, Makefile, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.28]             # the docs/SPEC.md section(s)
acceptance: [crates/test-support/src/server.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T18:18:57.571Z'
base: cc78b5ddf8810dc594811970a532ee3700550604
built: '2026-12-22T19:02:02.341Z'
built-tree: 24b6fa0dbf17c144c0286edeb48870ab332954b3
units: [app-ui, app-ui-tasks, infra, test-support]
blocked-by:
---

## Brief

Two failures seen once during the build loop of 2026-12-22 and not explained (CLAUDE.md "Every
failure is ours": find the root cause, fix it, add a regression test; re-running is not a fix).

1. In a combined `cargo test -p vault-core -p vault-wasm` run, syncclient's e2e::r_3_3_72 failed
   because allmend-server exited before it was ready (crates/test-support/src/server.rs, `exited`
   panics on any exit other than a taken port). The log was not kept. Reproduce under load (run the
   syncclient suite in parallel with other cargo builds, or many times with `--test-threads` high),
   capture the server's log, and fix the cause in the harness or the server start-up.
2. One `make check` run failed in `make coverage` with "Error 123: a test program failed"; no log
   kept; later runs passed. It overlapped other cargo builds (file-lock waits). Find which test can
   fail under load (run coverage while another build runs; check for fixed ports, timeouts and
   shared temp paths), fix it, and make the Makefile keep the failing test's output if it doesn't.

3. The coverage failure struck again on 2026-12-22 (verifying app-sync/18); scripts/coverage.sh now keeps a
   failing program's whole output in target/coverage-failures.log, so run the gate (or `make coverage`
   under load) until it names the program, then fix that.
4. The same kind of act warning hit twice on 2026-12-22 (syncPeople.test.tsx, ServerPanel.test.tsx):
   `vi.useFakeTimers({ shouldAdvanceTime: true })` lets the app's timers fire between acts on a loaded
   machine. syncPeople.test.tsx was changed to move the clock only inside act (see its comment). Do the
   same in the remaining uses: Attachments.test.tsx, TaskList.test.tsx (2), PdfSearch.test.tsx (3),
   Updates.test.tsx (2), unless one truly needs the real clock (then say why in a comment).

If a cause can't be found after a real attempt, make the harness keep the log of the next failure
(so the next one names itself) and report what was tried. Do not add retries.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Decision 2026-12-22-the-coverage-run-builds-into-its-own-target-folder records the causes found and
what was tried.

- Coverage: `scripts/coverage.sh` built in `target/debug`, shared with every other cargo run in
  the tree; its `clean` deleted a concurrent `cargo test`'s programs (reproduced) and a concurrent
  build could replace or remove the programs it ran (the "Error 123"). It now builds in
  `target/coverage` (pinned by `scripts/coverage.test.sh`); a coverage run beside three syncclient
  loops then passed, and the loops too (they all failed before).
- syncclient: not reproduced (24 suite runs under CPU load, 12 beside a coverage run, 3 combined
  vault-core + vault-wasm runs beside a cold build, 1421 binary starts during 5 rebuilds). Found
  on the way: the coverage wrapper reached the e2e server's build and left it instrumented; now
  removed (test `the_server_is_built_without_the_test_runs_build_settings`). An exit before ready
  now leaves a report in `target/allmend-server-failures/` naming the test, the program, whether
  the binary was replaced since this process built it, the config and the log (test
  `an_exit_before_ready_is_kept_in_a_file_that_names_it`).
- Act warnings: the four files' fake clocks no longer follow the real one; time passes only inside
  act. Where a test then needs userEvent (which waits on a timer of its own), it returns to the real
  clock once the fake one has done its part (Updates); TaskList's toast test takes the fake clock
  only after the app is open.
