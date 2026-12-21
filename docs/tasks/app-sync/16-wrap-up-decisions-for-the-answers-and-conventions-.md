---
title: 'Wrap-up: decisions for the answers and conventions, STATUS and dependent proposals'' notes, review of the changed units, the full gate (step 11)'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [docs, .agents/STATUS.md, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/06, app-sync/08, app-sync/09, app-sync/10, app-sync/12, app-sync/13, app-sync/14, app-sync/15] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [docs/proposals/app-sync.md] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Build step 11, last: decisions for every answer and convention not yet recorded; `.agents/STATUS.md`
and the notes in the proposals app sync unblocks (§"What app sync unblocks"); the proposal's
"Built" section filled and its status set to `built`; the full gate green.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
