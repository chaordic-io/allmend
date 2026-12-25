---
title: The storage quota counts blob sizes in the account database
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.21]             # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/storage.rs, crates/allmend-server/src/db/quotas.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/32            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner asked for "also a storage quota per account, which needs size accounting the
store doesn't keep today" (2026-12-25, A73; decision
2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-). A164 settled what counts:
every blob the vault store keeps for the vaults an account owns, once per vault, old versions
included until GC removes them. The vault store (`vault-store`, S3) keeps no sizes it can sum, and
listing a vault's objects on every upload would be far too slow for a hosted server.

## Decision

- **One row per stored blob per vault** in the account database: `vault_blobs (vault_id, hash,
  bytes)`, primary key `(vault_id, hash)` (migration 0009). An account's storage is the sum of
  the rows of the vaults it owns that are not deleted. The rows are derived from the store and can
  be counted from it again; nothing a user sees lives only there.
- **Written before the blob is stored**, after the check, in one transaction under the account's
  row lock (`Db::record_blob`), so racing uploads never pass the quota together and a refused blob
  is never in the store (a push could otherwise reference it). The content's hash is checked
  first, so a wrong upload records nothing. A blob already recorded counts nothing and is never
  refused. The lock is the transaction's first statement, a write, because SQLite refuses to make
  a read transaction a write one while another connection writes ("database is locked"); without
  a limit the first statement is the insert itself, so self-hosted servers take no account lock
  per upload.
- **GC takes rows out** for the blobs it deleted for good (`GcReport::purged`), then looks in the
  store again and writes back the row of any that is still there (a blob uploaded again after it
  was trashed). An upload of a blob already recorded writes its row again after storing it, so an
  upload racing GC keeps its row whichever comes first.
- **A purge takes the vault's rows** with its account record (`finish_vault_purge`).
- **Imports** record the blobs they stored with the vault's account record, in the same
  transaction (`finish_import`), checking the owner's storage there under the lock; while reading
  the archive they check against what the owner stored when the import began, so a large archive
  is refused before the rest of it is stored.
- **Vaults made before the accounting** are listed in `storage_uncounted` by the migration and
  counted by the next GC pass: each blob their log ever wrote that the store still keeps (also
  in the trash), its size read from the store's answer without downloading the content.
- **Restores and transfers** add the vault's bytes to the account they bring it to.
- `QuotaExceeded`'s limit is a `u64` (bytes past 4 GiB).

## Alternatives turned down

- **List the vault's objects with their sizes on each upload:** an S3 list per upload is slow and
  costly, and needs a listing API `vault-store` does not offer.
- **A running total per vault (one row per vault, added to and subtracted from):** cheaper to sum,
  but a lost or repeated update drifts for good, and it cannot tell an upload of a blob already
  stored from a new one. The per-blob rows are idempotent; the sum is over an indexed range.
  Worth revisiting only if summing an account's rows on each upload shows up in latency.
- **Store first, record after:** a refused upload would leave its blob in the store, where a push
  could still reference it, and `vault-store` has no way to delete a single blob.
- **Count only the head's files:** the owner's A164 answer counts history versions until GC.
- **Count in `vault-store`:** the store is shared object storage with no transactions to hold a
  count under; the account database already holds the locks the other quotas use.

## Conventions taken during the build

- A row whose blob never reached the store (the store failed after the row was written) counts
  until the vault goes: it can only refuse early, never let an account past its quota, and the
  client's retry stores the blob under the same row.
- Until the first GC pass after the migration, a vault made before it counts nothing.
- The backfill can race a GC pass on another replica deleting a blob it just measured; the row
  then overcounts that blob until the vault goes. It runs once per old vault.
