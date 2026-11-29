---
title: Phase 2 — sync server with object storage as the authoritative store
status: proposal
date: 2026-11-25
area: [sync, server]
decisions: [docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about third-party behaviour marked **(verify)** must be
> checked against the primary source before the step that implements them. The spec and
> `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Local markdown is probably a good choice for local, but syncing (not sure how) to S3 compatible is
probably a good starter for five." Then: "phase ordering: actually, I think the server should come
before S3 sync, I just want us to use S3 sync as the at-rest source, so we have a very strong durable
authoritative source." (product owner, 2026-11-25)

## Summary

- Phase 2 builds `allmend-server`, the sync server. Devices sync through it. Its **vault store** is object
  storage (S3-compatible), and that store is the authoritative, durable copy of every vault. Clients
  keep plain markdown folders on local disk.
- **A revision exists once its log object exists.** The server uploads the blobs, then creates
  `log/<rev>.json` with a create-only conditional write, and only then acknowledges the push. A
  crash at any point leaves either a committed revision or nothing, plus some unreferenced blobs
  that GC removes later.
- The **account database** (SQLite for self-hosting, Postgres for SaaS) holds accounts, access and
  caches. It can lose its caches without losing vault data.
- The **merge** is the task-aware 3-way merge from docs/spec/04-sync.md. Clients do it, as before.
- Phase 2 serves one person's devices: accounts, device and agent tokens, a web client, history and
  the Changes feed with merge-based undo. Sharing, members and Postgres replicas are phase 4.
- Direct client-to-store sync, with no server, comes later on the same layout. Nothing about the
  layout has to change for it.
- Effort: about 12 sessions after phase 1.

## Assumptions

None open beyond §Q.

## Purpose fit

Multi-device use for the product owner (success measure: daily use as the only task manager by
phase 3). "No edit is ever lost" now also covers the server side: the store is the durable record,
and an acknowledged push is always in it. Crosses no non-goal.

## 1. Current state

- The design was updated for this on 2026-11-25:
  - docs/spec/04-sync.md: the model, and push via the vault store;
  - docs/spec/05-server.md: storage, the vault store layout, the probe, the account database;
  - docs/SPEC.md section 4.
- Phase 1 builds the local history with before and after blobs, and the client side of the merge's inputs.

## 2. Requirements and sources

- Create-only conditional `PutObject` (`If-None-Match: *`) returns 412 if the key exists.
  - AWS S3 supports it since 2024 **(verify)**.
  - Cloudflare R2 **(verify)**, Backblaze B2 **(verify)**, Hetzner Object Storage
    **(verify)**, Wasabi **(verify)**.
  - Google Cloud Storage uses `x-goog-if-generation-match: 0` **(verify)**.

  The startup probe (05) refuses stores that ignore the header.
- Checked locally on 2026-11-25: SeaweedFS, RustFS and VersityGW in Docker refuse a second create-only
  write (412), give exactly one winner among 16 concurrent writers in 50 of 50 rounds, and list
  correctly with `start-after`. MinIO images are no longer published
  (docs/decisions/2026-11-25-local-s3-compatible-test-store-seaweedfs-in-docker-not-minio.md).
- `ListObjectsV2` with `start-after`, to read revisions after a known head **(verify)**.
- S3 read-after-write consistency for new objects: AWS has been strongly consistent since 2020
  **(verify)**. Other providers **(verify)** each.
- MCP authorization (OAuth 2.1) for remote MCP **(verify)** the current revision.

## 3. Design

### 3.1 Write path (one push)

1. Authenticate the token, and check it may write this vault.
2. Load the head (revision and manifest) from the cache, or rebuild it from the latest snapshot plus
   the log.
3. Per-file CAS: each op's `base_hash` must match the head content of its path. Otherwise reject
   with the conflicting paths (the client pulls, merges, retries).
4. Make sure every referenced blob is in the store. Clients upload blobs first through
   `PUT /blobs/:hash`, which the server verifies by hash.
5. Create `log/<head+1>.json`. A 412 means another replica won: go back to step 2. If the ops still
   pass CAS, retry at the next revision. Otherwise return a conflict.
6. Update the cache, notify connected clients (WebSocket/SSE), and acknowledge.
7. Every 100 revisions, write `snapshots/<rev>.json` *(convention)*.

Within one `allmend-server` process, pushes to the same vault are serialised by an in-process lock per
vault, so step 5 rarely sees a 412 *(convention)*.

### 3.2 Read path

`GET /vaults/:id/changes?since=<rev>` is served from the cache, falling back to reading the log from
the store. Blobs are served or presigned from the store *(convention: presigned URLs on S3, streamed
on disk)*.

### 3.3 Crates

- `vault-store`: the S3 vault store, the probe, the layout, snapshots.
- `allmend-server`: axum, auth, accounts (sqlx over SQLite and Postgres **(verify)**), the sync API,
  notifications, remote MCP, GC.
- `vault-core::merge`: the client-side 3-way merge.
- The sync client lives in `vault-core`.

### 3.4 Durability and recovery

- If the account database is lost, accounts and access are gone but no vault data is. If only its
  caches are lost, they are rebuilt.
- `allmend-server rebuild-cache <vault>` and `allmend-server verify <vault>` check that every blob referenced by the
  log exists and matches its hash.
- Recommended in the setup guide: bucket versioning, the provider's server-side encryption, and
  backups of the account database.

## 4. Options considered

- **Revision log in the SQL database:** superseded by the product owner's decision (the database
  would be a second source of truth).
- **Direct client-to-bucket sync first:** turned down by the product owner. Kept for later, on the
  same layout.
- **A lock object in the bucket instead of conditional creates:** a crashed holder leaves the vault
  locked, and S3 has no leases.

## 5. Tests and verification

- The store against SeaweedFS (testcontainers, E5):
  - the probe;
  - commit ordering when several `allmend-server` instances push concurrently to one vault, and every
    acknowledged push is in the log;
  - crash injection between the blob uploads and the log create;
  - rebuilding from snapshots and the log;
  - GC under its lease.
- A store that ignores `If-None-Match` (a small proxy in front of SeaweedFS that drops the header) is refused.
- Merge: property tests that no text is lost and that devices converge (04).
- Cross-vault isolation tests for every data-access path (CLAUDE.md).
- A smoke test of the `allmend-server` image against a real provider (Q2).

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | `vault-store`: S3 store, layout, probe, snapshots; probe and race tests against SeaweedFS | 2 sessions |
| 2 | `vault-core::merge` with property tests | 3 sessions |
| 3 | `allmend-server`: accounts (SQLite), device and agent tokens, sync API (write and read paths), notifications | 3 sessions |
| 4 | Sync client in `vault-core`; CLI `allmend remote add`, `allmend sync`, `allmend watch`; desktop sync status and conflict cards | 2 sessions |
| 5 | History endpoints, Changes feed across devices, merge-based undo | 1 session |
| 6 | Web client (OPFS, core as WASM) | 2 sessions |
| 7 | Remote MCP (OAuth 2.1), GC, `verify` and `rebuild-cache`, image smoke test, review loop | 2 sessions |

## Q. Questions for the user

1. **Server vault store: S3-compatible only?** "Local disk should be the thing for desktops and
   mobiles" is read as: local disk for clients, and S3 for the server. Self-hosters then run SeaweedFS
   next to `allmend-server`. Marked as assumed in docs/spec/05-server.md. Options:
   - (a) S3-compatible only: one store implementation, and the same guarantees everywhere
     *(recommended)*;
   - (b) also keep a local-disk store on the server, which means a second implementation, safe on
     local disks only.

## Q-a. Answers

"Local disk should be the thing for desktops and mobiles, such that we can point something like Claude
Code at a folder. As for 1) lets use something we can test locally via docker. 2) yes, web client,
desktop or mobile is just a choice of how to interact." (product owner, 2026-11-25)

- E2EE stays out of v1 (no change).
- Provider: a store that runs locally in Docker: SeaweedFS
  (docs/decisions/2026-11-25-local-s3-compatible-test-store-seaweedfs-in-docker-not-minio.md).
- The web client stays in phase 2
  (docs/decisions/2026-11-25-web-desktop-and-mobile-are-equal-clients-web-client-in-phase.md).

1–2 of the first version (one layout, phase order): "I think the server should come before S3 sync, I
just want us to use S3 sync as the at-rest source, so we have a very strong durable authoritative
source." (product owner, 2026-11-25), recorded in
docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md.

§Q1 again, asked in the phase 1 and 2 report (whether to add a local-disk server store): answered
with all the report's questions, "In the report doc, I answered all questions." (product owner,
2026-11-27), with no change asked for. The server keeps S3-compatible storage only; a small
self-hoster runs SeaweedFS next to allmend-server, as `make smoke` does.

## Built
