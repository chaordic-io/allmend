---
title: "Remote MCP sessions: store-backed Fs, one session per token and vault, catch-up on demand"
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [server]
spec: ["3.13"]
tests: []
superseded-by:
---

## Trigger

Mounting MCP in vaultd on the shared `vault_core::session` (docs/proposals/sync-server.md step 7).

## Decision

- **`StoreFs`** implements `vault::Fs` for one caller and one vault:
  - reads come from a shared in-memory mirror of the head;
  - writes are pushes through the sync path as `agent:<token name>`, CAS per file, with the token
    re-authorised before every write, so revocation and demotion apply at once;
  - `.vault/local/` (session history and caches) stays in memory and is never pushed.
- **One session per (token, vault)** so every write is attributed to its token, and **one mirror
  per vault** shared by those sessions.
- **Catch-up on demand:** before a session is handed out, the mirror catches up with the store (one
  listing) and the session re-reads changed files. This is always current, including after another
  replica commits.
- `StoreFs` blocks on the runtime through a captured handle, so the tools run in `spawn_blocking`.
- A vault no client has synced answers `vault_not_initialised` (assumed; see
  docs/proposals/build-assumptions.md).
- Locale catalogues may name a `base` and keep only the keys that differ (en-GB on en-US).

## Alternatives turned down

- **One session per vault shared by all callers:** writes couldn't be attributed per token.
- **Subscribing mirrors to commit events:** events are best-effort and per process, whereas a
  catch-up listing is exact.
