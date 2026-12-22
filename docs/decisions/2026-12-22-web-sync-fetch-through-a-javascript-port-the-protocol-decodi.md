---
title: 'Web sync: fetch through a JavaScript port, the protocol decoding duplicated in vault-wasm for now'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, web]            # one or two of the spec's areas, e.g. invoicing
spec: ["3.12"]               # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/src/sync.rs, crates/vault-wasm/js/test/http.test.ts, crates/vault-wasm/js/test/sync.test.ts, app/src/core/webSync.test.ts, app/src/core/webServer.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: docs/tasks/app-sync/07-web-fetch-transport-and-event-stream-in-vault-wasm.md # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

App sync step 9 (docs/proposals/app-sync.md §3.13): "The web transport calls `fetch` through
`wasm-bindgen`. Events come through a streamed `fetch` of `GET /events`, with the cookie sent." The
task owns `crates/vault-wasm`, `app/src` and the docs; not `crates/vault-core`, not
`app/src-tauri`, and not `Cargo.lock`.

## Decision

- **The transport is Rust, the wire is JavaScript.** `crates/vault-wasm/src/sync.rs` holds
  `FetchTransport`, vault-core's `AsyncTransport` over a small `Http` port (`send` a request,
  `stream` one whose body is read in chunks). Everything the protocol decides is there and tested
  natively, also against a real `allmend-server` (E5): the paths, the headers, the trace per round,
  what each status means, the push's conflict bodies, the event-stream parser (a property test over
  every way of cutting the body), the status view and the claim confirmation. The browser side
  is `SyncHttpLike` (`crates/vault-wasm/js/src/http.ts`, `fetchHttp`): `fetch` on the page's origin
  with `credentials: "same-origin"`, `cache: "no-store"`, and an `AbortController` per stream so a
  silent stream can be cancelled. The bindings (`src/bindings/web_sync.rs`) only cross the
  boundary: the same pattern as the storage bridge
  (2026-11-25-web-client-storage-bridge-in-memory-mirror-flushed-through-j).
- **`X-Allmend-Client: web` on every request**, not only on the ones that change something: the
  server needs it only on those (R-3.8.17), but one rule is simpler to test and costs a header.
- **The loop is TypeScript** (`app/src/core/webSync.ts`): triggers, backoff, the stream's silence
  timer, and the Web Lock per vault around each round (`withSyncLock`, lock name `sync:<storage id>`,
  apart from the flush lock `vault:<id>` the round's flush takes inside it). The round runs beside
  the client's queue on the mirror, then the client flushes; the round never holds the session
  across an await.
- **Duplicated for now, to move in the wrap-up:** the protocol decoding (`error_of`, the push
  conflict body, the server role lookup, `touched`, the status `view` and its JSON shape,
  `confirm_claim`, and the event-stream parser `EventParser`, which repeats `SseEvents` and
  `parse_event` rule for rule) mirror `vault_core::sync::http` and `app/src-tauri/src/sync/{status,claims}.rs`,
  which this task may not change. They belong in vault-core, shared by both, once a task owns it;
  for the events, the chunk-fed `EventParser` moves there and `SseEvents` feeds it its lines, so
  one parser decides what a new event kind means on the web and on the desktop.
- **Each request is given up after 60 s** in `fetchHttp.send`, the native transport's `TIMEOUT`,
  and counts as no answer (offline): a request nobody answers would otherwise hold the vault's
  sync lock in every tab (R-3.12.11).

## Alternatives turned down

- **`web-sys` `fetch` called from Rust:** needs new crate features and Cargo.lock entries outside
  the task, and puts the stream reading (`ReadableStream` readers) in Rust where it can't be tested
  natively; the port keeps the browser API in a 90-line TypeScript file with its own tests.
- **`EventSource` for the event stream:** sends no custom header and can't be cancelled and
  reopened on our own silence timer with a fresh trace; a streamed `fetch` is what §3.13 names.
- **The round inside the client's queue (`client.write`):** every read and write would wait for
  the network; the mirror and journal already make a write beside the queue safe (R-3.12.2).
- **A `SharedWorker` running one sync for all tabs:** not in Safari on iOS until recently, and a
  second code path; a Web Lock per vault gives the same "one round at a time" (§3.13).
- **Moving the shared decoding into vault-core now:** outside the task's paths.

## Conventions taken during the build

- The round's failure crosses the boundary as a value (`SyncRound.error` with `code`, `retry`,
  `reached`, `paths`), not a rejection; a rejection means the round couldn't run at all (the
  storage failed), which is reported.
- The web's server vault downloads live in OPFS folders `server-<server vault id>`, keyed in the
  page as `server:<id>`, their write-ahead copy under the same key.
- A sign-out whose request comes back 401 counts as told: the server has no sign-in left to end.
- Disconnect runs under the vault's sync lock, after any round in flight: a round that ended after
  it would save its sync state again.
- A folder whose remote names another origin starts no sync: the transport's paths are
  same-origin, so its rounds would ask this server for another server's vault id.
- A server vault's browser folder counts as downloaded by its remote (`.allmend/local/remote.json`,
  which the download writes last), not by its config. Only a download marked as started and not
  finished (`web-server-downloads` in the page's storage) is cleared and fetched again; the mark
  goes once the remote is written (even when opening the vault then fails) or seen in the folder.
  A folder with a config and no remote (a vault disconnected here) opens as it is and is never
  cleared (R-3.12.12, E13).
- Every account request and the `/healthz` probe carry `X-Allmend-Client: web` and a random
  W3C `traceparent` (`webHeaders` in `app/src/core/webServer.ts`), as the transport's do.
