---
title: 'GC counts a vault''s storage again from the store after a pass that stopped part-way'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [vaultd]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.21, R-3.9.9]   # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/storage.rs]  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Review finding vaultd#1 (2026-12-25): GC deleted trashed blobs for good and only then took out
their `vault_blobs` rows; when the account database failed in between, the purged list existed
nowhere else and the rows counted against `storage_per_account` for ever. The count of a vault made
before the accounting also ran before GC's lease, so another replica's purge could race it.

## Decision

- `gc_vault` takes the store's GC lease itself (`VaultStore::acquire_gc_lease`, then
  `gc_under_lease`, then `release_gc_lease`) and does all its accounting under it.
- Before it deletes anything it marks the vault in `storage_uncounted`, and unmarks it once the
  purged blobs' rows are gone (and those uploaded again are written back). A pass that stops in
  between leaves the mark.
- A marked vault is counted from the store first, under the lease: rows are written for every blob
  its log wrote that the store still keeps (also in the trash), and rows whose blob the store no
  longer has are taken out (taken out first, then the store is looked at again, so an upload in
  between keeps its row).
- An upload writes its row again after storing the blob, always (not only for a blob recorded
  before), so a row a count took out while the upload was under way comes back.

## Alternatives turned down

- Keeping the purged list in memory and retrying: lost on a restart.
- Replacing all of a vault's rows on every count (delete, then insert): leaves the account
  undercounted for the whole count, so racing uploads could pass the quota meanwhile.
- Counting every vault from the store on every pass: reads every vault's whole log each pass.

## Conventions taken during the build

- Two small writes per vault per pass (the mark and its removal) are the cost of the durability.
