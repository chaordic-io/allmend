---
title: 'Find the intermittent failures: allmend-server exiting before ready in syncclient, and a coverage run''s failing test program'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/attachments/Attachments.test.tsx, app/src/shell/tasks/TaskList.test.tsx, app/src/shell/search/PdfSearch.test.tsx, app/src/shell/updates/Updates.test.tsx, scripts/coverage.sh, scripts/coverage.test.sh, crates/test-support, crates/vault-core/tests/syncclient, Makefile, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.28]             # the docs/SPEC.md section(s)
acceptance: [crates/test-support/src/server.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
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
