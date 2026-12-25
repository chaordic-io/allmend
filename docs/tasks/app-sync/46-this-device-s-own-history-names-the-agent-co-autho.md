---
title: 'This device''s own history names the agent co-author of its merge, and a rename before the push keeps the credit'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/vault, crates/vault-core/src/sync, crates/vault-core/src/history, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.9.14, R-3.4.36]   # the docs/SPEC.md section(s)
acceptance: []               # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Task app-sync/38 made a device's merge that carries a held agent's text name `agent:<name>` as a
co-author on the server's record and on every other device's history (owner 2026-12-25, A145;
R-3.9.14, R-3.4.36). Its builder reported two gaps:
- This device's own history (its local Changes feed) still records the merge as the device's
  alone, because `Vault::write_merge` (crates/vault-core/src/vault/mod.rs) takes no credit. Let it
  take the co-authors and record them as the pushed change does.
- The credit note is kept by path, so a merged file renamed locally before it is pushed goes out
  as the device's alone. So does a pull that fails after writing the merge, if the process exits
  before a later pull saves the note. Make the note follow the rename (R-3.3.79: a note's records
  follow its renames), and save it with the merge.

Done when the local history names the agent, a rename before the push keeps the credit, and each
has a regression test that fails without it (the MemoryServer sync tests). Update the spec text
that says the local feed doesn't name it.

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
