---
title: 'Change: Should the CLI also honour the certificate pinned by the app → Yes: the CLI trusts the pinned fingerprint from a'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-cli/src, crates/vault-cli/tests, crates/vault-core/src/sync/account, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a10' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T16:32:33.644Z'
base: a1a2e543de63a9ee7dde49e6ae0bf4a8e1364c0d
built:
built-tree:
units: []
blocked-by:
---

## Brief

Should the CLI also honour the certificate pinned by the app? Answer: Yes: the CLI trusts the pinned fingerprint from accounts.json too (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a10). Where: — built (task app-sync/03 · crates/vault-cli/src/remote.rs (http); docs/decisions/2026-12-21-the-desktop-app-checks-server-certificates-with-its-own-rust.md). The pin lives in the shared accounts.json. §3.11 calls the app stricter than the CLI and says nothing about the CLI reading pins.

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
