---
title: 'Phone layout: bottom bar, Today first, thumb-reach capture, swipe, touch toolbar, tablets on the desktop layout (step 17)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/07]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.1]              # the docs/SPEC.md section(s)
acceptance: [app/src/shell/layout/PhoneBar.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T13:54:40.867Z'
base: 16f399cb73b42e7eeca2b0b3ef37360286fa65ae
built: '2026-12-22T14:25:02.371Z'
built-tree: 652d3a8bd6087dbc4efadeeebc2b8af7ede6a9b0
units: [app-ui, app-ui-core, app-ui-editor, app-ui-tasks]
blocked-by:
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

- Spec: R-3.6.2 (a phone opens on Today), R-3.6.11 (the drawer opens from the bar), R-3.6.50 (the
  toolbar on touch), new R-3.6.171 (the bottom bar) and R-3.6.172 (swipes); 06 "Mobile specifics".
  Decision 2026-12-22-the-phone-s-bottom-bar-opens-the-drawer-from-notes-and-more-.
- Conventions: the bar is a third grid row below 768 px only ("Main places", 56 px items); the
  top bar's menu button is gone (`nav.openMenu`/`nav.closeMenu` removed); swipes are touch pointers
  only, axis decided past 10 px, committed at 72 px; the phone and tablet journeys
  (app/src/test/e2e/phone.e2e.ts) run in the existing web projects with `touch: true`.
- Assumptions (assumed 2026-12-22, not confirmed): Notes opens the drawer on its Notes tab rather
  than a Notes page; a phone opens Today in the kept layout's shown tab; a right swipe completes
  only an open task; Next week is the first day of next week by the vault's week start.
- Not here: §Q25's server vault list on the web (R-3.12.12, the web sync task); the PWA and iOS
  Safari's limits (step 18, app-sync/10).
