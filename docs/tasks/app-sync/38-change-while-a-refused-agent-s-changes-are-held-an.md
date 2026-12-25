---
title: 'Change: While a refused agent''s changes are held, another device edits the same file and the next pull merges the two un'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/sync, crates/vault-core/proptest-regressions/sync, app/src-tauri/tests, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
from: 'docs/assumptions/app-sync.md#a145' # the answered assumption it builds (docs/assumptions/…#aN): the answer approves it
started: '2026-12-25T16:34:08.628Z'
base: 89c60f38b6c4d1e6112b38bfede41cb275382f5b
built:
built-tree:
units: []
blocked-by:
---

## Brief

While a refused agent's changes are held, another device edits the same file and the next pull merges the two under that device's name; the agent's text then goes out as the device's (R-3.9.14: a file someone else also changed is the device's). Should held agent text in a merged file wait too? Answer: Other: Record the agent as a co-author of the merge now that co-authored records exist (task app-sync/22); the merge stays the device's, naming the agent (product owner, 2026-12-25; docs/decisions/2026-12-25-the-owner-changes-eleven-assumptions-2026-12-25-an-operator-.md; was docs/assumptions/app-sync.md#a145). Where: — built (task app-sync/24 · crates/vault-core/src/sync/client.rs (SyncClient::round); docs/SPEC.md R-3.9.14, R-3.4.36). Possible before task 24, but holding the agent back makes the window longer. Found by task 24's builder.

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
