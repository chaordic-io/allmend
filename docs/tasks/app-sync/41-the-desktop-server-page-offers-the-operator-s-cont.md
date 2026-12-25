---
title: 'The desktop Server page offers the operator''s controls: Make/Stop being operator, Disable/Enable, Remove, the sign-up choice, the storage limit'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri/src, app/src-tauri/tests, app/src-tauri/src/accounts, crates/vault-core/src/sync/account, app/src/core/hosting.ts, app/src/core/hosting.test.ts, app/src/platform, app/src/shell/settings, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.175, R-3.8.23, R-3.8.20] # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-25T19:45:47.858Z'
base: 859617ccb75ceb06f24b00a43c02df90e0476a16
built: '2026-12-25T20:12:06.878Z'
built-tree: 656245a539ce9224258c801b45735f37fd82ae53
units: [app-shell, app-ui, app-ui-core, vault-core-sync]
blocked-by:
---

## Brief

R-3.6.175 says the Server page is in the web app and in the desktop app, whose requests run in its
shell. Tasks app-sync/32, 33 and 34 built the operator's controls (Make operator, Stop being
operator, Disable/Enable, Remove, the sign-up choice) and the storage quota for the web app only.
The platform methods are optional, so the desktop page shows none of them today, and the spec text
carries "in the web app, the desktop app's shell not yet asking for the role/them".

Build the desktop side:
- Tauri shell commands in app/src-tauri/src/accounts (server.rs) for the role change, account
  disable/enable/remove and the sign-up mode, over vault-core's hosting client
  (crates/vault-core/src/sync/account/hosting.rs), with the device token; refusals keep their codes
  (409 last_operator, the vault-owner refusal for Remove).
- Each account's `operator` and `disabled` fields passed through the shell to the page.
- The storage limit from `/info`: vault-core `Limits` keeps the storage key, and
  app/src/core/hosting.ts `decodeServerInfo` reads it, so both apps show it on the Server page.
- Remove the "desktop not yet" clauses from R-3.6.175 once built.

Done when the desktop Server page shows the same controls as the web app, with tests: shell
commands against a real allmend-server (E5, as the existing accounts tests do), hosting.ts decoding
tests, and the page tests for the desktop platform.

<!-- What to build, precisely enough for an agent that knows nothing else: the proposal's build step,
the spec sections and decisions it rests on, and what done looks like (the acceptance tests). -->

Can task app-sync/41 own app/src-tauri/src/lib.rs and app/src-tauri/tests/core_bridge.rs? The new shell commands can't be reached without them. Answer: Add app/src-tauri/src/lib.rs and app/src-tauri/tests/core_bridge.rs to the task's owns and build it as briefed: four commands (accounts_set_operator, accounts_set_signup, accounts_set_account_disabled, accounts_remove_account), registered and counted 27 -> 31. Optionally also add app/src-tauri/tests/hosting.rs for the end-to-end shell tests; otherwise they go in the unit tests under src/accounts, as agents.rs does. (agent (main session), 2026-12-25; docs/decisions/2026-12-25-tasks-app-sync-37-38-and-41-own-the-files-their-builds-need-.md; was docs/assumptions/app-sync.md#a204).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

- vault-core `AccountApi::set_operator`, `set_signup` (`SignupChoice`), `set_account_disabled`,
  `remove_account`; `ServerAccount` carries `operator` and `disabled`, `ServerPage` the account's
  own `user_id`, `Limits` `storage_per_account` (absent from an older server: no limit).
- Shell commands `accounts_set_operator`, `accounts_set_signup`, `accounts_set_account_disabled`,
  `accounts_remove_account` (app/src-tauri/src/accounts/server.rs), registered (27 -> 31).
- Tests: app/src-tauri/tests/hosting.rs `r_3_6_175_the_desktop_server_page_offers_the_operator_s_controls`
  (real allmend-server); hosting.test.ts storage limit; accounts.test.ts decoder and adapter;
  ServerPanel.test.tsx the desktop page through the Tauri adapter.
- Assumptions (reported, not settled): the storage limit is worded "Each account can store up to
  {size}." with the app's byte units (formatSize); a server that names no storage limit has none.

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
