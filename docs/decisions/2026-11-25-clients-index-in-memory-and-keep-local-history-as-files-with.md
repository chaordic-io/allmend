---
title: Clients index in memory and keep local history as files, without SQLite
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [format, sync]
spec: ["4"]
tests: []
superseded-by:
---

## Trigger

Planning the build of phases 1 and 2 together ("do phase 1 and phase 2 in full now", product owner,
2026-11-25). The web client is in phase 2, and `vault-core` has to run as WASM in the browser, where
SQLite from Rust (rusqlite, bundled C) is impractical.

## Decision

- The client index (notes, tasks, tokens, links, backlinks, full-text search) is an **in-memory**
  structure in `vault-core::index`. It is built from the files and updated per file by content hash.
  An optional serialized cache in `.vault/local/index.cache` speeds up start-up. It is rebuilt
  whenever it is missing or has the wrong version.
- Queries (`vault-core::query`) are evaluated over that in-memory index. There is one evaluator, the
  same on every platform.
- Local history (`vault-core::history`) is files in `.vault/local/history/`: an append-only JSONL log
  of changes (actor, path, before and after hash, time) plus content-addressed blobs. It works the
  same on a native filesystem and on the browser's folder or OPFS storage.
- Sizes this has to handle (review context, performance): 10,000 notes and 50,000 tasks, indexed in
  under 10 s cold, with a query in under 50 ms. That fits easily in memory, at a few tens of MB.
- Server-side SQL (accounts in SQLite or Postgres through sqlx) is unaffected.

This replaces the SQLite index and `history.sqlite` described in docs/proposals/local-core.md §3.2
and §3.5.

## Alternatives turned down

- **SQLite (rusqlite, FTS5) on native, plus a second index for WASM:** two query backends would drift
  (E2), and rusqlite does not build for `wasm32-unknown-unknown` without extra C tooling.
- **SQLite WASM in JavaScript for the web:** the index would move out of the Rust core, so queries
  would be evaluated in two places.
