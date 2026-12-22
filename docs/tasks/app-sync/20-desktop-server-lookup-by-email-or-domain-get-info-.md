---
title: 'Desktop: server lookup by email or domain, GET /info, accepting an invite, the Server page, quota refusals'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, crates/vault-core/src/sync/account, app/src/platform, app/src/shell/settings, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/11, app-sync/12] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.175, R-3.8.24]  # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/hosting.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

The desktop side of steps 12 and 13, which tasks app-sync/11 and 12 built for the server and the web
only (their paths did not include the shell). Read both tasks' reports in their decisions.

- Looking up a server from an email or domain through /.well-known/allmend, and reading GET /info,
  in the shell (vault-core's sync::account if the CLI should share it), so the desktop sign-in has
  the same two doors as the web.
- Accepting an invite link in the desktop app (today it only takes the link's server address).
- The operator's Server page on the desktop: the shell commands PlatformApi.accounts needs
  (serverPage, info, exportVault, importVault), so app/src/shell/settings/ServerPanel.tsx works there.
- A 403 `quota_exceeded` (for example on Upload) is said as the quota it is, not as access lost.

Tests against a real allmend-server (test-support), as the shell's other account tests do.
Read first: docs/proposals/app-sync.md §3.15-§3.16 and the hosting answers, CLAUDE.md.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
