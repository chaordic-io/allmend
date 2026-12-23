---
title: 'Connect by URL gives the server''s public /mcp address from GET /info and leaves the token to OAuth'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux/agents, sync]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.78]             # the docs/SPEC.md section(s)
tests: [app/src/shell/views/ConnectDialog.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/21            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/21: docs/proposals/app-sync.md §3.13a's "Connect by URL" for cloud agents, found not
built by the wrap-up (task 16). The proposal describes it as "the server's `/mcp` URL and the OAuth
flow it already has … with the consent naming the agent"; the task's title adds "and a token".

## Decision

- The address shown is `GET /info`'s `url` (the server's public URL, R-3.8.20) followed by `/mcp`,
  asked through `PlatformApi.accounts.info` for each server an open vault syncs with; where the
  platform has no `info` or the server does not answer, the address this computer syncs with is
  used. The OAuth resource must name `<public_url>/mcp` (R-3.11.5), so the public URL is the one
  that works; behind a proxy it can differ from the address the app was given.
- The app issues no token for this path: the agent's token comes from the server's own OAuth
  consent (R-3.11.4, R-3.11.6), an agent token named after the agent, role- and vault-scoped, and
  listed and revoked under Server tokens with the others. The Connect step only gives the address
  and says how the sign-in goes. Built in app/src/shell/views/ConnectDialog.tsx (`CloudConnect`,
  `mcpAddress`).

## Alternatives turned down

- **A token issued by the app and shown once to copy:** it needs a new shell command that returns
  a token's secret to the webview (the existing `issueAgentToken` keeps it in the keychain and
  never returns it), so code outside this task's paths (app/src/platform, app/src-tauri); OAuth
  already gives each hosted agent its own scoped token with the user's consent on the server, and
  the proposal places a token "Create" in Settings → Agents later (§Q answers, "gets its Create
  button later"). Whether hosted agents without OAuth need one is an open assumption for the owner.
- **Only the sync address:** wrong behind a proxy or where the app reaches the server by another
  name than its public URL, where the OAuth resource check (R-3.11.5) would refuse the agent.
- **A step per vault:** the consent page picks the vaults (R-3.11.4), so the step lists one
  address per server, not per vault.
