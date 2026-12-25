---
title: 'Operators are rows of their own table, the first account standing in while none is stored, changes serialised on a server settings row'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.23, R-3.6.175]  # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/operators.rs, app/src/shell/settings/ServerPanel.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/33            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/33: the product owner's answer to A80 (decision
2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-), "first account by
default, operator role can then be handed over or shared with others (to reduce bus factor)". The
server knew its operator only as the oldest account, computed on every ask.

## Decision

- The role is a row in `operators (user_id, since)` in the account database (migration
  `0010_operators.sql`), removed with the account (`ON DELETE CASCADE`). While the table is empty,
  the first account (oldest by `created_at`, then by id) is the one operator, so a fresh or an
  upgraded server needs no seeding.
- The first role change stores the stand-in as well: making someone else an operator while none
  is stored inserts the first account beside them, so sharing the role never takes it from the
  first account.
- Every change of the operators first updates the one row of a new `server_settings` table inside
  its transaction (SQLite: the write lock; Postgres: the row lock), then reads the operators again,
  so two operators stepping down at once can't both pass the last-operator check
  (`operators_stepping_down_together_leave_one` fails without it: on SQLite every run, on Postgres
  in one run of three). Task app-sync/34
  can keep the server's other database settings (the sign-up mode) on that row.
- Routes: `PUT` and `DELETE /server/accounts/{user_id}/operator`, 204, under the 404 every
  operator route gives anyone else; `DELETE` only for the caller's own id.

## Alternatives turned down

- A boolean column on `users`: the fallback would then need the column set on the first sign-up,
  racing the first-user sign-up, and an upgrade migration to pick the first account.
- Seeding the first account's row at sign-up: two moving parts for what the empty-table fallback
  gives for free. (Reversed: decision 2026-12-25-the-first-account-is-stored-as-operator-at-its-sign-up; the
  fallback can't tell apart two accounts made in the same second.)
- A conditional `DELETE ... WHERE (SELECT COUNT(*) FROM operators) > 1` without a lock: under
  Postgres's read committed, two concurrent step-downs each see two operators and both delete.
- `LOCK TABLE` (Postgres only) or an advisory lock: not portable to SQLite, which the same SQL
  serves.
