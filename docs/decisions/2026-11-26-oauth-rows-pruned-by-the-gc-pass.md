---
title: OAuth rows pruned by the GC pass
date: 2026-11-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.11.6, R-3.9.9]
tests: [crates/vaultd/tests/db/cases/oauth.rs oauth_rows_that_no_longer_matter_are_pruned]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding vaultd#9 (review run 3): every refresh adds an `oauth_refresh_retired` row, and codes
and dynamically registered clients were never deleted, so the OAuth tables grew without bound.

## Decision

Each GC pass (R-3.9.9) first calls `Db::prune_oauth(now)`, which deletes in one transaction:
- retired refresh hashes of agent tokens that are revoked or whose refresh token has expired;
- codes that expired more than a day ago and whose agent token is none, the replay marker, revoked
  or past its refresh expiry; a used code whose token still works is kept, so a replay of it
  still revokes that token (R-3.11.3);
- expired consent pages;
- clients registered more than a refresh lifetime (30 days) ago with no agent token, code or
  consent.
Migration 0004 indexes the columns these deletes filter on. A failure is logged once per pass.

## Alternatives turned down

- Deleting codes a fixed time after use: a replay after that time could no longer revoke a token
  that still works.
- Deleting agent tokens (and so their rows, by cascade): tokens are kept revoked for the token
  list and history.
- A separate cleanup loop: one more moving part; the GC loop already runs on every replica with
  jitter.
