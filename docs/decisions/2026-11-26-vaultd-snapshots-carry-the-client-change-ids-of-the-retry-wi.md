---
title: vaultd snapshots carry the client change ids of the retry window
date: 2026-11-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, vaultd]         # one or two of the spec's areas, e.g. invoicing
spec: ["3.5 R-3.5.7", "3.9 R-3.9.13", "docs/spec/05-server.md"]
tests: ["crates/vaultd/tests/db/cases/sync.rs a_cold_push_reads_only_the_log_after_the_snapshot", "crates/vaultd/tests/db/cases/sync.rs a_retry_older_than_the_snapshot_is_recognised_cold", "crates/vault-store/tests/store.rs snapshots_carry_the_client_change_ids", "crates/vault-store/src/model.rs trim_keeps_the_window"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding delta1#1 (2026-11-26) on the decision
2026-11-26-vaultd-reads-a-cold-head-s-client-change-ids-lazily: the lazy read saved nothing for
sync clients. Desktop and web clients send a new `client_change_id` with every push, a new id is
never among the ids a cold head already holds, so the first push after a restart or a head-cache
eviction still read the whole 1,000-revision window under the vault's lock, now in two steps.
Only id-less (MCP) pushes saved anything; quick captures from clients, the case the earlier
decision named, did not.

## Decision

Each snapshot `snapshots/<R>.json` carries `ids`: the client change ids of the changes up to R
within the last 1000 revisions (`vault_store::ID_WINDOW`), as `{ "after": <rev>, "ids": [[rev,
id], ...] }`, complete for every change after `after`. Writing a snapshot takes the previous
snapshot's ids and adds those of the changes it replays anyway, so it reads no extra log objects.
A cold head load (`VaultStore::manifest_and_ids_at`) gets the manifest and the ids from the latest
snapshot plus the changes after it: the log objects the manifest needs and no more. An id found
there has no digest of its ops yet, so a push that matches it reads that one change to tell a
retry from a reused id (R-3.9.13 holds unchanged).

The field is optional and `FORMAT_VERSION` stays 1: a snapshot written before it has no `ids`, and
counts as ids complete from its own revision on; behind such a snapshot `complete_ids` still reads
the rest of the window once, as before. New snapshots fill the window within ten snapshots.
Comparing an existing snapshot with the log (R-3.5.7) compares format, revision, timestamp and
manifest and leaves the ids out, since they are derived and two writers may know them to a
different depth. Ids that don't fit their snapshot (after it, out of order) are corruption.

This supersedes 2026-11-26-vaultd-reads-a-cold-head-s-client-change-ids-lazily, which turned this
option down as "a format change for a speed-up": the speed-up was the point of that decision and
only this option delivers it, and the change is additive.

## Alternatives turned down

- **Keeping the lazy read and documenting that it helps only id-less pushes**: honest, but leaves
  the cost the earlier decision was made for on most pushes.
- **A separate per-vault id index object** next to the snapshots: the same data in another object
  with its own lifecycle and GC, one more moving part (E1) for no gain over the snapshot.
- **Keeping the ids of evicted vaults** in memory or in the account database: turned down already
  (2026-11-25-vaultd-sync-api-in-memory-head-cache-streamed-blobs-sse-even).
- **Storing the ops digest in the snapshot** too: it is vaultd's own comparison, not part of the
  store layout, and is needed only on a retry, which reads its one change.

## Tried and abandoned

- The lazy read of the earlier decision (`load_head` reading the ids of the last `snapshot_every`
  changes, the rest on demand): built and shipped, then found by review to read the whole window
  on every client's first cold push.
