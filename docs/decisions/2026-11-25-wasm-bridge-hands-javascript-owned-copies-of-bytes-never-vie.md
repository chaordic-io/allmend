---
title: 'WASM bridge hands JavaScript owned copies of bytes, never views into WASM memory'
date: 2026-11-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [web, sync]            # one or two of the spec's areas, e.g. invoicing
spec: ["3.12"]                     # the docs/SPEC.md section(s)
tests: [crates/vault-wasm/js/test/wasm.test.ts]                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

After the reboot on 2026-11-25 the web journeys ran in WebKit with a real profile for the first time:
completing a task wrote `Inbox.md` with the note's text surrounded by bytes of the WASM module's
memory (task titles, paths, struct bytes). Found by the main session in `make app-e2e-web`.

## Decision

The JavaScript functions the WASM module imports (`JsStorage` in `crates/vault-wasm/src/bindings.rs`)
take byte data as `js_sys::Uint8Array`, filled with a copy at the call (`Uint8Array::from(&data[..])`),
never as `&[u8]`. wasm-bindgen passes a `&[u8]` argument as a view into the module's memory; an async
storage that uses the bytes after an `await` (`DirectoryStorage` does) then reads memory Rust may have
reused or grown in the meantime. The copy costs one allocation per flushed file.

## Alternatives turned down

- **Copy in each JavaScript storage adapter before its first `await`** (as `MemoryStorage` already
  did by chance): every adapter, present and future, would have to remember it; the bridge is the one
  place that knows the bytes are borrowed.
- **Keep `&[u8]` and make the import synchronous:** the storage APIs (OPFS, File System Access) are
  asynchronous.
