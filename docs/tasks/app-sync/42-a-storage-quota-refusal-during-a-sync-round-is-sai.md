---
title: 'A storage-quota refusal during a sync round is said as the account''s limit, not as read-only'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync, app/src-tauri/src/sync, app/src/shell/settings/VaultSync.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/core/types.ts, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.169, R-3.8.21]  # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Since task app-sync/32 the server refuses a blob upload past the account's storage quota with
403 `quota_exceeded` (R-3.8.21). During a desktop or web sync round, vault-core maps every 403 on a
blob upload to `TransportError::Forbidden`, then to `SyncError::ReadOnly`
(crates/vault-core/src/sync/http.rs, client.rs). So the app says the vault is read-only. SPEC
R-3.6.169 says a quota refusal "on Upload, an import or anywhere else" is said as that limit of the
account, never as access lost.

Build: keep the `quota_exceeded` code and its `quota`/`limit` body through the transport and the
sync error. The round stops without marking the vault read-only and reports the quota. The shell's
sync status and the vault's sync line show it worded as R-3.6.169 does, in all 12 catalogues.

Done when a sync round past the storage quota, against a real allmend-server with a small
`storage_per_account` (E5), reports the quota and not read-only, the vault keeps its role, and the
next round after space is freed goes on. A regression test fails without the fix.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
