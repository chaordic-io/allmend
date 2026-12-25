---
title: 'Change: What can the operator do on the Server page → Also change the sign-up mode and remove or disable accounts from t'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server/src, crates/allmend-server/migrations, crates/allmend-server/tests, app/src/shell/settings, app/src/platform, app/src/core, deploy, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/33]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.23, R-3.6.175, R-3.8.12] # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/account_admin.rs, crates/allmend-server/tests/db/cases/oauth.rs, app/src/shell/settings/ServerPanel.test.tsx, app/src/core/webServer.test.ts, app/src/platform/webAccounts.test.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a81' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T14:40:40.752Z'
base: dd691abb09dacfef68caf496e5503656acfca06f
built: '2026-12-25T15:18:21.863Z'
built-tree: 553eab8939874417797d114102944efaf8d98b34
units: [app-ui, app-ui-core, vaultd, vaultd-db, vaultd-http]
blocked-by:
---

## Brief

What can the operator do on the Server page? Answer: Also change the sign-up mode and remove or disable accounts from the app (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a81). Where: — built (task app-sync/12 · app/src/shell/settings/ServerPanel.tsx; docs/SPEC.md R-3.8.23). §3.16 names the page but not its actions. The read-only page is the conservative choice.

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

- Server: migration 0011 (`users.disabled_at`, `server_settings.signup_mode`); `PUT /server/signup`,
  `PUT`/`DELETE /server/accounts/{id}/disabled`, `DELETE /server/accounts/{id}`; `GET
  /server/accounts` says `disabled`. Decisions
  2026-12-25-a-disabled-account-is-a-column-on-users-that-every-token-loo and
  2026-12-25-removing-an-account-deletes-its-row-its-deleted-vaults-go-to.
- Web app: the Server page's sign-up choice, Disable/Enable and Remove (asks first) on other
  accounts' rows. The desktop shell doesn't ask for them yet (app/src-tauri is outside this task).
- Assumptions built on: A162, A166, A167, A168 (planned); and, reported by this build: an operator
  never disables or removes their own account (403); a disabled account's sign-in is answered
  `invalid_credentials`; a removed account's deleted vaults are purged at the next GC pass; the
  invites it sent go with it; Disable acts at once, Remove asks first.
