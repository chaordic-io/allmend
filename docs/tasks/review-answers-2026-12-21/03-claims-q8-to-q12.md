---
title: 'Claims: Q8 to Q12'
proposal: docs/proposals/review-answers-2026-12-21.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/session, crates/vault-core/src/ops, crates/vault-core/src/sync, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.3.79, R-3.4.30]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests/claims.rs, crates/vault-core/src/sync/tests/confirm.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Build the owner's answers to Q8, Q9, Q10, Q11, Q12 in docs/proposals/review-answers-2026-12-21.md (each question,
with its file, example and options, is quoted there, with the answer under it; the unit's history is in
`discipline review show <unit>`). Decision: docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md.
For each: a regression test that fails without the change, the change, and the spec text the
question names (cite the decision there). CLAUDE.md rules hold (minimal writes, never lose an edit,
tests for everything, twelve catalogues written for each market where a string changes).

Q11 and Q12: crates/vault-core/src/sync/confirm.rs may already hold part of the answer (a release with nothing to push counts locally; a claim with nothing to push is `Unconfirmed`); check it against the answers, keep what matches, and make R-3.4.30 and docs/spec/04-sync.md 'Claims' say it.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
