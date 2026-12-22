---
title: 'Web: fetch transport and event stream in vault-wasm, cookie sign-in, Upload, Open, status, conflicts, claims, Web Lock per vault (step 9)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-wasm, app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/05]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.12.1, R-3.12.2]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-wasm/src/sync.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T11:26:42.688Z'
base: 9a17ae95b72df1a2e9349605a8e2bef7e67301e0
built: '2026-12-22T12:15:37.878Z'
built-tree: 0d8e3ffca111cedb22dd85be57fcf9186ef42170
units: [app-ui, app-ui-core, vault-wasm]
blocked-by:
---

## Brief

Build step 9: §3.13 "The web build" and §3.19's sync parts. In crates/vault-wasm: an
`AsyncTransport` over `fetch` (cookie credentials, `X-Allmend-Client: web` on every change, R-3.8.17)
and the event stream as a streamed `fetch` of `GET /events`; `SyncClient::new_async` on the mirror
(R-3.12.1, R-3.12.2); rounds across tabs serialised by a Web Lock per vault. The web app syncs only
with the server that serves it (§Q2): sign-in by cookie, Upload, Open, status, conflicts, claims,
client errors. Spec 3.12.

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
