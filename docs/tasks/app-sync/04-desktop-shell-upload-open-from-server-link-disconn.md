---
title: 'Desktop shell: Upload, Open from server, link, Disconnect, a runner per vault, status events, traceparent, client errors (step 5)'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, app/src/core, app/src/platform, crates/vault-core/src/sync, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/03]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.26, R-3.8.18]   # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/vaults_sync.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Build step 5: §3.2 "Connecting vaults", §3.2a "Every first sync, in every order" (all ten rows),
§3.3 (one `SyncRunner` per connected vault, focus and wake call `sync_now`), §3.8, §3.9, §3.12
(`traceparent` per round; the `reportError` port sends to `POST /client-errors` when the vault's
server is known and signed in). Tauri commands for Upload, Open from server, linking a folder when
no file differs (§3.2a row 7) and refusing otherwise, Disconnect; `syncStatus` core events per vault
(app/src/core/types.ts gains the `vault` field). Tests in app/src-tauri/tests against a real server.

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
