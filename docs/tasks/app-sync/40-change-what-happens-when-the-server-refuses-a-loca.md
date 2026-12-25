---
title: 'Change: What happens when the server refuses a local agent''s own token (revoked, ended, or its role may not write) → Hol'
proposal: docs/proposals/app-sync.md
status: dropped              # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync/client.rs] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a127' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
blocked-by:
---

## Brief

What happens when the server refuses a local agent's own token (revoked, ended, or its role may not write)? Answer: Hold only that agent's operations and push everyone else's, never as the device's; the round then fails with the agent's refusal (`agentSignIn` in the app, `allmend sync` exit 1), and an MCP claim is refused as `agent_sign_in`, saying to renew the agent's sign-in in Connect _(built by task app-sync/24 · crates/vault-core/src/sync/client.rs (round); crates/vault-mcp/src/service.rs (unconfirmed); docs/decisions/2026-12-23-a-refused-agent-token-holds-back-only-that-agent-s-changes-i.md)_ (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-confirms-164-assumptions-as-built-and-closes-the-s.md; was docs/assumptions/app-sync.md#a127). Where: — built (task app-sync/17 · crates/vault-core/src/sync/account/agents.rs (AgentTokens::push_as); docs/SPEC.md R-3.4.36). The brief asked for the most cautious option. Holding back only that agent's operations would mean changing the sync client (crates/vault-core/src/sync/client.rs), which this task does not own, so the whole round stops instead.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
