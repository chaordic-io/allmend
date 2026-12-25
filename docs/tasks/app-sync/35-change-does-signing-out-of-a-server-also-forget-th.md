---
title: 'Change: Does signing out of a server also forget the agent tokens this computer keeps for it → Yes: sign-out revokes and'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri/src/accounts, crates/vault-core/src/sync/account, app/src/shell/settings/Accounts.tsx, app/src/shell/settings/Accounts.test.tsx, crates/vault-cli/src, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.4.32, R-3.4.36]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-cli/src/agent_tokens_tests.rs, crates/vault-core/src/sync/account/agents/tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a130' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T15:33:50.013Z'
base: 860f02d93efbefdc34276596a377ef1d26a67076
built: '2026-12-25T15:56:32.563Z'
built-tree: 132484f028511aa8271ab533c473b80c024395f6
units: [vault-cli, vault-core-sync]
blocked-by:
---

## Brief

Does signing out of a server also forget the agent tokens this computer keeps for it? Answer: Yes: sign-out revokes and forgets them too (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a130). Where: — built (task app-sync/17 · docs/SPEC.md R-3.4.36). The spec says nothing about this. Sign-out is left unchanged.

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

- `account::sign_out` revokes each kept agent token (`DELETE /agent-tokens/{id}`) with the device
  token before `POST /auth/logout`; `AccountStore::sign_out` then forgets them
  (`AccountStore::forget_agents`) on every path, the app's plain-http one included.
- Convention: an agent token the server could not revoke makes the sign-out report the server as not
  told (the app's existing "couldn't be reached" note); its copy still names only the device.
- Tests: `r_3_4_36_sign_out_revokes_and_forgets_the_agent_tokens` (real server, E5; a failed
  revocation through a proxy), and three store tests in `agents/tests.rs` (forgotten on sign-out,
  forgotten untold with no sign-in left, a locked keychain keeps one and reports it).
- The "code changed without a test" report is a misreading: every file it names under `crates/` is
  a test except `agents.rs`, `api.rs` and `mod.rs`, and their tests are `agents/tests.rs` and
  `agent_tokens_tests.rs`. Discipline's default test globs (`**/*_test.*`, `**/tests/**`, ...) match
  neither this project's `tests.rs` modules nor its `*_tests.rs` files, and
  `.claude/review/project.json` sets no `testGlobs`.
