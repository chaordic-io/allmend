---
title: 'A local agent''s own token is a sync transport in sync::account, kept beside the account'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, app]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.36, R-3.9.14, R-3.8.7]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/account/agents/tests.rs, crates/vault-cli/src/agent_tokens_tests.rs, app/src-tauri/tests/accounts.rs, app/src/shell/settings/ServerTokens.test.tsx]  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/17            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/17 (proposal app-sync §3.17, §Q22 (b)): a local agent connected with its own sign-in
pushes its work with its own agent token, in the app's runners, `allmend sync`, `allmend watch` and
the MCP's confirmed claims, and a refused token is never replaced by the device's.

## Decision

- `vault_core::sync::account::AgentTokens` is a `SyncTransport` that wraps the device's transport
  and delegates everything to it except `push_as` with an `agent:` actor that has a kept token for
  the vault: that push goes through a transport made with the agent's token (a `ConnectAgent`
  closure the caller supplies, so the CLI and the app keep their own HTTP clients and TLS). A 401
  or 403 to it becomes `TransportError::Server { code: "agent_token_refused" }` and marks the kept
  token refused; later pushes of that agent are refused before they are sent. The sync client and
  the server are unchanged.
- The secret is kept like the device's credentials (keychain, or the credentials file where the
  account is), under `<server> agent:<name, case folded>`; the name, id, role and vaults in
  `accounts.json` under the server's `agents`. Unknown fields there are kept.
- One token per agent per server. Issuing again for another vault or another role revokes the old
  token and creates one whose scope is the union and whose role is the new one, because R-3.8.7
  keeps names unique among the creator's active tokens.
- The issuing, listing and revoking calls live in `sync::account` (`AccountApi`, `issue_agent_token`,
  `revoke_agent_token`, `forget_agent_token`) behind the `http` feature, shared by the CLI and the shell.
- The end-to-end test against a real server lives in `crates/vault-cli/src/agent_tokens_tests.rs`
  as a unit test module of `remote`, which takes the `AccountStore` as a parameter
  (`sync_in`, `claim_confirm_in`) so the test uses a keychain in memory.

## Alternatives turned down

- Teaching `SyncClient` about agent tokens (a token per actor in the client): it would change the
  sync client's code, which this task does not own, and every transport's callers. The wrapper
  keeps the change at the transport boundary.
- On a refused agent token, retrying the push with the device's token (vouched): hides who wrote and
  lets a revoked or read-only agent write through the device (the brief's conservative option).
- Holding only the refused agent's ops and pushing the rest of the round: needs the sync client to
  skip one actor's group, which is outside this task's paths; the round stops instead.
- One token per agent per vault (several tokens named alike): R-3.8.7 refuses a second active
  token with the same name, so it would need generated names that no longer match the agent.
- Storing the agent's secret in `accounts.json` or the vault: secrets stay in the keychain and
  tokens never in vault files (CLAUDE.md).
- The acceptance test in `crates/vault-cli/tests/agent_tokens.rs`: that directory is outside the
  task's paths, so the same test runs in process from `crates/vault-cli/src`.

## Conventions taken during the build

- Revoking a kept token from Settings keeps it here, marked refused, so the agent's work waits;
  "Stop using" revokes and forgets it, after which the device vouches again.
- An agent whose name cannot be a token name (R-3.8.7) gets no token and stays vouched for.
- Sign-out leaves the kept agent tokens.
