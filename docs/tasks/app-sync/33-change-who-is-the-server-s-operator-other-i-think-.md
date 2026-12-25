---
title: 'Change: Who is the server''s operator → Other: I think: first account by default, operator role can then be handed over o'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server/src, crates/allmend-server/migrations, crates/allmend-server/tests, app/src/shell/settings, app/src/platform, app/src/core, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.8.23, R-3.6.175]  # the docs/SPEC.md section(s)
acceptance: [crates/allmend-server/tests/db/cases/operators.rs, app/src/shell/settings/ServerPanel.test.tsx, app/src/core/webServer.test.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a80' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T13:57:30.903Z'
base: bf1c3f6f13c5cbf06730b90d7e563a3813065a6f
built: '2026-12-25T14:25:55.076Z'
built-tree: 3fbe91f939fe50d68eba14e7e8a26a8029cb2960
units: [app-ui, app-ui-core, vaultd, vaultd-db, vaultd-http]
blocked-by:
---

## Brief

Who is the server's operator? Answer: Other: I think: first account by default, operator role can then be handed over or shared with others (to reduce bus factor) (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a80). Where: — built (task app-sync/12 · crates/allmend-server/src/db/operator.rs; docs/SPEC.md R-3.8.23). §Q20 (a) asks for an operator Server page but doesn't say how the operator is known.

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

- Server: `operators` table (migration 0010) with the first account standing in while it is empty;
  `PUT`/`DELETE /server/accounts/{user_id}/operator`; `operator` on each listed account; 409
  `last_operator`; changes serialised on the `server_settings` row (decision
  2026-12-25-operators-are-rows-of-their-own-table-the-first-account-stan).
- Web app: **Make operator** / **Stop being operator** on the Server page, in all 12 catalogues.
- Assumed (not confirmed): an operator steps down only themselves, never takes the role from
  another operator (403 `forbidden`; R-3.8.23).
- Not built here: the desktop app's buttons. Its Server page is read by the shell
  (app/src-tauri/src/accounts/server.rs over vault-core's hosting client), outside this task's
  paths; until a task adds the shell command and the `operator` field there, the desktop page shows
  no role buttons (the API's `setOperator` is absent there).
