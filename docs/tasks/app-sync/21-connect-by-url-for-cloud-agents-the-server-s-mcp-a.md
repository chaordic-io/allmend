---
title: 'Connect by URL for cloud agents (the server''s /mcp address and a token), in Connect'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/views, app/src/i18n/locales, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.78]             # the docs/SPEC.md section(s)
acceptance: [app/src/shell/views/ConnectDialog.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Proposal §3.13a "Connect by URL": once a vault syncs, the Agents page's "Connect an agent" also
offers cloud agents (ones that can't run the local MCP): the server's `/mcp` address and an agent
token for that agent, issued as task app-sync/17's own tokens are (role-scoped, R-3.8.7), shown once to
copy, with text in all twelve catalogues (written for each market, CLAUDE.md). Found missing by the
wrap-up task 16.

Read first: docs/proposals/app-sync.md (accepted; every question answered), CLAUDE.md, and the
decisions on app sync (`discipline decisions search app sync`). Mark anything the spec leaves open as
"(assumed <date>, not confirmed)" and report it.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
