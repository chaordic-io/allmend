---
title: 'Outcome lines: Q14, Q16'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/format, crates/vault-core/src/session, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.1.71]             # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/format/outcome.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T04:42:00.006Z'
base: 8e553ac170d9809a4295d707424d5e3ba7608fc3
built: '2026-12-22T04:58:12.954Z'
built-tree: a8bf51955e8612e720ce03deb8f8c7ece2991715
units: [vault-core-format, vault-core-session]
blocked-by:
---

## Brief

Build the owner's answers to Q14, Q16 in docs/proposals/review-answers-2026-12-21.md (each question,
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
