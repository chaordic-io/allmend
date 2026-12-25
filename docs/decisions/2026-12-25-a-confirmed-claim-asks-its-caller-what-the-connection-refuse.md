---
title: A confirmed claim asks its caller what the connection refused
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, mcp, cli]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.62, R-3.4.30]   # the docs/SPEC.md section(s)
tests: [crates/vault-mcp/src/service.rs r_3_3_62_a_claim_refused_for_the_certificate_says_what_is_wrong, crates/vault-cli/tests/sync_e2e.rs r_3_3_62_the_cli_trusts_the_certificate_the_app_accepted_and_only_it]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/44            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/37's builder reported that a claim the MCP (`claim_task`, `release_task`, and
`allmend claim`/`release`, which go through the same `vault_mcp::claim`) could not confirm because
the server's certificate was refused said "can't claim while offline: … error sending request",
not what is wrong with the certificate as the CLI's other commands word it. Task app-sync/44.

## Decision

`vault_mcp::Confirm::Server` carries, beside the sync client, an optional `Explain`
(`Arc<dyn Fn() -> Option<String> + Send + Sync>`): asked by `unconfirmed` when a confirmed write
failed with a sync error (after the agent's own sign-in check), it returns what the connection
refused, already worded. The CLI builds it from the certificate check's `Seen`
(`vault_core::sync::account::tls`) with the same `certificate_message` its commands use, so the
words live in one place (`crates/vault-cli/src/remote.rs`); its own `certificate_failure` now goes
through the same closure. A refusal it explains is `sync_error`, "the vault's sync server was not
trusted: <the CLI's words>; nothing was claimed or released"; with nothing explained, the error is
`offline` or `sync_error` as before.

## Alternatives turned down

- vault-mcp reads `Seen` and words the certificate itself: a second copy of the CLI's wording
  ("the CLI accepts no certificate itself …"), which belongs to the CLI, not to the tool layer.
- Move `certificate_message` into vault-core or vault-mcp: the desktop app words certificates in
  its own UI (fingerprint comparison dialog), so the CLI's sentence would be shared by one caller.
- A new MCP error code (`certificate`): a change to the tools' contract (R-3.3.40) for a case
  `sync_error` already covers (the server is reachable but not usable); kept as an assumption to
  confirm instead.
- Keep `offline`: it says to try again later, which a refused certificate never fixes.
