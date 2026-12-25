---
title: 'This device''s own history names the agent co-author of its merge, and a rename before the push keeps the credit'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/vault, crates/vault-core/src/sync, crates/vault-core/src/history, docs/SPEC.md docs/spec docs/decisions docs/DECISIONS.md docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.9.14, R-3.4.36]   # the docs/SPEC.md section(s)
acceptance: [r_3_4_36_this_device_s_history_names_the_agent_of_its_merge, r_3_4_36_a_merged_file_renamed_before_its_push_names_the_agent, r_3_4_36_a_confirmed_write_on_a_renamed_merged_file_names_the_agent, r_3_4_36_a_process_ending_after_a_failed_pull_keeps_the_merged_agent, r_3_4_36_a_failed_pull_keeps_the_merged_agent_for_the_next, r_3_4_36_a_credited_merge_names_its_agent_co_author] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-25T22:09:37.111Z'
base: 439daf3b046019e41c24f2ccdef7abaa9e082af6
built: '2026-12-25T23:07:03.784Z'
built-tree: 97a855a371255f99c92896deef15f415b05737b6
units: [vault-core-sync, vault-core-vault-history, vaultd, vaultd-db]
blocked-by:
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

- `Vault::write_merge_credited` beside `write_merge` (which stays uncredited, for the live
  session's merge); the pull names the merged agent on the merge's record, and on a binary
  clash's conflict copy that keeps the agent's version.
- The note is written to `state.json` at the merge (R-3.4.21), and follows renames history
  recorded (decision 2026-12-25-a-merge-s-agent-credit-is-noted-in-the-sync-state-at-the-mer).
  A round now saves its change id onto the state as the listing left it.
- Assumed (R-3.4.21, not confirmed): a rename history did not record (an outside `mv` of the
  changed file) is not followed.
- The gate's red run was `r_3_1_90_the_example_is_clean_for_any_title` (vault/procedure_example):
  a typed title `a&Gt;` reads as `a≫`, since R-3.1.7 removes inline markup from a title. The
  property now expects the title as R-3.1.7 reads `# <title>`; the shrunk case is a named test.
