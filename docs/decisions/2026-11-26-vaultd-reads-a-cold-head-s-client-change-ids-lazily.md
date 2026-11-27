---
title: 'vaultd reads a cold head''s client change ids lazily'
date: 2026-11-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, vaultd]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.9 R-3.9.13", "docs/spec/05-server.md"]
tests: ["crates/vaultd/tests/db/cases/sync.rs a_retry_older_than_the_snapshot_is_recognised_cold", "crates/vaultd/tests/db/cases/sync.rs retried_pushes_are_committed_once"]
superseded-by: docs/decisions/2026-11-26-vaultd-snapshots-carry-the-client-change-ids-of-the-retry-wi.md
---

## Trigger

Review finding vaultd#6 (pass 4, 2026-11-26): each cold head load (first push after a restart, or
after eviction from the 1,024-vault head cache) read up to 1,000 log objects from the store under
the vault's lock, only to rebuild the client change ids R-3.9.13 recognises retries by. On SaaS,
with more than 1,024 active vaults, that cost falls on a large share of pushes, quick captures
included.

## Decision

A cold load reads the client change ids of only the last `snapshot_every` changes (at most
`ID_WINDOW`), about what replaying the manifest from the latest snapshot reads anyway. The head
remembers from which revision its ids are complete (`ids_after`). A push whose `client_change_id`
is not among them reads the rest of the 1,000-revision window once (`complete_ids`), and from then
on the head keeps the full window as before. A push without an id (MCP agents) never pays for it.
R-3.9.13 holds unchanged.

## Alternatives turned down

- **Writing the recent client change ids into each snapshot**, so a cold load reads only the
  changes since it: the cheapest at run time, but it changes the vault store's snapshot format
  (vault-store `Snapshot`, its format version, and the check that an existing snapshot matches the
  log), a format change for a speed-up. Worth revisiting if the lazy read shows up in latency.
- **Keeping the ids of evicted vaults** in memory or in the account database: the decision
  2026-11-25-vaultd-sync-api-in-memory-head-cache-streamed-blobs-sse-even already turned down a
  persistent head cache, and an unbounded in-memory one is what the eviction bounds.
