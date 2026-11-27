---
title: 'Web client storage bridge: in-memory mirror flushed through JavaScript'
date: 2026-11-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, format]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.12"]               # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/src/tests.rs, crates/vault-wasm/js/test/storage.test.ts, crates/vault-wasm/js/test/wasm.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building the web client (docs/proposals/sync-server.md step 6; "do phase 1 and phase 2 in full
now", product owner, 2026-11-25). `vault-core`'s `Fs` trait is synchronous (the vault, history and
the session call it inline), while the browser's storage (a picked folder through the File System
Access API, or OPFS) is reachable only through asynchronous JavaScript. Vaults are real folders
where the browser allows it (docs/decisions/2026-11-25-clients-keep-vaults-as-real-folders-on-local-disk.md),
and the index is in memory anyway (docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md).

## Decision

- `vault-wasm::mirror::MirrorFs` implements `Fs` over an in-memory copy of the whole vault
  (`.vault/local/` included), loaded at open, and journals every change. The session runs on it
  unchanged and synchronously.
- `flush` writes the journal through the JavaScript storage in order, under the vault lock (Web
  Locks across tabs). Each note write, rename or removal is checked first: the storage must still
  hold the content the mirror last saw there, else the stored version wins in the mirror, is
  recorded as an external change, and the note is reported as a conflict (the tab's change stays in
  history, E13). `.vault/local/` is written unchecked (history appends, content-addressed blobs).
- `refresh` takes in changes made outside the tab (size or modification time changed, content
  differs), recorded as external changes.
- The flush is a state machine with no JavaScript in it (`Flush::next_step/check/done`), so the
  logic is tested natively with property tests; the bindings only drive it.
- Write-ahead copy (E13; the coordinator's decision, 2026-11-25): the mirror keeps each note's
  content before its first unflushed change; the client stores those `NoteIntent`s (before and
  after) in IndexedDB before every flush, clears them when a flush leaves nothing pending, and
  replays them through `Session::replay` (3-way merge on conflict, never dropped) at the next open.
  A flush that fails part-way puts its remaining steps back in the journal.
- The release build uses `[profile.wasm-release]` (opt-level z, LTO, one codegen unit).
- The JavaScript side is one storage interface with one implementation over
  `FileSystemDirectoryHandle` (both a picked folder and OPFS are directory handles), plus a memory
  implementation for tests, and a client that serialises calls and flushes after every write.

## Alternatives turned down

- **An async `Fs` trait:** every caller (vault, history, ops, session, merge on write) would become
  async on every platform for the sake of one; the native shells, CLI and MCP have synchronous files.
- **Blocking on JavaScript promises from Rust (Atomics.wait in a worker, or a synchronous OPFS
  access handle):** `createSyncAccessHandle` exists only in workers and only for OPFS, not for a
  picked folder, and Atomics.wait needs cross-origin isolation; it would also tie the core to a
  worker architecture.
- **Writing straight through on each `Fs` call, without a mirror:** impossible synchronously, and
  reading the whole vault per request is too slow at 10,000 notes.
- **IndexedDB as the store:** turned down by the folder decision; files must stay usable by other
  tools.

## Conventions taken during the build

- A note append (rare) or a rename from `.vault/local/` to a note is journaled as a checked write.
- The targets of renames that were not written follow the storage after the flush.
- Refresh detects changes by size and modification time, then by content hash.

## Amendments

- 2026-11-27: the wasm build is now optimised for speed: `[profile.wasm-release]` uses opt-level 3
  (LTO, one codegen unit) instead of opt-level "z", so the line above no longer holds (the parse on
  every edit fits in a frame; docs/decisions/2026-11-27-a-formatting-toolbar-styling-on-every-edit-and-lists-that-co.md).
