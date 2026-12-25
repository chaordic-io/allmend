---
title: 'A storage-quota refusal in a sync round is the server''s refusal with its code, not access lost'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.26, R-3.6.169, R-3.8.21] # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests/quota.rs, crates/vault-core/src/sync/http.rs, app/src-tauri/src/sync/mod.rs, app/src-tauri/src/sync/status.rs, app/src/shell/settings/VaultSync.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/42            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/42: since task app-sync/32 the server refuses a blob upload past the account's
storage quota with 403 `quota_exceeded` (R-3.8.21), and vault-core's HTTP transport turned every
403 into `TransportError::Forbidden`, then `SyncError::ReadOnly`, so the desktop app said the
vault was read-only. R-3.6.169 says a quota refusal is said as that limit of the account.

## Decision

- `HttpTransport` reads the body of a 403: `quota_exceeded` stays the server's refusal,
  `TransportError::Server { status: 403, code: "quota_exceeded" }` (`QUOTA_EXCEEDED`,
  `TransportError::is_quota_exceeded`); any other 403, and every 404, is still `Forbidden`.
- A refused write that is the quota is `SyncError::Quota`: not retried with backoff, no access
  lost, no read-only, the link's check left on (a quota passes; read-only ends the link because
  it never does), the role and waiting edits kept. The status is `SyncStatus::Error` with the
  error's words, which name the code.
- The desktop shell words it by code: `sync_error` answers `refused` with field `quota` and
  server code `quota_exceeded` (as every other quota refusal, R-3.6.169), and the status view
  sends `code: "quota"`, read from the words as `agentSignIn` is. Settings → Vaults words it as
  `sync.errorQuota`.

## Alternatives turned down

- A new `TransportError::QuotaExceeded { quota, limit }` variant carrying the body's `quota` and
  `limit`: `vault-cli` matches `TransportError` exhaustively (`transport_failure`), and
  `vault-mcp`, `vault-cli` and `vault-wasm` build `Server { status, code }` literally, all outside
  the task's paths. The wording does not name the number, so the code is enough; a follow-up can
  add the variant with those crates.
- A new `SyncStatus::Quota` variant: `vault-wasm`'s view matches `SyncStatus` exhaustively.
- A side channel on the transport remembering the last refusal's body: racy and hidden.
- Keeping the 5-minute round on after a quota refusal: it would upload the refused blob again
  every interval; the round waits for the next edit, event or `sync_now`, as other refusals do.
