---
title: 'Co-editing: co-authors on a session''s writes and undoing a session as a whole in Changes'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/history, crates/vault-core/src/sync, crates/vault-core/src/vault, crates/vault-core/src/session, app/src/shell/editor, app/src/i18n/locales, crates/vault-wasm/src, crates/vault-store, crates/allmend-server, app/src/core, app/src/shell/changes, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.176]            # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/history/tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-23T17:30:56.783Z'
base: 338de6f55ff82e5d7c601b479b293adbde609b4c
built: '2026-12-23T18:30:22.635Z'
built-tree: 705ffbbc3d649c0bba680d5b2c5c13c2fbdfb3dd
units: [app-ui-core, app-ui-editor, vault-core-session, vault-core-sync, vault-core-vault-history, vault-store, vault-wasm, vaultd, vaultd-db, vaultd-http]
blocked-by:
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

The task can't be built inside the paths it owns. Should its `owns` be widened to cover the code that records, writes and shows a session's co-authors, or should the work be split into a second task that owns those paths? Answer: Widen the task's owns to also cover crates/vault-core/src/vault, crates/vault-core/src/session, app/src/shell/editor and app/src/i18n/locales (recommended). The design I would build: ChangeRecord gets `coauthors: Vec<Actor>` and `session: Option<String>`, both left out when empty, kept by compaction, and covered by the round-trip proptest. The push body and the wire Change get optional `coauthors` and `session`. The server only accepts co-authors who are `user:` members of the vault, with a cross-vault isolation test. The client groups pushes by (actor, co-authors, session). Received records keep both fields. ChangeEntry carries both. The editor passes the session's participants and its id to the writer's saves. Changes groups a session's records under 'ana and sam' and undoes exactly those records through the existing undoChanges. (agent, 2026-12-23; docs/decisions/2026-12-23-task-app-sync-22-also-owns-the-vault-and-session-history-wri.md; was docs/assumptions/app-sync.md#a137).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
