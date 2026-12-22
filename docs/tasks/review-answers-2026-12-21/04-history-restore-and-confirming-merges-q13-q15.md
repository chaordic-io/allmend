---
title: 'History, Restore and confirming merges: Q13, Q15'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/session, crates/vault-core/src/vault, crates/vault-core/src/history, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.3.81, R-3.10.32]  # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests/overwrites.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T03:37:14.713Z'
base: e03bd8bcee0a73fd5ff00f801b6bed4e5af3625c
built: '2026-12-22T04:22:41.150Z'
built-tree: 1c13735afecf0b378944be0db2fbe2acdf88b3e8
units: [vault-core-session, vault-core-vault-history]
blocked-by:
---

## Brief

Build the owner's answers to Q13, Q15 in docs/proposals/review-answers-2026-12-21.md (each question,
with its file, example and options, is quoted there, with the answer under it; the unit's history is in
`discipline review show <unit>`). Decision: docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md.
For each: a regression test that fails without the change, the change, and the spec text the
question names (cite the decision there). CLAUDE.md rules hold (minimal writes, never lose an edit,
tests for everything, twelve catalogues written for each market where a string changes).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Q13 (Restore and `restored` follow the note forward across whole-note renames and moves; `conflict`
  only when the lineage ends in a delete) was already built under the assumption of 2026-11-29 (`History::note_now`,
  `OverwriteScan::note_now`); its tests and R-3.10.32 now cite the owner's answer.
- Q15: `own_edit` already merged only the flagged changes' own edits; its fallback (when that merge
  would have to choose) still replayed the writer's own in-between changes. It now takes them out
  (`without_writers_own`, decision 2026-12-22-the-overwrite-fallback-range-takes-the-writer-s-own-changes-.md);
  regression test `r_3_10_32_restore_leaves_the_writer_s_own_text_out_when_the_edits_cannot_be_told_apart`.
- Assumed (2026-12-22, not confirmed, R-3.3.81): a writer's change that a flagged change built on
  (undoing it would have to choose) stays in the fallback range.
