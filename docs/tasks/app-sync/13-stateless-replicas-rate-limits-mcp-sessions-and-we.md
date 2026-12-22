---
title: 'Stateless replicas: rate limits, MCP sessions and web sessions in Postgres; two-replica smoke run (step 16)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server, deploy, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.10, R-3.13.6]   # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/replicas.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T00:27:00.194Z'
base: b6be37e63f91597de6aef269ab1cc6347fe10f32
built: '2026-12-22T01:05:41.786Z'
built-tree: 32cd47881f2014e0601327849e2473be15e25260
units: [infra, vaultd, vaultd-db, vaultd-http, vaultd-mcp]
blocked-by:
---

## Brief

Build step 16: §3.18 "The server scales by adding replicas": rate limits in Postgres, MCP sessions
rebuildable with their id in Postgres, the web session in Postgres (SQLite keeps them in process);
the two-replica smoke run with one replica restarted mid-run. Spec 05 and 3.8 (R-3.8.10, R-3.13.6).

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
