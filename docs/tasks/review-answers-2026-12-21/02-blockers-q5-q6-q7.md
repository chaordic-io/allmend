---
title: 'Blockers: Q5, Q6, Q7'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/session, crates/vault-core/src/lint, crates/vault-mcp, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.1.70, R-3.2.34]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests/blockers.rs, crates/vault-core/src/lint/tests.rs, crates/vault-mcp/tests/mcp.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T02:09:28.818Z'
base: ead58b0c1b79fc6a6367915d7fc927873b310500
built: '2026-12-22T02:31:07.668Z'
built-tree: 6befd5c0df6dd2052141dafd1faad09b3bdac6f1
units: [vault-core-format, vault-core-session, vault-mcp]
blocked-by:
---

## Brief

Build the owner's answers to Q5, Q6, Q7 in docs/proposals/review-answers-2026-12-21.md (each question,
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
