---
title: A disabled account is a column on users that every token lookup checks
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.23]             # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/account_admin.rs, crates/allmend-server/tests/db/cases/oauth.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/34            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/34: an operator disables accounts from the Server page (product owner 2026-12-25,
decision 2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-, item 2). A
disabled account's device tokens, sessions and agent tokens are refused until it is enabled again,
and nothing of it is removed (assumption app-sync A167).

## Decision

`users.disabled_at` (migration 0011, nullable unix seconds). The account database's own lookups
refuse a disabled account in their SQL, so no caller can forget the check: `authenticate_device`
(device tokens and the web session cookie, and the live sessions' re-check), `authenticate_agent`
and `agent_by_id` (agent tokens, OAuth access tokens and remote MCP's re-check before each write,
through the token's creator), `rotate_refresh` (OAuth refresh tokens) and `sign_in_account`
(password sign-in, `POST /auth/login` and the OAuth sign-in page alike, answered as no account so
it costs the same hashing work). Enabling clears the column and every token works again.

## Alternatives turned down

- Revoking the account's tokens when it is disabled: enabling it would then need every device
  signed in again and every agent given a new token, and A167 says nothing is removed.
- Checking in the HTTP extractors instead of the queries: remote MCP and the live sessions
  re-check tokens through the store, not the extractors, so a check there would miss them.
- A table of disabled accounts: a join in every lookup for what one nullable column says.
