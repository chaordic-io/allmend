---
title: 'Change: Should the bar''s More show a badge when something in the drawer needs attention (waiting decisions, conflicts) →'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell/layout, app/src/i18n/locales, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.171]            # the docs/SPEC.md section(s)
acceptance: ['app/src/shell/layout/PhoneBar.test.tsx: badges More with what in the drawer needs attention', 'app/src/shell/layout/PhoneBar.test.tsx: shows no badge on More while nothing needs attention'] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a70' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T12:42:18.741Z'
base: 500a4a45708e8efaaab40bda75a859e8e219f87e
built: '2026-12-25T12:58:25.895Z'
built-tree: c233a90ccf5930afda180db7967a679edc0a9765
units: [app-ui, app-ui-core]
blocked-by:
---

## Brief

Should the bar's More show a badge when something in the drawer needs attention (waiting decisions, conflicts)? Answer: A dot or count on More (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a70). Where: — built (task app-sync/09 · app/src/shell/layout/PhoneBar.tsx). The old menu button had no badge, and the spec doesn't ask for one on More.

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

- More (app/src/shell/layout/PhoneBar.tsx) reads the shared agents and conflicts (the providers the
  Shell already gives the drawer) and shows their sum in a `badge` beside its name, labelled
  `nav.moreBadge` ("# items need your attention", written per market in all 12 catalogues); none at 0.
  Notes carries none. Unreviewed changes and unavailable vaults are not counted (the answer names
  waiting decisions and conflicts).
- Assumption: a count rather than a dot (docs/assumptions/app-sync.md#a161).
- Convention: the existing `.badge` style is reused inline after the label; no new CSS (styles.css is
  outside this task's paths).
