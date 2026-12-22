---
title: 'Claims: Q8 to Q12'
proposal: docs/proposals/review-answers-2026-12-21.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [crates/vault-core/src/session, crates/vault-core/src/ops, crates/vault-core/src/sync, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.3.79, R-3.4.30]   # the docs/SPEC.md section(s)
acceptance: [crates/vault-core/src/session/tests/claims.rs, crates/vault-core/src/sync/tests/confirm.rs] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T02:33:40.696Z'
base: 0fe521fe1c8e22f5e0d389adea777a1fdea287be
built: '2026-12-22T02:59:24.543Z'
built-tree: 66cedf3335e3b7fa6949837744117c28fbefe77d
units: [vault-core-session, vault-core-sync]
blocked-by:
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

Q8, Q9, Q10 and Q12 were already in the code, as their answers say (`note_lineage`, `Standing::on`,
the release arm of `confirmed_async`); each one's tests fail with it reverted. Added tests for what
the answers name and no test pinned: the read log and the stale clock across a rename or move (Q8),
a description change (Q9), and Q11's known limit. R-3.3.79, R-3.4.30 and 04-sync "Claims" cite the
decision; Q11's limit is written there.

Assumption: Q11's answer documents the limit and turns down refusing, but the code refuses such
claims with a server (`unconfirmable`, confirmed 2026-12-08). Kept the refusal, so the documented
limit covers only a claim made without the server (assumed 2026-12-22, not confirmed; R-3.4.30).
