---
title: 'Co-editing: co-authors on a session''s writes and undoing a session as a whole in Changes'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/history, crates/vault-core/src/sync, crates/vault-wasm/src, crates/vault-store, crates/allmend-server, app/src/core, app/src/shell/changes, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.176]            # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/history/tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Proposal §3.15 and §Q16 (a): live co-editing records only the writer of a session's save. Add the
co-authors (everyone whose edits went into it) to the history record and to the push, so Changes names
them and can undo a session as a whole (per-user undo inside a session is built). Task 15 left this
out: it reaches history, the push, vault-wasm, vault-store and the server. Keep the history format's
round-trip (proptest) and the server's tenant isolation tests.

Read first: docs/proposals/app-sync.md (accepted; every question answered), CLAUDE.md, and the
decisions on app sync (`discipline decisions search app sync`). Mark anything the spec leaves open as
"(assumed <date>, not confirmed)" and report it.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
