---
title: The vault purge runs with GC and claims the vault before it deletes
date: 2026-11-28
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.8", "3.9"]         # the docs/SPEC.md section(s)
tests: [vaults::deleted_vaults_are_purged_after_30_days, vaults::a_restore_never_races_a_purge, vaults::a_failed_purge_is_finished_by_the_next_pass, isolation::restoring_a_deleted_vault_stays_in_its_account]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner decided that deleted vaults are purged 30 days after deletion and can be
restored by the account owner until then (docs/decisions/2026-11-28-second-morning-answers-attachments-capture-history-vault-purge-tables.md,
SPEC R-3.8.12). How to build it was left to the agent.

## Decision

- The purge is a step of the existing GC pass (`server::gc_once`, R-3.9.9), so it is scheduled,
  traced (the `gc` job span) and switched off (`[gc] enabled`) like GC; no second job.
- `[gc] deleted_vault_days` (default 30, at least 1) sets the window for both the purge and the
  restore.
- A purge first claims the vault in the account database (`vaults.purge_started_at`, migration
  0005); a restore requires that column to be empty and checks the window and the account owner
  in the same `UPDATE`, so a restore and a purge never both succeed, also across replicas with a
  little clock skew. Then the store data goes (`VaultStore::purge`, `vault.json` last), then the
  record and its rows in one transaction. A failed purge keeps the record and the claim; the next
  pass finishes it.
- Restoring is decided by `authz::authorize_restore` from the deleted vault's facts (the only way to
  get an `Action::Restore` grant, as `authorize_accept` is for invites), since a deleted vault has
  no member standing to decide on.
- Metric `mimirbased.gc.purged_vaults` by `outcome` (`purged`, `failed`); failures logged once per
  pass, a purge at info.

## Alternatives turned down

- A separate purge job with its own interval: one more moving part (E1) for work that fits the
  daily GC pass.
- Deleting the record first, then the store data: a store failure after it would leave data no
  record points to, never purged.
- Relying on the time windows alone (restore while `deleted_at > now - window`, purge when
  `deleted_at <= now - window`): disjoint on one clock, but replicas' clocks differ, and a restore
  during a purge would bring back a half-deleted vault.

## Conventions taken during the build

- A restored vault's open invites stay revoked and it leaves its agent tokens' scopes (marked
  assumed in R-3.8.12): credentials handed out before the deletion do not come back.
- Anyone but the account owner, a vault that is not deleted, and one past its window all answer
  404 `not_found` (R-2.7).
