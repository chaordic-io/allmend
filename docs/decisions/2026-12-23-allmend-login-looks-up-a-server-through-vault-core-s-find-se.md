---
title: 'allmend login looks up a server through vault-core''s find_server with its own reqwest client, not the desktop''s certificate verifier'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, cli]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.61, R-3.8.22]   # the docs/SPEC.md section(s)
tests: [crates/vault-cli/tests/login.rs, crates/vault-cli/src/find.rs] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/25            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/25: `allmend login <email or domain>` should use vault-core's server lookup
(`/.well-known/allmend`, `GET /info`) as the desktop sign-in does since task app-sync/20.

## Decision

The CLI (crates/vault-cli/src/find.rs) calls `vault_core::sync::account::find_server` with a
reqwest client of its own: up to 5 redirects, `https_only` when the lookup starts over `https`
(so never from `https` to `http`), the account timeout, and reqwest's default certificate trust,
as every other CLI request already uses. A server found over plain `http` on another computer is
refused before any password is sent, by a check in the CLI that mirrors the desktop's
(R-3.4.33). `GET /info` goes through the existing `AccountApi::info`. No new dependency.

## Alternatives turned down

- Reusing the desktop's client (app/src-tauri/src/accounts/tls.rs, with its own rustls verifier
  and self-signed-certificate flow): it lives in the Tauri shell and its certificate prompt has no
  place in a non-interactive CLI; moving it into vault-core would pull rustls-platform-verifier
  into every vault-core user for one CLI command.
- Moving the plain-`http` check into vault-core's `find_server`: the desktop already checks the
  result with its own address rules (`tls::server_address`), and changing vault-core was outside
  this task's paths.
- Taking a found `http` server as the CLI takes a typed one: the user never typed it, and the
  password would cross the network in clear on a domain's word.
