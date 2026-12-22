---
title: 'Links and renames: Q1, Q3'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/session, crates/vault-core/src/ops, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.10.25]            # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests/file_ops.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T01:42:27.846Z'
base: 0991f8dfc07435b207eee829f479c4a1464ffa57
built: '2026-12-22T02:03:41.331Z'
built-tree: b52fe407b06adcfa7a6aa27a1161d2f257676d30
units: [vault-core-session]
blocked-by:
---

## Brief

Build the owner's answers to Q1, Q3 in docs/proposals/review-answers-2026-12-21.md (each question,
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

- Q1: `check_links_kept` (crates/vault-core/src/session/file_ops.rs) counts a link that pointed
  nowhere and now points at the moved file as kept; the `danglingLink` refusal kind is gone (the
  2026-12-21 answer replaces the refusal confirmed 2026-12-08). Tests: the rename and move cases in
  session/tests/file_ops.rs, and the property test now allows a repaired dangling link.
- Q3: a link that pointed at another file and now points at the moved file is `invalid` with
  `refusal` `{ kind: "linkTakenOver", note, link }`, after any lost link. `ops::rename_file_links`
  already gives such a link its file's path, so this is reached only when that path can't be
  written as a link (a folder name holding `#`); the tests use `C#/logo.png`.
- The app words `linkTakenOver` itself (`app/src/core/errors.ts`, `app/src/shell/errors.ts`,
  `error.linkTakenOver` in the twelve catalogues); its `danglingLink` handling and key are gone
  (review finding vault-core-session#1). Tests: `app/src/core/errors.test.ts` and the refused
  rename in `app/src/shell/notes/NotesTree.test.tsx`.
