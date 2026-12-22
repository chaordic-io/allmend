---
title: 'Desktop UI: Settings Accounts and Vaults, status indicator and popover, skipped files, conflict cards, twelve catalogues (step 6)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/02, app-sync/04] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.9, R-3.6.10, R-3.6.24] # the docs/SPEC.md section(s)
acceptance: [app/src/shell/settings/Accounts.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T09:02:10.104Z'
base: 286bd51459c83fcd069d5e4e41b56940dbe83600
built: '2026-12-22T09:40:33.487Z'
built-tree: 540ff32e92e1c6f1ee8f9f6096b6b8cda40164ba
units: [app-ui, app-ui-core, app-ui-tasks]
blocked-by:
---

## Brief

Build step 6: the desktop UI for §3.1, §3.2, §3.4 ("Status in the UI": states, the sidebar
indicator with the most urgent state, the popover per vault, skipped files with the CLI's advice),
§3.5 (the conflicts page and note cards, R-3.6.24), plus §Q11 (a): Settings → Agents lists and revokes
agent tokens. Settings → Accounts and → Vaults. Every string in all twelve catalogues, written for
each market (CLAUDE.md; de-CH never ß), times and counts through `Intl`. vitest for each component;
spec 3.6 and docs/spec/06-ux.md.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
