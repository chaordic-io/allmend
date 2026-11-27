---
title: "vaultd accounts: sqlx Any, authz grants, 404 for non-members"
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [server]
spec: ["2", "3.8"]
tests: []
superseded-by:
---

## Trigger

The accounts and access layer of `vaultd` (docs/proposals/sync-server.md step 3), built during "do
phase 1 and phase 2 in full now" (product owner, 2026-11-25).

## Decision

- **One portable migration set** for SQLite and Postgres through sqlx's `Any` driver. Migrations are
  numbered `NNNN_name.sql`, with a test that the numbering has no gaps. `serve` applies pending
  migrations itself (on Postgres under sqlx's advisory lock).
- **Authorisation through `authz::Grant` values** that only `authz::decide` can create. Every
  vault-scoped query takes a `Grant`, and every write re-checks the role under a lock on the vault
  row. This closes a race found in testing: a demoted owner's in-flight owner-only change.
- **Non-members get 404** for everything in a vault, the same as for a vault that doesn't exist, so
  vault ids can't be probed.
- **Rate limiting** is an in-process token bucket per process. With several replicas the limit
  multiplies, which is acceptable until Postgres replicas arrive in phase 4.
- **Tests:** a `harness = false` runner shares one Postgres container (pinned by digest) across
  cases, each case with its own database. Every case runs on SQLite and Postgres. Docker is Podman
  on the host here, and the helper finds a working address (host.docker.internal here).
- Routes carry no version prefix, matching docs/spec/04-sync.md.

## Alternatives turned down

- **Separate queries per backend:** two code paths to keep in step (E2).
- **403 for non-members:** reveals that a vault exists.
- **Authorisation checks in each handler:** easy to forget one; a `Grant` makes the check a type requirement.
