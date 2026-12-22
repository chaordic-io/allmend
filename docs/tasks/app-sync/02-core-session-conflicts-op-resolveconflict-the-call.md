---
title: 'Core: Session::conflicts, Op::ResolveConflict, the callout''s local text in the merge record (step 2)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/session, crates/vault-core/src/sync/client.rs, crates/vault-core/src/vault/tests.rs, crates/vault-core/src/merge, crates/vault-core/src/ops, crates/vault-core/src/history, crates/vault-core/tests, crates/vault-wasm/src, app/src/core, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.24, R-3.4.24]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests/conflicts.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T07:39:09.319Z'
base: c357fa62379273e4839229742bc47a5b133e3eed
built: '2026-12-22T08:24:09.783Z'
built-tree: 4b422111acf207fda38150d02865adb4750cf140
units: [app-ui-core, vault-core-format, vault-core-merge, vault-core-session, vault-core-sync, vault-core-vault-history, vault-wasm]
blocked-by:
---

## Brief

Build step 2: §3.5 "Conflicts (R-3.6.24 gets its core API)" and §4.6 (Keep theirs).
- `Session::conflicts` lists the open conflict callouts and binary conflict copies across the vault
  (path, both versions' text, who and when), from the files and the merge records in history.
- `Op::ResolveConflict` keeps mine, keeps theirs, or keeps both, rewriting only the callout's lines
  (minimal writes); "Keep theirs" is refused when the local text moved on since (§Q10: disabled).
- The merge record keeps the callout's local text, so a resolution can be undone and audited.
- Expose them through vault-wasm and the app's core API types (`app/src/core`), as other session
  calls are. Property tests: resolving never drops text that is not in the chosen side; the format
  round-trips. Spec R-3.6.24, R-3.4.24.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

Task app-sync/02 has to write the callout's local text into the sync merge's history record, but the code that builds that record is outside the task's owns. Can the task also own crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs, or should it be built without the record for now? Answer: (a, recommended) Add crates/vault-core/src/sync/client.rs and crates/vault-core/src/vault/tests.rs to the task's owns. In client.rs, `let note = MergeNote { resolutions: …, dropped_duplicates: … }` (about line 1278) becomes `let note = MergeNote::of(&merged);`. vault/tests.rs::losing_due gets `..MergeNote::default()`. Task 01 is built, and no other building task owns either file now. (agent, 2026-12-22; docs/decisions/2026-12-22-task-app-sync-02-also-owns-the-sync-client-s-merge-record-ca.md; was docs/assumptions/app-sync.md#a5).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
