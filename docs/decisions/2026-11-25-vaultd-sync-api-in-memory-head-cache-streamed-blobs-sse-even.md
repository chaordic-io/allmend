---
title: "vaultd sync API: in-memory head cache, streamed blobs, SSE events, size caps"
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [sync, server]
spec: ["3.9"]
tests: []
superseded-by:
---

## Trigger

Building the sync API (docs/proposals/sync-server.md step 3) on `vault-store`, during "do phase 1 and
phase 2 in full now" (product owner, 2026-11-25).

## Decision

- **Head and manifest cache in memory,** rebuilt from the store when missing. It is never trusted
  for refusing a push: a 409 is given only after checking against the store's real head. There is
  nothing persistent to rebuild, so the proposal's `vaultd rebuild-cache` is dropped. `vaultd verify
  <vault>` checks blobs and log continuity.
- **Blobs are streamed through vaultd,** not served through presigned URLs, so every read passes the
  same `authz` check.
- **Events are server-sent events** (`GET /vaults/{id}/events`).
- **Size caps:** 32 MiB per blob upload, 1 MiB for push and missing-blob bodies, 64 KiB for the rest
  (413 `payload_too_large`).
- **Order of writes:** a new vault is created in the store before the account database. A push is
  acknowledged only after its log object is written. Every new path is checked by vault-core's path
  rules.
- **OpenTelemetry:** OTLP/HTTP export, off by default. Server spans are named by route template,
  with one `http.server.request.duration` histogram. Ids and paths never appear as labels.

## Alternatives turned down

- **Presigned URLs:** they skip vaultd's authorisation and leak store URLs to clients.
- **WebSockets:** SSE is enough for one-way rev announcements and passes through proxies more easily.
- **A persistent head cache in the account database:** a second copy of store state to keep correct.
