---
title: Object storage is the authoritative store for vault data; the server comes before direct sync
date: 2026-11-25
kind: product
decided-by: people
people: [product-owner]
area: [sync, server]
spec: ["3.4", "3.5", "7"]
tests: []
superseded-by:
---

## Trigger

Answering docs/proposals/sync-server.md (first written as direct-s3-sync.md) §Q1–2, the product owner said: "phase ordering: actually, I
think the server should come before S3 sync, I just want us to use S3 sync as the at-rest source, so we
have a very strong durable authoritative source." (2026-11-25)

## Decision

- **Vault data at rest lives in object storage,** and that copy is authoritative:
  - content-addressed blobs;
  - a change log with one immutable object per revision, created with a create-only conditional write;
  - periodic manifest snapshots.

  The store is S3-compatible, or local disk with the same layout (create-only via `O_EXCL`), as the
  operator chooses.
- **`vaultd` is the only writer in phase 2.** Clients sync through it. The server acknowledges a
  push only after its log object is durably written to the store. Several `vaultd` replicas are
  safe, because the conditional create orders them.
- **The SQL database (SQLite or Postgres) holds only:**
  - accounts, memberships, roles, tokens and invites;
  - caches derived from the store (the head manifest, the server index), which can be rebuilt from
    the store at any time.
- **Phase order:** the sync server (phase 2) comes first. Clients syncing straight to a bucket with
  no server comes later, on the same layout.
- This supersedes docs/decisions/2026-11-25-server-metadata-in-a-sql-database-blobs-content-addressed-in.md,
  which kept revisions, manifests and the change log in the database.

## Alternatives turned down

- **Revision log in the SQL database** (the superseded decision): the database becomes a second
  source of truth that has to be backed up as carefully as the data. The product owner wants the
  object store to be the one durable, authoritative source.
- **Direct client-to-bucket sync first** (the first version of docs/proposals/sync-server.md): the
  product owner wants the server first.
