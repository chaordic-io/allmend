---
title: 'App UI: Q2 drops into folders, Q4 narrowed print, Q17 sandbox wording, Q22 agent filter'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.42, R-3.6.64]   # the docs/SPEC.md section(s)
acceptance: [app/src/shell/notes/NotesTree.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T05:00:27.204Z'
base: 6a70cbb91e353c2721e3f7207247473091d7dbde
built: '2026-12-22T05:19:36.675Z'
built-tree: 8e3cb0dd1fd89aa470b15b21210ee7450973e615
units: [app-ui, app-ui-core, app-ui-editor, app-ui-tasks]
blocked-by:
---

## Brief

Build the owner's answers to Q2, Q4, Q17, Q22 in docs/proposals/review-answers-2026-12-21.md (each question,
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

- Q2: a note or file row in the notes tree takes a drop for the folder it is shown in
  (`row.parent ?? root`), that folder highlighted (NotesTree.tsx; R-3.6.42, R-3.6.64, 06-ux). The
  old test "is no drop target on a note or file row" is replaced, citing the decision.
- Q4: a list narrowed by "Assigned to" names the choice in its print subtitle after the status
  ("To do · Assigned to sam", "Assigned to me", "Unassigned") and shows its own empty state
  (`tasks.emptyAssigned`, `tasks.emptyAssignedBody` naming the option), in all twelve catalogues
  (TaskSection.tsx; the label logic moved from AssignFilter to `assigneeLabel` in people.ts;
  R-3.6.52, R-3.6.68, 06-ux). Convention: the narrowed text replaces the list's own empty text
  under Done too.
- Q17 and Q22 were already built as answered (R-3.6.80 wording, R-3.6.83 handle on clashes,
  collation order), pinned by ConnectDialog.test.tsx and ChangesView.test.tsx / agents.test.ts; the
  spec and tests now cite the decision, and a test for a label matching another agent's name was
  added.
