---
title: Removing an account deletes its row; its deleted vaults go to the remover and are purged at once
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.23, R-3.8.12]   # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/account_admin.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/34            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/34: an operator removes accounts from the Server page (product owner 2026-12-25,
decision 2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-, item 2;
assumption app-sync A168). `vaults.owner_id` references `users` without a cascade, and a deleted
vault keeps its row, with its account owner, for up to 30 days until its purge (R-3.8.12).

## Decision

`Db::remove_account` deletes the `users` row in one transaction, after the rows that refer to it
(agent tokens and what hangs off them, device tokens, OAuth consents and codes, memberships, the
invites it sent; `invites.accepted_by` set to null; its operator row), explicitly rather than by
cascade. It is refused while the account owns a vault that isn't deleted (409 `account_owner`).
The deleted vaults it still owns get the removing operator as `owner_id` and their purge marked
begun, so they can't be restored; the GC pass treats a begun purge as due whatever its date, so
the next pass purges them and their rows. History in the vault store names the account by id
(`user:<id>`) and is untouched. Its email is free for a new account.

## Alternatives turned down

- Keeping the row as a tombstone (email cleared, flag set): every account query would have to skip
  it, the first-account fallback for the operator role included, and the address would stay taken.
- Refusing removal until the account's deleted vaults are purged: up to 30 days' wait over vaults
  no client lists, with the page showing it owns none.
- Making `vaults.owner_id` nullable: SQLite can't change a column's constraint without rebuilding
  the table, and a vault without an account owner breaks R-3.8.15.
- Removing the vaults it owns: data loss for the other members (assumption A168's other option).
