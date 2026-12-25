---
title: 'Change: Should the server image ship a third-party notices file for the web app''s npm packages (and the server''s crates)'
proposal: docs/proposals/app-sync.md
status: dropped              # draft | ready | building | built | blocked | dropped
owns: [deploy, app/scripts/notices.ts, app/scripts/notices.test.ts, about.toml, Makefile, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a104' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
blocked-by:
---

## Brief

Should the server image ship a third-party notices file for the web app's npm packages (and the server's crates)? Answer: Generate and ship THIRD-PARTY-NOTICES in the image, as the desktop bundles do (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a104). Where: — built (task app-sync/08 · deploy/allmend-server/Dockerfile; docs/assumptions/app-sync.md#a64). The desktop bundles carry a notices file (R-3.6.145), but nothing in the spec says the server image must. Already recorded as an open assumption.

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
