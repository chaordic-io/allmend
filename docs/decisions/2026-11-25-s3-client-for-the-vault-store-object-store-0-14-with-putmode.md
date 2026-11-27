---
title: 'S3 client for the vault store: object_store 0.14 with PutMode::Create'
date: 2026-11-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.5"]                # the docs/SPEC.md section(s)
tests: [crates/vault-store/tests/probe.rs, crates/vault-store/tests/store.rs, crates/vault-store/tests/gc.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building `crates/vault-store` (docs/proposals/sync-server.md step 1). A commit is the create-only
write of `log/<rev>.json` (`If-None-Match: *`), and the store must refuse to run where that is not
honoured (docs/spec/05-server.md "Storage"). The S3 client has to send that header reliably and
report a refused create as a distinct error, for every S3-compatible endpoint.

## Decision

`object_store` 0.14 (already in `[workspace.dependencies]`, feature `aws`), used directly through
`AmazonS3`, with `PutMode::Create` for every create-only write (`vault.json`, blobs, log objects,
snapshots, GC lease epochs, the probe key).

Checked in the 0.14.2 source (`src/aws/mod.rs`, `put_opts`, and `src/client/retry.rs`):

- With the default `S3ConditionalPut::ETagMatch` (which `Store::connect` also sets explicitly),
  `PutMode::Create` always sends `If-None-Match: *`. There is no endpoint sniffing: a custom
  endpoint gets the same request as AWS.
- A 412 (or the 304 some stores return) becomes `Error::AlreadyExists`, which the store reports
  as `StoreError::Conflict` or treats as "exists" depending on the object.
- With `S3ConditionalPut::Disabled` it returns `Error::NotImplemented` and never sends a plain put
  instead; the store maps that to `ConditionalWritesUnsupported`. So it never silently falls back to
  an unconditional write. A store that ignores the header is caught by the probe (R-3.5.8), tested
  with a header-stripping proxy in front of SeaweedFS.
- A create is not retried after a timeout (it is not marked idempotent), but it is retried after a
  5xx. A create that succeeded and then answered 5xx therefore comes back as `AlreadyExists` on the
  retry. The commit handles that: when the revision holds exactly the change being committed, the
  commit succeeds (R-3.5.11).
- Listing uses ListObjectsV2 `start-after` (`list_with_offset`), except on S3 Express directory
  buckets, where object_store filters on the client side.

Its streams are consumed with `futures-util` (0.3.34, already in the lockfile through
`object_store`). It is declared in `crates/vault-store/Cargo.toml` until it moves into
`[workspace.dependencies]`.

## Alternatives turned down

- **`aws-sdk-s3`:** the official SDK, but a much larger dependency tree (smithy runtime, its own HTTP
  stack and credential chain) for the six operations used here (E6). Its conditional-write support
  is equivalent.
- **Plain signed HTTP (`reqwest` and a SigV4 crate):** full control over headers, but it means owning
  request signing, retries, error mapping and XML listing parsing ourselves. Not needed, since
  object_store's behaviour was verified to be correct.
- **A lock object instead of conditional creates:** already turned down in
  docs/proposals/sync-server.md §4.

## Conventions taken during the build

- The GC lease is a sequence of create-only epoch objects (`gc/lease/<N>.json`), not an overwrite
  with `If-Match`. That way the store needs only the one conditional primitive the probe checks.
- GC moves blobs to `trash/` first and deletes them on a later run, because S3 has no conditional
  delete and a commit can reuse an old blob between GC's mark and its sweep (R-3.5.9).
- Create-only writes use `PutMode::Create` even for blobs, so a concurrent identical upload never
  overwrites a blob.
