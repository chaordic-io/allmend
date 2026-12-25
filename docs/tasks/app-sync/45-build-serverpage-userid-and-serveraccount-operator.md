---
title: 'Build: ServerPage.userId and ServerAccount.operator/disabled stay optional, and ServerInfo.storagePerAccount was made op'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri/tests/live.rs, app/src/platform, app/src/core/hosting.ts, app/src/core/hosting.test.ts, app/src/shell/settings, app/src-tauri/src/accounts, crates/vault-core/src/sync/account] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a222' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T21:30:04.455Z'
base: 72449ebaa41f5ba128c11176abdb42131ce77ab4
built: '2026-12-25T22:09:00.227Z'
built-tree: ccc2f6308c5679e67be1c45975295d4d511f78d9
units: [app-shell, app-ui, app-ui-core]
blocked-by:
---

## Brief

ServerPage.userId and ServerAccount.operator/disabled stay optional, and ServerInfo.storagePerAccount was made optional, though every producer now always sets them Answer: Make every adapter report them: make the fields required and delete the guard and its test, citing the decision (agent (main session), 2026-12-25; docs/decisions/2026-12-25-the-server-page-s-account-fields-are-required-every-platform.md; was docs/assumptions/app-sync.md#a222). Where: — **blocking**: nothing built (app/src/platform/accounts.ts:166). Review (simplicity): Must every platform adapter now report each account's operator and disabled flags? The web and desktop adapters both do. If they must, the test 'offers no role change where the platform doesn't say who runs the server' covers a state that can no longer happen and can be deleted, with the fields made required.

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

- `ServerPage.userId` and `ServerInfo.storagePerAccount` were already required (the latter
  `number | null`, `null` for no limit); `decodeAccounts` already refused an account without the
  flags. `ServerAccount.operator`/`disabled` are now required (app/src/platform/accounts.ts), the
  `operator === undefined` guard in `OperatorButton` and the `=== true` checks in ServerPanel.tsx
  are gone, and the test 'offers no role change where the platform doesn't say who runs the server'
  is deleted, citing docs/decisions/2026-12-25-the-server-page-s-account-fields-are-required-every-platform.md.
  The panel's fixture accounts now carry both flags. No new assumption.
