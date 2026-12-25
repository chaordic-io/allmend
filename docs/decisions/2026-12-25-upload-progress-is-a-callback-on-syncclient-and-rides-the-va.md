---
title: 'Upload progress is a callback on SyncClient and rides the vault''s syncStatus event'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.34, R-3.6.170]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/client.rs r_3_4_34_an_upload_tells_its_progress_batch_by_batch, crates/vault-core/src/sync/client.rs r_3_4_34_progress_never_goes_back, app/src-tauri/src/sync/mod.rs r_3_4_34_an_upload_tells_how_many_files_are_up, app/src-tauri/src/sync/status.rs r_3_4_34_an_uploads_progress_crosses_the_bridge, app/src/shell/settings/VaultSync.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/26            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner answered A15 (and A38, A43) on 2026-12-25: Upload shows "Uploading N of M
files" from the round's batch progress the shell sends
(docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md). The
round in `SyncClient` told nobody how its push went, so task app-sync/26 had to get the counts out.

## Decision

- `SyncClient::with_push_progress(f)` sets a callback `f(pushed, to_push)`, called on the round's
  own thread once the round has listed its changes and after each batch the server committed, each
  count once and only when it changed; a round that pushed everything ends with the two equal, and a
  round with nothing to push calls nothing. Only the client the shell makes for Upload's first round
  has one; the runner's, the CLI's and the web client's rounds are as before.
- The counts are files (ops), not bytes: one op is one file put, deleted or moved.
- The desktop shell sends them as the vault's `syncStatus` core event in the state `syncing` with
  `progress: {done, total}` (`SyncView::uploading`), and the Upload dialog shows them while its call
  runs (`vaultSync.uploadProgress`).

## Alternatives turned down

- **A new `CoreEvent` variant for progress:** `app/src-tauri/src/core.rs` and the page's event
  handling would both change, for counts that belong to the vault's sync state anyway; the existing
  `syncStatus` event already reaches the page per vault.
- **A progress type exported from `vault_core::sync`:** the callback takes two counts, so no new
  public type (and no change to the module's re-exports) is needed.
- **Progress in `SyncStatus::Syncing`:** the status is read by every caller of the client and polled
  by the runner; a callback tells each batch as it happens, without polling, and leaves the status
  enum as it is.
- **Bytes uploaded rather than files:** the owner's wording is files, and the round's batches are
  counted in ops.
