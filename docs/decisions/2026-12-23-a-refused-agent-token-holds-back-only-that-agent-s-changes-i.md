---
title: 'A refused agent token holds back only that agent''s changes in the round; the MCP refuses its claims as agent_sign_in'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, mcp]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.36, R-3.4.30, R-3.3.40]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests/agent_refused.rs, crates/vault-core/src/sync/attribution.rs, crates/vault-mcp/src/service.rs, crates/vault-cli/src/agent_tokens_tests.rs]  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/24            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/24: task 17 built a refused agent token as stopping the whole round (the sync client
was outside its paths, assumption A127), so other people's waiting changes waited too. The brief:
"Hold back only that agent's changes (they wait, marked as the agent's sign-in needing renewal) and
push the rest; never push them as the device (decided: hiding who wrote is not acceptable). The
MCP's refusal of a claim for that reason says to renew the agent's sign-in in Connect, not a
generic sync error."

## Decision

- The sync client's round keeps the actors whose push came back as `agent_token_refused` (now
  `sync::transport::AGENT_TOKEN_REFUSED`, with `TransportError::is_agent_token_refused`, so the
  client, which also builds for the browser, need not reach `sync::account`). Every later listing
  of the round leaves those actors' ops out (`attribution::hold_back`) before grouping by actor;
  the rest is pushed and pulled as before. When nothing else is left, the round fails with the last
  refusal, so the app's `agentSignIn`, its logging and `allmend sync`'s exit 1 are unchanged, and a
  link's check stays on. A refusal uses no attempt: each one adds a new actor to the held ones.
- The MCP maps a confirmed claim or release refused that way to the tool error `agent_sign_in`,
  whose message says to have the agent's sign-in renewed in the app's Connect (or the keychain
  unlocked), instead of `sync_error`. The CLI exits 1 for it, as `allmend sync` does for the
  refusal.

## Alternatives turned down

- Ending the round successfully with the held agents in the report: the app's status, its
  `agentSignIn` code and the CLI's exit come from the round's error; a report field would need
  every caller (the app shell is outside this task) to learn a new shape, and an `Ok` round would
  show the vault as synced while the agent's work waits.
- Pushing the held agent's changes as the device's: hides who wrote (decided, R-3.4.36).
- Holding back every change of a file the agent touched in a mixed way: the attribution rule
  (R-3.9.14) already makes a file a person also changed the device's, so only the agent's own
  files are held.
- Keeping `sync_error` and only rewording it: an agent reads the code to decide what to do, and
  "renew your sign-in" asks for a person, not a retry.
- Telling an unreadable secret apart from the server's refusal in the MCP: the refusal reaches
  the MCP as the same transport error; the message names both causes rather than widening the
  transport's error for it.

## Conventions taken during the build

- The round's error is the last agent's refusal, the one `AgentTokens::last_refusal` names.
