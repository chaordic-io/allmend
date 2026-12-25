---
title: 'Change: While a refused agent''s changes are held, another device edits the same file and the next pull merges the two un'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server/src/http/sync.rs, crates/allmend-server/src/moving.rs, crates/allmend-server/src/moving, crates/allmend-server/tests, crates/vault-core/src/history, crates/vault-core/src/sync, crates/vault-core/proptest-regressions/sync, app/src-tauri/tests, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.9.14, R-3.4.36, R-3.4.21] # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/sync/tests/agent_refused.rs, crates/allmend-server/tests/db/cases/agent_attribution.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a145' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T18:38:22.691Z'
base: f3ffd1d2930dbc7c489629e125f95a6e5b185a71
built: '2026-12-25T19:24:06.522Z'
built-tree: 54043551743bd3e7c88eb4c0208b7c2ae451ae74
units: [vault-core-sync, vault-core-vault-history, vaultd, vaultd-http]
blocked-by:
---

## Brief

While a refused agent's changes are held, another device edits the same file and the next pull merges the two under that device's name; the agent's text then goes out as the device's (R-3.9.14: a file someone else also changed is the device's). Should held agent text in a merged file wait too? Answer: Other: Record the agent as a co-author of the merge now that co-authored records exist (task app-sync/22); the merge stays the device's, naming the agent (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a145). Where: — built (task app-sync/24 · crates/vault-core/src/sync/client.rs (SyncClient::round); docs/SPEC.md R-3.9.14, R-3.4.36). Possible before task 24, but holding the agent back makes the window longer. Found by task 24's builder.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

Can task app-sync/38's owned paths be widened to the server's push handler and the history module? The held agent can't be recorded as a co-author of the device's merge inside crates/vault-core/src/sync and app/src-tauri/tests alone. Answer: Widen owns to crates/allmend-server/src/http/sync.rs (check membership only for the `user:` co-authors and pass `agent:` ones through when the recorded actor is a person or device), crates/allmend-server/src/moving.rs plus its tests if needed, crates/allmend-server/tests, and crates/vault-core/src/history (let Coauthorship hold `agent:` co-authors without a session on a non-agent change; sessions stay people-only). Then build it in sync/attribution.rs (pushed_by/hold_back add the held agent as co-author of a merged file) and sync/client.rs, with tests against MemoryServer and the real server. (recommended) (agent (main session), 2026-12-25; docs/decisions/2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need-.md; was docs/assumptions/app-sync.md#a203).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- The pull notes the local agent whose own unpushed work alone a merge took in (the same history
  rule as R-3.4.27) in `.allmend/local/sync/state.json` (`merged_agents`); the device's put of that
  file names it in `coauthors` until a push of it commits (decision
  2026-12-25-a-merge-names-the-agent-whose-unpushed-work-it-took-in-from-).
- Assumed (not confirmed): every agent whose own unpushed work a merge took in is named, held or
  not, as the client cannot tell at pull time which agents are held.
- `Coauthorship::with_agents` holds agent co-authors; `Coauthorship::new` stays people-only for
  live sessions. Only a caller on a device may name an agent (push and vault-move import alike).
- Known limit: this device's own history records the merge as the device's without the agent
  (`Vault::write_merge` takes no credit and is outside this task); the server and other devices
  name it.
