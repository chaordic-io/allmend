---
title: 'Change: Should Upload show ''Uploading N of M files'' → Report batch progress from the round'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync/client.rs, crates/vault-core/src/sync/runner.rs, app/src-tauri/src/sync, app/src/shell/settings/VaultSync.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/core/types.ts, app/src/platform, app/src/i18n/locales] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.34, R-3.6.170]  # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/sync/client.rs, app/src-tauri/src/sync/mod.rs, app/src-tauri/src/sync/status.rs, app/src/shell/settings/VaultSync.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a15' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T10:59:43.366Z'
base: d665a233cd0abb98b9660d4703302297ef8cc65e
built: '2026-12-25T12:18:21.557Z'
built-tree: 3cb6a7bafcc32995b21bc398f28244ef2480946d
units: [app-shell, app-ui, app-ui-core, test-support, vault-core-sync]
blocked-by:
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

- `SyncClient::with_push_progress` tells (files pushed, files to push) once the round listed its
  changes and after each committed batch; the shell's Upload sends them as the vault's
  `syncStatus` event (`syncing`, `progress {done, total}`), and the Upload dialog shows
  "Uploading N of M files" in a status line under the name while its call runs
  (decision 2026-12-25-upload-progress-is-a-callback-on-syncclient-and-rides-the-va).
- Tests: `r_3_4_34_an_upload_tells_its_progress_batch_by_batch` (two batches, then a round with
  nothing and one with one edit) and the property `r_3_4_34_progress_never_goes_back` in client.rs;
  `r_3_4_34_an_upload_tells_how_many_files_are_up` against a real allmend-server (E5);
  `r_3_4_34_an_uploads_progress_crosses_the_bridge` (the JSON the page reads); the dialog's test in
  VaultSync.test.tsx.
- Conventions: the counts are files (ops), not bytes; the progress shows in the Upload dialog only,
  not in the sidebar's indicator or the vault's row (both just say syncing meanwhile).
