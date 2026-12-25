---
title: The first account is stored as operator at its sign-up
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.23]
tests: [crates/allmend-server/tests/db/cases/operators.rs, crates/allmend-server/tests/db/cases/vault_move.rs, app/src-tauri/tests/hosting.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/33 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The desktop test `r_3_6_175_the_desktop_server_page_offers_the_operator_s_controls` failed in the
gate one run in three: the owner's `accounts_set_signup` got a 404. Root cause: while no operator
row is stored, decision 2026-12-25-operators-are-rows-of-their-own-table-the-first-account-stan
made the oldest account by `created_at` (seconds), then by id (random), the operator. An account
made in the same second as the first, its id sorting lower, took the role over, and the first
account lost it without anyone changing anything. On a real server, a stranger signing up in the
first account's second could become its operator.

## Decision

`Db::sign_up` stores the first account (the one whose sign-up claims the instance, in the same
transaction) as an operator row. Migration `0012_first_operator_stored.sql` stores, once, the
operator a server with accounts and no stored row has today, so it can't move later. The fallback
in `operators()` now only covers a server with no account. This replaces that earlier decision's
"Seeding the first account's row at sign-up: two moving parts" alternative. The fallback alone
can't tell two accounts of one second apart, so that reason doesn't hold.

The test `the_accounts_list_counts_what_is_live` expected the lower id of two same-second accounts
to be the operator, the behaviour this decision removes. It now takes the first account signed up,
citing this decision.

## Alternatives turned down

- Ordering by a finer `created_at` (milliseconds): narrows the window, doesn't close it, and needs
  a column change on both databases.
- Ordering by insertion (rowid or a sequence): not portable between SQLite and Postgres.
