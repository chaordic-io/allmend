---
title: 'Replicas share rate limits, MCP sessions and the server copy''s history through the account database'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.10, R-3.8.16, R-3.8.17, R-3.13.2, R-3.13.6, R-3.13.9, R-3.3.112]
tests: [crates/allmend-server/tests/db/cases/replicas.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/13            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

docs/proposals/app-sync.md §3.18 and step 16 (task app-sync/13). The product owner, 2026-12-01:
"we should obviously be able to scale by adding more servers, so should be stateless in itself".
Any request may reach any replica; a replica is added, stopped or restarted at any time without
losing anything or needing sticky routing.

## Decision

Everything a replica kept to itself that a request on another replica needs is in the account
database (migration 0006); what stays in a replica's memory is a cache any replica rebuilds.

- **Rate limits (R-3.8.10):** on Postgres, a `rate_limits` row per kind of request and key (the
  key as its SHA-256), refilled and taken from in one `INSERT … ON CONFLICT DO UPDATE … RETURNING`
  under the row's lock, in unix milliseconds; a replica whose clock is behind refills nothing and
  never moves a bucket back. On SQLite (one process) the in-process buckets stay. The GC pass
  deletes buckets untouched for as long as they take to fill up again. A database failure on the
  check is a 500 like any other failed dependency.
- **MCP sessions (R-3.13.9):** rmcp's own external session store
  (`StreamableHttpServerConfig::session_store`, rmcp 3.11) backed by `mcp_sessions`: the
  SHA-256 of the session id, the client's `initialize` parameters, the stated model. rmcp keeps
  the handler in memory where it runs and, on a request for a session it does not have, loads the
  parameters and replays the handshake. Kept until `DELETE /mcp` and 7 days after the last take
  over (*convention*); pruned by the GC pass. The trait is implemented without the `async_trait`
  macro (its boxed futures written out), so no new dependency.
- **The stated model (R-3.3.112):** kept with the session, and for requests without one per agent
  token (`mcp_models`), both in the database, so a session's model holds on every replica. The
  kept model comes before the one a replica's handler remembers, so the latest `set_model` on any
  replica wins (review, 2026-12-22).
- **Claim instances (R-3.13.8):** derived with one key in `server_secrets`, made by the first
  replica that asks (`INSERT … ON CONFLICT DO NOTHING`, then read), so a session is the same
  instance everywhere and across restarts.
- **The server copy's `.allmend/local/` (R-3.13.2):** `vault_local_files`, one row per file per
  vault, `BYTEA` (a blob on SQLite). Appends are one statement (`data || excluded.data`; on SQLite
  cast back to a blob, byte for byte), swaps are conditional on the bytes compared, renames never
  overwrite. The 32 MiB bound on history versions is kept per vault (oldest dropped, newest
  kept). The vault write lock (`Fs::with_lock`) is the process's mutex, then on Postgres a session
  advisory lock per vault, waited for with `pg_try_advisory_lock` without holding a connection (so
  waiters never take the connections the holder needs), given up after 30 s. The lock is held on a
  connection of a pool of its own (16), never one of the account database's, so writes holding
  locks on many vaults never wait for each other's connections; a lock dropped without its release
  (a panic in the write) closes its connection, which ends the lock. Sessions open and
  catch up on a blocking thread, since reading local files now blocks on the database.
- **The web session (R-3.8.17):** already a device token checked against the database on every
  request; nothing to move, now pinned by a test across replicas.
- **Shutdown (R-3.8.16):** the MCP service's cancellation token follows the sync engine's close,
  so a replica stopping gracefully ends its MCP streams instead of waiting on them.

## Alternatives turned down

- **Sticky routing at the load balancer:** the owner's requirement rules it out, and a replica
  that stops would still lose its sessions.
- **Redis (or another shared cache) for limits and sessions:** a new service to run and secure
  for every self-hoster with replicas, when Postgres is already required for them.
- **Keeping the per-process limits (N replicas allow N times the limit):** what R-3.8.10 said
  before; it weakens the password-guessing limit with every replica added.
- **The server copy's history in the vault store (S3):** S3 has no append and only create-only
  conditional writes on most stores, so appends from two replicas would need a read-modify-write
  loop per history record; the account database gives atomic appends and compare-and-swap.
- **Chunked rows per append (one row per appended piece):** lock-free appends on any SQL, but
  every read reassembles the file and a rewrite must delete the pieces; one row with an atomic
  concatenation is simpler and as safe.
- **A lock row for the vault write lock (instead of an advisory lock):** needs expiry for a
  replica that dies holding it; a session advisory lock ends with its connection.

## Tried and abandoned

- **The lock on a connection of the account database's pool** (review, 2026-12-22): 16 writes to
  16 vaults on one replica held every connection and then waited for one more until the pool's
  timeout, and a panic in a write put the connection back into the pool still holding the lock,
  so every replica's writes to that vault were refused until it happened to close.

- **History per replica, only the session ids shared.** Built first: the two-replica test showed
  a session's own claim refused on the other replica (`claim_refused`, hold with no instance),
  since claim notes live in history; undo through the other replica would be unavailable too.
  Moved the local files to the database instead.

## Conventions taken during the build

- MCP sessions are kept 7 days after their last take over (`MCP_SESSION_KEEP_SECS`).
- The cross-replica write lock waits at most 30 s, then the write is refused as "being written
  elsewhere; try again".
- Rate-limit bucket kinds: `login`, `signup`, `token_create`, `oauth_token`, `oauth_register`,
  `client_errors`.
