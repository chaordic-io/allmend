---
title: 'Co-editing on the desktop: the shell joins presence and live sessions'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, app/src/platform, app/src/core/live.ts, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/22]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.176]            # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/tests/live.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Proposal §3.15: the desktop app does not join presence or live sessions; only the web does (task 15
built it in app/src, without the shell). Add the shell's side, so two people on desktop, or one on
desktop and one on the web, co-edit as two on the web do. Test against a real server.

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
