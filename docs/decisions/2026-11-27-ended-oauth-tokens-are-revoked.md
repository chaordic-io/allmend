---
title: OAuth tokens whose refresh token expired are revoked, leave the listings and free their names
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.11", "3.8"]        # the docs/SPEC.md section(s)
tests: ["crates/vaultd/tests/db/cases/oauth.rs: oauth_token_names_take_the_next_free_suffix, oauth_rows_that_no_longer_matter_are_pruned"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 16 (vaultd): "Do OAuth tokens that can never be used again (access and refresh
expired) stay 'active' forever?" Neither expiry set `revoked_at`, so such tokens stayed listed and
kept their names in the active-name index; a client that re-authorises instead of refreshing could
no longer connect after its 20th authorisation ("too many active tokens for this client"). The
product owner answered "Take the recommendation" on 2026-11-27: revoke them once the refresh token
has expired, at code exchange and in the GC pass, and record it in R-3.11.6.

## Decision

An OAuth-issued agent token whose `refresh_expires_at` has passed is ended. `Db::revoke_ended_oauth_tokens`
sets its `revoked_at`: for the user, in `exchange_code` before a name is chosen, and for everyone
at the start of each GC pass (`prune_oauth`). It then leaves `GET /agent-tokens` and the vault's
token list and frees its name for R-3.8.7's uniqueness. Tokens made by hand never expire and are
untouched.

## Alternatives turned down

- Keep expired OAuth tokens listed and holding their names until revoked by hand: a client that
  re-authorises is locked out after 20 grants.
- Keep them listed as "expired" but outside name uniqueness: a second listing state for tokens
  that can never work again, with no use for the user.
