---
title: 'Change: Where does the home-server-on-Tailscale guide live → Other: Keep it in docs/guides/ and link it from deploy/READ'
proposal: docs/proposals/app-sync.md
status: dropped              # draft | ready | building | built | blocked | dropped
owns: [deploy/README.md, docs/guides, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a110' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
blocked-by:
---

## Brief

Where does the home-server-on-Tailscale guide live? Answer: Other: Keep it in docs/guides/ and link it from deploy/README.md (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a110). Where: — built (task app-sync/10 · docs/guides/home-server-on-tailscale.md). The task names docs/guides/, while the proposal said deploy/, which is outside this task's paths. A link from deploy/README.md is a one-line follow-up.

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
