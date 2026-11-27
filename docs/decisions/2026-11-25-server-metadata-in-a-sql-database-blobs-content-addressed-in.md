---
title: Server metadata in a SQL database, blobs content-addressed in fs or S3
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [server]
spec: ["4"]
tests: []
superseded-by: docs/decisions/2026-11-25-object-storage-is-the-authoritative-store-for-vault-data-the.md
---

## Trigger

The product decision to support local disk or S3-compatible storage, and the sync design's need for ordered revisions and per-file compare-and-swap.

## Decision

- File contents are stored as blobs addressed by SHA-256, written once and never modified, on local disk or S3-compatible storage.
- Users, vaults, memberships, tokens, revisions, manifests and the change log are in SQLite (self-host default) or Postgres (SaaS, several replicas), because they need transactions.
- Details: docs/spec/05-server.md.

## Alternatives turned down

- **Everything in object storage (manifests and log via S3 conditional writes):** possible, but ordering and per-file CAS across many paths in one change are much simpler and safer in a transactional database
