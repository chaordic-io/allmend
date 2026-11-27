---
title: History compaction notes the blobs it removes before rewriting the log
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [history]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.12]             # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/history/tests.rs r_3_3_12_a_blob_a_compaction_failed_to_remove_is_removed_by_the_next, crates/vault-core/src/vault/tests.rs r_3_3_12_a_failed_compaction_at_open_is_kept_for_the_caller]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding vault-core-vault-history#5: compaction rewrote the log first and then removed the blobs no kept record named, working out which from the records before the rewrite. A removal that failed, or a process that ended after the rewrite, left blobs no later compaction would ever see named, so they stayed for good, against R-3.3.12 ("Blobs no remaining record refers to are removed"). Finding #4 of the same review: a compaction that failed at open was dropped unseen (E9).

## Decision

Before it rewrites the log, compaction writes the hashes of the blobs it is about to remove to `.vault/local/history/unreferenced`, one per line. It then tries every removal (one failing does not stop the others), and removes the file once all are done. The next compaction reads the file and removes, with its own, every noted blob that no kept record and no unreadable line names; a noted blob a record names again (the same content came back) stays. A failure of the compaction at open is kept on the vault (`Vault::compaction_error`) and logged as a warning by the CLI, the desktop app and `vaultd`; `vault history compact` opens the vault without the daily compaction (`Vault::open_without_compaction`) so it reports what it did itself.

## Alternatives turned down

- Listing `.vault/local/history/blobs/` and removing every blob no record names: needs a folder listing in the `Fs` trait (every storage, the contract suite), and would remove a blob stored for a record not yet appended by another writer.
- Removing first, then rewriting the log: a crash in between leaves records naming removed blobs, which loses versions.

## Conventions taken during the build

- The warning names neither the vault's folder nor any file, only the error (no personal data in logs).
