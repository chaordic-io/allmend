---
title: 'Hosting: GET /info, the two doors on sign-in, invite links with the server URL, well-known discovery, [hosted] config with quotas (step 12)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server, app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/07]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.15]             # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/hosting.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T14:36:24.641Z'
base: cafce8e529c4ea30af512a047b3f58cede1011c5
built: '2026-12-22T15:09:20.245Z'
built-tree: 64748caf2e9c412cfcc346db417b482a476d6622
units: [app-ui, app-ui-core, vaultd, vaultd-db, vaultd-http]
blocked-by:
---

## Brief

Build step 12: §3.16 "Self-hosted and SaaS": `GET /info`; the two doors on sign-in (an own server
or the hosted one); invite links carrying the server URL; `/.well-known/allmend` discovery; a
`[hosted]` config with quotas, one code path (CLAUDE.md: configuration, never a second branch).
Isolation and config tests against SQLite and Postgres; spec 05 and 3.8.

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
