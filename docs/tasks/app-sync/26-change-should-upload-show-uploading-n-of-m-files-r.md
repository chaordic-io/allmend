---
title: 'Change: Should Upload show ''Uploading N of M files'' → Report batch progress from the round'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync/client.rs, crates/vault-core/src/sync/runner.rs, app/src-tauri/src/sync, app/src/shell/settings/VaultSync.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/core/types.ts, app/src/platform, app/src/i18n/locales] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a15' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
---

## Brief

Should Upload show 'Uploading N of M files'? Answer: Report batch progress from the round (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a15). Where: — built (task app-sync/04 · app/src-tauri/src/sync/mod.rs sync_upload). §3.2 marks it a convention. Showing progress needs progress callbacks out of SyncClient's round.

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
