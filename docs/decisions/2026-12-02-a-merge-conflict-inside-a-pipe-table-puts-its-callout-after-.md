---
title: A merge conflict inside a pipe table puts its callout after the table
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: ["3.4"]                # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/merge/tests.rs
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/visual-tables.md §3.7 and §Q7, accepted by the product owner on 2026-12-01 ("This is
the right shape. Pre-release."); §Q7 is unanswered and is built on its recommended answer (a),
assumed 2026-12-02, confirmed by the owner 2026-12-08. Two writers changing the same table row clash in the line merge,
and the callout went "after the local text of the stretch" (R-3.4.13): between two rows, where its
quote line ends the table, so the rows below it read as text until the conflict was resolved.

## Decision

In the merge's plan (`merge::engine`), a callout planned right after a table line that has more of
the table after it waits: it is written after the table's last line, or before the first following
line that is no table row, several in their order. Which lines are table lines, and which is a
table's last, comes from each version's own parse (`Doc` atoms carry `TableLine::Inside` / `Last`).
Both versions are kept as before: the local row in the table, the remote one quoted in the callout
under it (R-3.4.14). The regression test (two devices editing the same row) fails without the
change; the merge's golden cases and properties are unchanged.

## Alternatives turned down

- **A cell-by-cell table merge (§Q7 (b)),** like the field-wise task merge, so only edits to the same
  cell conflict: about half a day to a day more, and its own reading of rows across versions; left
  for if same-row conflicts turn out common.
- **The callout between the rows, as before (§Q7 (c)):** nothing is lost, but the table breaks into
  text until resolved.
- **Placing it by re-parsing the merged text:** the merge would have to write, parse and rewrite;
  the versions' parses already say where each table ends.
