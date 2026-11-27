---
title: 'Sync client: state-based local changes, wire types in vault-core, blocking HTTP transport'
date: 2026-11-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: ["3.4.1"]              # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests.rs, crates/vault-core/tests/syncclient/]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building the sync client of phase 2 ("do phase 1 and phase 2 in full now. Follow the discipline
workflow and approach.", product owner, 2026-11-25), with the coordinator's brief to move the sync
wire types into one place (E2), keep the server crates free of the file watcher, and put the
transport behind a trait.

## Decision

- **Wire types live in `vault_core::sync::wire`** (revisions, blob hashes, vault ids, store paths,
  actors, changes, manifests with their compare-and-swap). `vault-store` re-exports them under the
  same names, so its API and JSON did not change; its own objects (`VaultMeta`, `Snapshot`,
  `FORMAT_VERSION`) stay there. The wire `Actor` stays a separate type from `history::Actor`, with a
  documented mapping (R-3.4.27), because local history has kinds the server never records.
- **Local changes are state-based**: the files that differ from their bases (the server's files at
  the last pulled revision) are the pending changes. There is no separate offline queue to keep
  consistent with the files; edits by any program while nothing ran are found by the same scan.
  Renames are inferred from a delete plus a new file with the same content.
- **Pull replays the log on the bases**, then reconciles each changed file once (one merge per file
  per pull, not per change); a log that does not continue the bases falls back to the head
  manifest.
- **Transport is a blocking trait** (`SyncTransport`); the core has no async runtime. The native
  HTTP transport is blocking `reqwest` 0.13 with rustls (already in the lockfile through
  `opentelemetry-otlp`), behind the non-default cargo feature `http`, because its TLS stack
  (`aws-lc-rs`) does not cross-compile for every portability target. The browser transport comes
  with the web client.
- **Features**: `watch` (default, `notify`) and `http` (off). The server crates use
  `default-features = false`.
- **Client change ids** are saved with a hash of the ops before each push and reused only for
  those ops, so a lost answer is replayed by the server (R-3.4.25).

## Alternatives turned down

- **An explicit queue of pending ops:** a second record of the same facts as the files, which
  drifts as soon as an editor or agent changes a file while the app is closed.
- **One definition by making the store's types the source:** the client (and WASM) would depend on
  the store crate and through it on `object_store` and `tokio`.
- **One actor type for wire and history:** the server's three kinds would have to accept `app`,
  `cli`, `system` and `external`, which it never records.
- **`ureq`:** a second HTTP stack next to the `reqwest` already in the tree.
- **The HTTP transport on by default:** `make portability` (Android, iOS, Windows checks) would
  need cross C toolchains for `aws-lc-sys`.

## Conventions taken during the build

- The end-to-end test builds `vaultd` into `<target>/vaultd-e2e` so it never waits on the lock of
  the running test build.
- vault-core's dev-dependency on itself with `features = ["http"]` turns the HTTP transport on for
  its tests.
