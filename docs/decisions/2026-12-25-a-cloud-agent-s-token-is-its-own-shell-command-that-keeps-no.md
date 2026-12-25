---
title: 'A cloud agent''s token is its own shell command that keeps nothing'
date: 2026-12-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [app-sync]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.78]             # the docs/SPEC.md section(s)
tests: [app/src-tauri/src/accounts/agents.rs r_3_6_78_a_cloud_agent_token_is_issued_shown_and_never_kept, crates/vault-core/src/sync/account/agent_api.rs r_3_6_78_a_cloud_agent_token_checks_its_name_and_role_first, app/src/shell/views/ConnectDialog.test.tsx "R-3.6.78: connect by URL"]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/36
---

## Trigger

The product owner asked (2026-12-25, A134; decision
2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-) that "An agent in the cloud"
in Connect also issue a role-scoped agent token and show its secret once, for hosted agents that
cannot sign in through OAuth. The existing Tauri command for an agent token
(`accounts_issue_agent_token`) keeps the token on this computer for a local agent's pushes and never
returns the secret.

## Decision

A separate path that keeps nothing: `vault_core::sync::account::issue_cloud_agent_token` checks the
name and role (R-3.8.7) and calls `POST /agent-tokens` for the one server vault, returning the token
and its secret; the shell's `accounts_issue_cloud_agent_token` (vault, agent, readOnly) resolves the
open vault's server and server vault as `accounts_issue_agent_token` does and returns
`{ token, secret }` to the UI (`AccountsApi.issueCloudAgentToken`, desktop only). The secret is held
only in the dialog's state while it is open. Nothing is revoked or replaced: a name the account uses
already is the server's 409 `token_name_taken`, shown at the form.

## Alternatives turned down

- Reusing `accounts_issue_agent_token` and reading the secret back from the keychain: it would keep
  a secret this computer never uses, make the sync push a cloud agent's name with it, and replace a
  local agent's token of the same name.
- A flag on `issue_agent_token` to skip keeping: it mixes the one-token-per-agent replacement rules
  (scope merging, giving back on Cancel) with a token that has none of them.
- Issuing in the web build too: Connect is desktop-only on the web (R-3.6.78), so the web adapter
  doesn't offer it.

## Conventions taken during the build

- The name field starts empty (no default name for a hosted agent); the form can make more than one
  token, each shown under its server's address.
