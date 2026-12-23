---
title: 'Per-agent tokens from Connect, used for that agent''s pushes by the local MCP (step 15, part b)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-cli/src, crates/vault-core/src/sync/account, app/src-tauri, app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/14]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.7, R-3.9.8, R-3.9.14] # the docs/SPEC.md section(s)
acceptance: [crates/vault-cli/src/agent_tokens_tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-23T00:49:49.882Z'
base: 5c06716d0168f64c63b578b5981fe31cfb2f0348
built: '2026-12-23T01:51:09.465Z'
built-tree: 83cc2022d8529dc5cedfbc8ac72ba2715584eb68
units: [app-shell, app-ui, app-ui-core, app-ui-tasks, test-support, vault-cli, vault-core-sync]
blocked-by:
---

## Brief

Build part (b) of step 15: §3.17 "Local agents on a synced vault" and §Q22 (b): Connect offers a
per-agent token for a local agent; the desktop shell asks the server for one (`POST /agent-tokens`,
role-scoped, R-3.8.7, R-3.9.8), keeps it in the keychain beside the account (sync::account), and the
local `allmend mcp` uses it for that agent's pushes and claim confirmations, so the server records
the agent itself rather than the device vouching for it (part (a), task app-sync/14, built). The
server side needs no change (R-3.9.14 already accepts an agent token stating its own name).

Where the code is (found by task 14's builder): the MCP's confirmed-claim sync client is made in
crates/vault-cli (`remote::claim_confirm`, and `mcp` in commands.rs); `allmend sync` and
`allmend watch` make theirs there too. Connect's option needs text in all twelve catalogues.

Also from task app-sync/05 (proposal §Q11 (a)): list and revoke the server's agent tokens in
Settings → Agents. vault-core's AccountApi has no agent-token calls and the shell no commands for it;
add them here with the issuing call, then the small UI on PlatformApi.accounts.

Open product question, to list as an assumption (built on the most conservative option, marked
assumed): what happens when the server refuses an agent's token (revoked, expired, role removed)?
Conservative default: that agent's push is refused and reported as the agent's sign-in needing
renewal in Connect; it is never silently retried with the device's token, which would hide who wrote.

Read first: docs/proposals/app-sync.md (accepted), its §5 and §3.14, CLAUDE.md, task app-sync/14 and
its decision, and the decisions on app sync (`discipline decisions search app sync`). Mark anything
labelled "(verify)" in the proposal as an assumption.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Spec: R-3.4.36 (new), R-3.4.35 (`agentSignIn`), R-3.6.78 (Connect's option, Server tokens),
R-3.9.14 and docs/spec/04-sync.md. Decision:
docs/decisions/2026-12-23-a-local-agent-s-own-token-is-a-sync-transport-in-sync-accoun.md.
The acceptance test named above is outside this task's paths (`crates/vault-cli/tests/`); the same
end-to-end test against a real server is `crates/vault-cli/src/agent_tokens_tests.rs`. Assumed
(2026-12-23, not confirmed; reported to the workflow, not added with `discipline assumptions`): a
refused agent token stops the round and is never replaced by the device's; Revoke keeps a token
kept here as refused; one token per agent and server, scope unioned, role replaced; sign-out leaves
the agent tokens; names a token cannot have stay vouched for.
