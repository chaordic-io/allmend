---
title: 'Phone layout: bottom bar, Today first, thumb-reach capture, swipe, touch toolbar, tablets on the desktop layout (step 17)'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/07]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.1]              # the docs/SPEC.md section(s)
acceptance: [app/src/shell/layout/PhoneBar.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Build step 17: §3.19 "The phone on the web" layout: below 768 px a bottom bar
(Today · Upcoming · Inbox · Notes · More, §Q26), Today first, thumb-reach capture, swipe to complete
and reschedule, the formatting toolbar on touch, no tabs, safe areas; tablets (≥768 px) keep the
desktop layout; lists open on tap (§Q25). Twelve catalogues; vitest; Playwright phone and tablet
profiles; spec 3.6 and 06.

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
