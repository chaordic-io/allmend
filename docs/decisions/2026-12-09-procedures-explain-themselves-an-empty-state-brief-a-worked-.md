---
title: 'Procedures explain themselves: an empty-state brief, a worked example, a cheat sheet, / entries and a run preview'
date: 2026-12-09
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.77, R-3.1.90, R-3.6.99, R-3.6.101, R-3.6.117, R-3.6.118, R-3.6.119, R-3.6.165, R-3.10.43, R-3.10.52, R-3.10.53, R-3.10.54]  # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/vault/procedure_example/tests.rs, crates/vault-core/src/session/tests/procedures.rs, app/src/shell/notes/procedures.test.tsx, app/src/shell/VaultMenu.test.tsx, crates/vault-core/src/session/tests/procedure_check.rs, app/src/shell/editor/ProcedureHelp.test.tsx, crates/vault-core/src/session/procedure_edit/tests.rs, app/src/shell/editor/procedureSlash.test.tsx, app/src/test/e2e/procedures.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-12-09: "In the procedures view, before any exist, it would be nice to have a
short brief of what a procedure is and how to create one. … the generated note is just an empty
note with no instructions on how to proceed. Somehow, some guidance would be useful, perhaps in the
right bar or something? Give me some ideas here." Five ideas were offered; the owner: "I think 1-5
tbh." The proposal's eight questions: "Procedures: your recommendations."

## Decision

All five, as docs/proposals/procedure-guidance.md designs them:
1. The empty places (a project's Procedures tab, the Start procedure picker) say what a procedure is,
   with a New procedure button and "or mark any note as one".
2. Every "New procedure" writes a runnable worked example (inputs, a decision with a branch, relative
   dates, one line saying it is an example), in the app's language; it still asks for a name first
   and goes where it goes now. "Mark as procedure" never adds the example.
3. A cheat sheet in the side panel of a procedure note, above the note's procedure problems; it
   stays open until closed and "?" reopens it.
4. "/" entries in a procedure note: Decision, Section, Input.
5. A live run preview in the Start procedure dialog.
The Notes tab's Procedures section stays hidden while a vault has none.

## Alternatives turned down

- The example only in the vault's first procedure, or behind a checkbox (§Q6).
- An English-only example (§Q1); an "Untitled procedure" with no name asked (§Q2).
- A cheat sheet that collapses once the note has steps: every new procedure starts with steps (§Q4).
- A dry run in the run panel instead of a preview in the Start dialog (§Q5).

## Where

Built in eight steps (docs/proposals/procedure-guidance.md §6 and its "Built" list), 2026-12-09
to 2026-12-10:

1. The brief: R-3.6.117 (a project's Procedures tab) and R-3.6.118 (the picker), 06-ux.md
   "Procedures".
2. The worked example: R-3.1.90, R-3.6.119 and `create_procedure` in R-3.10.43; decision
   2026-12-09-new-procedure-is-one-core-op-create-procedure-writing-the-ex.
3. The cheat sheet: R-3.6.165 and R-3.6.101, the core's check R-3.10.52; decisions
   2026-12-09-the-procedure-check-shares-lint-s-problem-function-the-cheat and
   2026-12-10-start-procedure-in-the-writing-guide-shows-only-once-the-not. As the proposal's §3.3
   designs it, the procedure's problems come first in the side panel and the sheet under them;
   the problems stay when the sheet is hidden.
4. The "/" items: R-3.6.99, R-3.10.53; decision
   2026-12-10-the-slash-procedure-items-are-one-pure-core-call-edit-proced; their placement and
   refusals confirmed in 2026-12-10-the-owner-confirms-the-assumptions-of-2026-12-09-and-2026-12.
5. The run preview: R-3.6.118, R-3.10.54; decision
   2026-12-10-the-run-preview-runs-start-procedure-without-applying-it.

The whole journey, from a fresh vault's brief to a problem in the panel, is the last journey of
app/src/test/e2e/procedures.e2e.ts.
