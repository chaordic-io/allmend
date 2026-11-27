---
title: Merge uses its own diff over atoms instead of diffy
date: 2026-11-25
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: ["3.4"]                # the docs/SPEC.md section(s)
tests: ["crates/vault-core/src/diff.rs", "crates/vault-core/tests/sync/main.rs"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building `vault-core::merge` (phase 2 step 2, docs/proposals/sync-server.md §6; the product owner:
"do phase 1 and phase 2 in full now", 2026-11-25). The brief named `diffy` (a workspace dependency)
for the line diff3.

## Decision

- The merge diffs sequences of interned atom ids with its own Myers diff (linear-space middle-snake
  bisection, as in diff-match-patch) and its own diff3 chunking, in
  `crates/vault-core/src/diff.rs` (about 150 lines, property-tested against a dynamic-programming
  LCS for optimality and for covering every element once).
- An atom is a line, a whole frontmatter entry, or a task line keyed by the task it is, so the same
  diff serves lines, task identity (field edits are not line changes, moves are), frontmatter keys
  and the words of a title (R-3.4.2, R-3.4.3, R-3.4.8).
- Id-less tasks are matched by exact keys first and by title similarity (Dice on character bigrams,
  threshold 0.6, R-3.4.3) only among what is left, so large notes stay fast (3000 id-less tasks merge
  in milliseconds).

## Alternatives turned down

- **`diffy::merge`:** returns text with `<<<<<<<` markers, not hunks; parsing markers back is
  fragile (note text may contain them), and it diffs raw lines, so a field edit on a task line and a
  move of that task would conflict instead of merging (R-3.4.4, R-3.4.9).
- **`diffy` patches as a 2-way diff:** works only on strings; we would have to encode atom ids as
  fake lines and decode hunks, which is more code and less clear than the diff itself.
- **`similar`:** a good generic diff (already in the lock file through `insta`), but a new runtime
  dependency of the core for about 100 lines we can test exhaustively (E6).

## Conventions taken during the build

- `diffy` stays unused in the workspace dependency list; whoever owns the workspace manifest can drop it.
- A section with more than 40 000 base × side pairs of unmatched tasks skips the similarity step
  (its tasks merge as lines); this bounds the quadratic step.

## Amendment (2026-11-27)

The diff moved from `merge/diff.rs` to the crate module `crates/vault-core/src/diff.rs` once the
format layer's line-ending handling (`format/line_endings.rs`, R-3.1.4, R-3.3.43) began matching
lines with the same LCS. `format` is the bottom layer and `merge` builds on it, so the shared
algorithm sits below both instead of making `merge::diff` crate-visible, which gave the two modules
a dependency on each other (review finding vault-core-merge#1). Copying the function into `format`
was turned down: both callers keep sharing one implementation.
