---
title: 'Claims confirmed in the app, actor names in Changes, desktop e2e journeys 1-6 (step 7)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src, app/src-tauri, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/05, review-answers-2026-12-21/03] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.30, R-3.6.70]   # the docs/SPEC.md section(s)
acceptance: [app/src/test/e2e/appSync.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T09:56:38.627Z'
base: 213e3466798c4a6983e8dd6bc9b3fd13a0b6cb23
built: '2026-12-22T10:53:17.046Z'
built-tree: 724dd1daf1b14be761374ff041a249c8a8f42771
units: [app-shell, app-ui, app-ui-core, app-ui-editor, app-ui-tasks]
blocked-by:
---

## Brief

Build step 7: §3.6 "Claims become server-confirmed in the app" (through
`SyncClient::confirmed`; the app's person is the account's handle, §Q7), §3.7 (actor names in the
Changes feed across devices), then the desktop end-to-end journeys 1–6 of §5 (Playwright against
the Tauri build and a real server, as app/src/test/e2e does). R-3.4.30, R-3.6.70.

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
