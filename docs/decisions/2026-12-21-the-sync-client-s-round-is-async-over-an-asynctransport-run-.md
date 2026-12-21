---
title: 'The sync client''s round is async over an AsyncTransport, run natively on the calling thread'
date: 2026-12-21
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.28, R-3.4.26]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests.rs, crates/vault-core/src/sync/exec.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/app-sync.md
---

## Trigger

Step 8 of the accepted app-sync proposal (§4.3, "an async `SyncTransport`, one client, `block_on`
natively", a convention the owner accepted with the proposal on 2026-12-19). The web client needs
the sync round, and in the browser the network only answers through `fetch`, which is async. The
owner started the build on 2026-12-21: "I think we can proceed with the web- and sync proposal now."

## Decision

- `SyncTransport` (blocking, with the event stream) stays as it is: `HttpTransport`,
  `MemoryTransport` and every test's transport keep implementing it unchanged.
- A second trait, `AsyncTransport`, has the same calls without the event stream, each returning a
  boxed future that is not `Send` (the browser's `fetch` futures aren't). It is `Send + Sync` where
  there are threads (`MaybeSendSync`) and has no bounds on wasm32.
- `Blocking` adapts a `SyncTransport` to it: each call runs when its future is made, and the future
  is ready at once.
- `SyncClient` holds an `AsyncTransport`. Its one round (`sync_async`) and confirmed write
  (`confirmed_async`) are async; natively `sync` and `confirmed` keep their signatures and run them
  with `block_on`, our 20-line poller that parks the calling thread while a future waits. Over
  `Blocking` nothing ever waits, so a round runs as the plain call it was. `SyncClient::new` takes
  a blocking transport as before; `new_async` takes an async one.
- The runner reads the event stream from the blocking transport the client was made with
  (`blocking_transport()`); a client made on an async transport has none there, and syncs when asked.
- The round lock is `futures_util::lock::Mutex` (already in the tree through `vault-wasm`,
  `vault-store` and the server), held across the round's awaits: two rounds awaited at once on one
  thread never interleave, which a `std` mutex would either allow to deadlock or not express.

## Alternatives turned down

- **A sans-IO client** (the core returns "fetch these", the shell performs them): the cleanest for
  every platform, but a rewrite of the 1,340-line client. Kept in mind for mobile (proposal §4.3).
- **The client in a Web Worker with synchronous XHR:** the session and mirror live on the main
  thread, and synchronous XHR is a legacy path (proposal §4.3).
- **An async copy of the client for wasm only:** two implementations of the protocol (E2).
- **`SyncTransport` itself made async**, every blocking transport and test transport rewritten: a
  much larger change for no gain, as `Blocking` gives the same result.
- **An executor crate (`pollster`, `futures-executor`) for `block_on`:** a new dependency for a
  20-line function (E6).
- **A `std::sync::Mutex` round lock held across awaits:** clippy's `await_holding_lock`, and on one
  thread a second round would block the thread the first needs to finish.

## Conventions taken during the build

- The async futures are not `Send`; natively they are always polled on the thread that made them
  (`block_on`), so no `Send` bound is needed.
