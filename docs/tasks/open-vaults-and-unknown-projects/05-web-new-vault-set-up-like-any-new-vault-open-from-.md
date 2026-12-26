---
title: 'Web: New vault set up like any new vault; Open from server after signing in on the start page; start text names the server; a server vault keeps its name and is known as open'
proposal: docs/proposals/open-vaults-and-unknown-projects.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/VaultOpeners.tsx, app/src/shell/VaultOpeners.test.tsx, app/src/shell/settings/VaultSync.tsx, app/src/shell/settings/VaultSync.test.tsx, app/src/platform/webAccounts.ts, app/src/platform/webAccounts.test.ts, app/src/core/webStorage.ts, app/src/i18n/locales] # the paths this task changes; nobody else edits them meanwhile
depends-on: [open-vaults-and-unknown-projects/02] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.12.12, R-3.6.10]  # the docs/SPEC.md section(s)
acceptance: [app/src/shell/VaultOpeners.test.tsx, app/src/test/e2e/openVaults.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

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
