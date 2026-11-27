---
title: OAuth token and registration requests have their own rate limits
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.8"]                # the docs/SPEC.md section(s)
tests: ["crates/vaultd/src/config.rs: defaults, parses_everything, refuses_invalid", "crates/vaultd/tests/db/cases/oauth.rs: oauth_limits_are_apart_from_login_and_token_create, oauth_rate_limits_use_the_oauth_error_shape"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 37 (vaultd-http): "OAuth registration and token requests are rate-limited through
the login and token-create buckets per address, which the spec doesn't mention." An office behind
one NAT refreshing more than 5 tokens a minute got `temporarily_unavailable`, and raising
`[limits] login` to fix it would loosen password guessing. The product owner answered "Take the
recommendation" on 2026-11-27: give OAuth its own documented limits.

## Decision

`[limits]` has two more token buckets, each per client address and its own limiter:
`oauth_token` for `POST /oauth/token` (code exchanges and refreshes; default burst 60, then 30 a
minute) and `oauth_register` for `POST /oauth/register` (default burst 20, then 10 a minute).
`login` keeps limiting password sign-in (also on the OAuth sign-in form) and `token_create` keeps
limiting agent tokens and invites per user. A zero burst or rate is refused at start-up like the
others. Documented in R-3.8.10 and the config example in `crates/vaultd/src/config.rs`.

## Alternatives turned down

- Keep token requests on the login bucket and registrations on the token-create bucket, and only
  document it: one setting would still trade refresh capacity against password guessing.

## Conventions taken during the build

- The defaults. `oauth_register` keeps what registrations had (20, then 10 a minute).
  `oauth_token` is higher than login's 10 then 5: the endpoint takes high-entropy codes and
  refresh tokens, so guessing is not the threat the limit guards against, and each MCP client
  refreshes about once an hour, so 30 a minute covers a large office behind one address.
