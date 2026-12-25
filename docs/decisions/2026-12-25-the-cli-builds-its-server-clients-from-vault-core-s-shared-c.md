---
title: 'The CLI builds its server clients from vault-core''s shared certificate check and drops the OS verifier''s refusal log'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.62, R-3.4.33]
tests: [crates/vault-cli/tests/sync_e2e.rs, crates/vault-cli/src/remote.rs, crates/vault-cli/src/main.rs, crates/vault-core/src/sync/account/tls.rs]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/37            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner's answer to docs/assumptions/app-sync.md#a10 (2026-12-25): the CLI trusts the
certificate fingerprint the desktop app pinned in `accounts.json` too (R-3.3.62). Decision
2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need- moved the app's verifier
into vault-core as `sync::account::tls` (feature `http`) so both use one check. Building it raised
three technical choices.

## Decision

- **One check, two client shapes.** `vault_core::sync::account::tls` holds the verifier, the
  `CertificateProblem`s, `server_address`, the app's `client` and `discovery_client`, and
  `client_with(pinned, https, redirect, timeout, resolve)`, which both build on. The app's
  `accounts/tls.rs` re-exports it. The CLI builds every client that reaches a sync server (login,
  token create, and the sync transport's request and event-stream clients for clone, sync, watch and
  the MCP's claims) with `client_with`, the pin read from `AccountStore::server(..).certificate`,
  `https` only for an `https://` server, and reqwest's default redirect policy, as the CLI always
  followed redirects. The domain lookup (`find.rs`) keeps OS trust only, as in the app (no pin is
  ever kept for a domain).
- **What a refusal says.** The verifier records what it refused in its `Seen`. The CLI reads it
  after a failed request and fails with `CertificateProblem::describe()` as exit 6. For a
  self-signed or changed certificate it adds that the CLI accepts no certificate itself, and that
  the fingerprint is compared and accepted when signing in to the server in the desktop app.
  `allmend watch` says it the same way in its round's line.
- **The OS verifier's own error log is dropped.** rustls-platform-verifier logs every certificate
  it refuses at error level ("failed to verify TLS certificate"), which is its only error-level
  event. A refusal is an expected outcome that the command reports, so E9 forbids that log. The
  CLI's subscriber drops error-level events whose target starts with `rustls_platform_verifier`
  (`tls::is_refusal_log`) and keeps the crate's warnings about trust-store roots it could not load.

## Alternatives turned down

- Using the app's `client` (no redirects) in the CLI as well: it would silently change how the CLI
  follows a server's redirects, which nobody asked for. With a pin, a redirect to another host still
  meets the check (and is refused unless it shows the pinned certificate).
- A second, smaller verifier in the CLI: two implementations of one trust rule (turned down already
  in decision 2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need-).
- `rustls_platform_verifier=off` in the default `EnvFilter`: it would also hide the crate's
  warnings about trust-store roots, and `ALLMEND_LOG` replaces the default directives anyway.
- Exit 1 for a refused certificate: R-3.3.53 keeps 1 for a server that refused the request. Here the
  server was never reached, and an untrusted certificate already exited 6 before this change.

## Conventions taken during the build

- The CLI waits 60 s for a sync request (`ROUND_TIMEOUT` in remote.rs, the transport's own default,
  as the app's rounds), and `EVENT_SILENCE` for the event stream.
- The TLS test server and its certificates are shared by the app's and the CLI's tests rather than
  copied: first `app/src-tauri/tests/support/tls_proxy.rs`, included by `#[path]`; since review
  vault-cli#4, `test_support::TlsProxy` (`crates/test-support`, feature `tls`) with its fixtures in
  `crates/test-support/fixtures/tls`, found from that crate's own folder.
- The desktop app's own subscriber (`app/src-tauri/src/lib.rs`, outside this task) does not drop
  that log yet: follow-up.
