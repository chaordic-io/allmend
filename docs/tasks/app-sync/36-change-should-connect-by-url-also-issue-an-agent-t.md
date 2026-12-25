---
title: 'Change: Should Connect by URL also issue an agent token and show it once to copy, for hosted agents that cannot sign in '
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri/tests/core_bridge.rs, app/src/shell/views/ConnectDialog.tsx, app/src/shell/views/ConnectDialog.test.tsx, app/src/platform, app/src-tauri/src, crates/vault-core/src/sync/account, app/src/test/e2e, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.78]             # the docs/SPEC.md section(s)
acceptance: [app/src/shell/views/ConnectDialog.test.tsx, app/src-tauri/src/accounts/agents.rs, app/src/platform/accounts.test.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a134' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T15:57:50.521Z'
base: 8ac720ccb906ce6c42c76248cd385d40a9e9a771
built: '2026-12-25T16:31:59.116Z'
built-tree: cc40d1c672b695464b28d3c8ddfc25af41819916
units: [app-shell, app-ui-core, app-ui-tasks, vault-core-sync]
blocked-by:
---

## Brief

Should Connect by URL also issue an agent token and show it once to copy, for hosted agents that cannot sign in through OAuth? Answer: Yes: Connect issues a role-scoped token (viewer or editor, for the chosen vault) and shows its secret once to copy, beside the address (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a134). Where: — built (task app-sync/21 · app/src/shell/views/ConnectDialog.tsx (CloudConnect); docs/SPEC.md R-3.6.78). The proposal (§3.13a) says the address plus the OAuth flow; the brief adds a token shown once. That needs a new platform call and Tauri command that return a secret, in app/src/platform and app/src-tauri, which this task doesn't own. The proposal also puts a token 'Create' button in Settings → Agents later.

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

- New shell command `accounts_issue_cloud_agent_token` (vault, agent, readOnly) over
  `vault_core::sync::account::issue_cloud_agent_token`; returns `{ token, secret }`, keeps nothing
  (decision 2026-12-25-a-cloud-agent-s-token-is-its-own-shell-command-that-keeps-no).
- Connect's cloud step has "An agent that can't sign in": vault, name (empty at first), access,
  "Create token"; each secret is shown under its server's address with a shown-once note.
- Assumed (2026-12-25, not confirmed; in R-3.6.78): the name starts empty; several tokens can be made
  in one visit; only the desktop app offers it.
