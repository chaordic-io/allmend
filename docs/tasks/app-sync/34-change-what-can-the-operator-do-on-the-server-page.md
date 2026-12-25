---
title: 'Change: What can the operator do on the Server page → Also change the sign-up mode and remove or disable accounts from t'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/allmend-server/src, crates/allmend-server/migrations, crates/allmend-server/tests, app/src/shell/settings, app/src/platform, app/src/core, deploy, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/33]             # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a81' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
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
