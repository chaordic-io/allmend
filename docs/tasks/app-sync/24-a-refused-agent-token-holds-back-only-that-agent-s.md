---
title: 'A refused agent token holds back only that agent''s changes; the MCP says to renew its sign-in'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync, crates/vault-mcp, crates/vault-cli/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.36]             # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/sync/tests/agent_refused.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-23T14:17:40.806Z'
base: 592d63746cb5ba577080f50b15649af586b8306f
built: '2026-12-23T14:53:26.351Z'
built-tree: cc3074b8aeb023d81c8576c5073eb991958f25c4
units: [vault-cli, vault-core-sync, vault-mcp]
blocked-by:
---

## Brief

Task 17 built: when the server refuses an agent's own token, the whole sync round stops, so other
people's waiting changes in the vault wait too, until the token is renewed. Hold back only that agent's
changes (they wait, marked as the agent's sign-in needing renewal) and push the rest; never push them as
the device (decided: hiding who wrote is not acceptable). The MCP's refusal of a claim for that reason
says to renew the agent's sign-in in Connect, not a generic sync error.

Read first: docs/proposals/app-sync.md (accepted; every question answered), CLAUDE.md, and the
decisions on app sync (`discipline decisions search app sync`). Mark anything the spec leaves open as
"(assumed <date>, not confirmed)" and report it.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- The round holds back the actors whose push came back `agent_token_refused` and pushes the rest,
  then fails with the last refusal, so the app's `agentSignIn` and `allmend sync`'s exit 1 stay as
  they were (assumed 2026-12-23, not confirmed: a failed round rather than a synced one reporting
  the held agent). A127 now has the hold-back option checked.
- The MCP refuses such a claim or release as `agent_sign_in`, saying to renew the agent's sign-in
  in Connect (or unlock the keychain); the CLI exits 1 for it (assumed 2026-12-23, not confirmed:
  the code's name, and one message for both causes).
- Decision: docs/decisions/2026-12-23-a-refused-agent-token-holds-back-only-that-agent-s-changes-i.md.
