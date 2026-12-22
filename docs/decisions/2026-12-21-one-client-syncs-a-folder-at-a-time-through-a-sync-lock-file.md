---
title: 'One client syncs a folder at a time through a sync lock file; the runner skips, explicit syncs wait'
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.21, R-3.4.26]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests/lock.rs, crates/vault-core/src/sync/http.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/01            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Step 1 of the accepted app-sync proposal (docs/proposals/app-sync.md §3.3 "One client per folder
across processes", a convention accepted with the proposal on 2026-12-19). Once the desktop app
runs a `SyncRunner` per vault, the app, `allmend watch`, `allmend sync` and a stdio MCP agent can
all sync one folder; the round lock was per client (an in-process mutex), which R-3.4.21's "one
client syncs a vault at a time" had assumed was enough. The same step adds the proposal's extra
round triggers and the signed-out and access-lost states (§3.3, §3.4).

## Decision

- `Fs::sync_lock(wait)` is the folder's sync lock, apart from the write lock (`with_lock`,
  R-3.3.7): a round or a confirmed write takes it once, for its whole length, after the client's
  own round mutex; the round's writes take the write lock inside it as before. It returns a boxed
  guard (`Box<dyn Send + Sync>`), released when dropped.
  - `NativeFs`: a kernel lock (`flock`, `LockFileEx` through `std::fs::File::lock`) on
    `.allmend/local/sync/sync.lock`, opened anew for each call, so two clients in one process
    exclude each other as two processes do, and a crashed holder's lock goes with its process.
  - `MemoryFs`: an in-process flag with a condition variable, so clients sharing one storage take
    turns; in the browser, which cannot block its one thread, a waiting call answers "held"
    (`SyncError::Locked`, retried) instead of waiting.
  - Every other storage (the server's store, the browser's mirror) grants it at once by the
    trait's default: one client reaches it, and the browser's tabs get a Web Lock per vault in
    step 9.
- `SyncClient::sync` and `confirmed` wait for the lock. `SyncClient::try_sync` answers `Ok(None)`
  at once when another client holds it, leaving the status as it was; the runner uses it, and
  retries a skipped round with the same backoff as a failed one, without a round result.
- `SyncStatus` gains `SignedOut` (401, `TransportError::Unauthorized`) and `AccessLost` (403 or
  404, `TransportError::Forbidden`); offline keeps its pending count; the report keeps its skipped
  and too-large files.
- `RunnerOptions::interval` (5 minutes): a round runs when that long passed since the last one,
  except after a failure a retry cannot mend (signed out, access lost, a protocol error), which
  waits for the next edit, event or `sync_now` as R-3.4.26 already said. `sync_now` is the hook
  the shells call on window focus and wake.
- `HttpTransport`'s event request carries a 30 s timeout (`EVENT_SILENCE`, twice the server's 15 s
  keep-alive). In blocking `reqwest` a request's timeout bounds the answer's headers and then each
  read of the body, not the stream as a whole, so a stream silent for 30 s ends with an offline
  error and the runner reopens it with its usual backoff.

## Alternatives turned down

- **The write lock (`write.lock` and its lease folder) for rounds too:** a round holds its lock for
  seconds to minutes across the network, while every local write, from any program on the folder,
  takes the write lock; holding it for a round would stall the app's edits behind a slow server.
- **The lease folder (`write.lock.d`) as well, for VM shared folders:** the clients that sync one
  folder run on the one computer that holds it; a VM's sandboxed agent writes through the folder
  and syncs nothing. The kernel lock is enough, and a crashed holder never leaves a stale lock.
- **The runner waits for the lock like an explicit sync:** the holder pushes this folder's edits
  anyway, and a blocked runner thread could not stop or answer `sync_now` until the other client
  let go.
- **A lock file in `.allmend/local/` beside `write.lock`:** the proposal places it with the sync
  state in `.allmend/local/sync/`, which is never synced, listed or watched either.
- **The stalled stream detected in the runner, with a timer thread per stream:** the blocking
  iterator cannot be interrupted from outside without closing the connection; the transport's
  read timeout ends it where it blocks.
- **The interval round after every failure:** it would retry a revoked token or a removed vault
  every 5 minutes, against R-3.4.26's rule that such failures wait for an edit or event.

## Conventions taken during the build

- The lock file's name, `sync.lock`.
- A runner round skipped for the lock sends nothing on `rounds()`; the shell sees the next round
  that runs.
