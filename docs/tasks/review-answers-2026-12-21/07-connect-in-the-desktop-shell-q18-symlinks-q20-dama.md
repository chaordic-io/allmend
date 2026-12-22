---
title: 'Connect in the desktop shell: Q18 symlinks, Q20 damaged connections.json, Q21 unknown rows'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src-tauri, app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.77]             # the docs/SPEC.md section(s)
acceptance: [app/src-tauri/src/connect/engine_tests.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T05:34:34.368Z'
base: 7aa3dd4793a6a70c45236bd78cefda0e03195d40
built: '2026-12-22T05:52:47.458Z'
built-tree: 361a7c672397a267f0f651821aebd8ec2f4c387b
units: [app-shell, app-ui-core, app-ui-tasks]
blocked-by:
---

## Brief

Build the owner's answers to Q18, Q20, Q21 in docs/proposals/review-answers-2026-12-21.md (each question,
with its file, example and options, is quoted there, with the answer under it; the unit's history is in
`discipline review show <unit>`). Decision: docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md.
For each: a regression test that fails without the change, the change, and the spec text the
question names (cite the decision there). CLAUDE.md rules hold (minimal writes, never lose an edit,
tests for everything, twelve catalogues written for each market where a string changes).

Q21 had no reviewer recommendation; the owner's answer is in the proposal. Read the question's full text with `discipline review show app-shell`.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Q18 and Q20 were already built and tested under review questions app-shell#4 and #8 (confirmed
  2026-12-08): write-through of links (`resolve_link`, `write_atomic`; tests
  `r_3_6_76_a_symlinked_config_stays_a_link_through_connect_disconnect_and_undo`,
  `r_3_6_81_a_symlinked_profile_stays_a_link_and_its_target_gets_the_block`) and the damaged or
  locked `connections.json` (`Loaded::Damaged`/`Locked`, `move_aside`; tests
  `r_3_6_77_a_damaged_file_is_moved_aside_never_overwritten`,
  `r_3_6_77_a_file_that_cant_be_read_or_is_newer_is_locked`). This task cites the 2026-12-21
  decision in R-3.6.76, R-3.6.77 and R-3.6.81. A read-only link target keeps Copy setup's reason
  `readOnly` (confirmed 2026-12-08) rather than the answer's `unreadable` (reported as an assumption).
- Q21: `unknown_row_gone` in engine.rs; `state()` lists such a record as gone and `disconnect()`
  drops it only then; otherwise kept as `unknown`, its row saying to remove it in that app or with
  a newer version (12 catalogues). Test
  `r_3_6_77_a_row_this_build_doesnt_have_is_dropped_only_when_the_other_app_no_longer_has_it`
  (fails without the change). Technical decision
  2026-12-22-an-unknown-connection-row-is-judged-gone-only-by-a-missing-f.
