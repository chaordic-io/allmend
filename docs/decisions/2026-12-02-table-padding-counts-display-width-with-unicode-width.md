---
title: Table padding counts display width with unicode-width
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.1"]                # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/format/table_edit/tests.rs
  - crates/vault-core/tests/format/table_props.rs
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

docs/proposals/visual-tables.md §2 ("Display width for padding") and §4: the table ops pad columns
(decision 2026-12-02-the-core-writes-pipe-tables-through-table-ops-padding-only-w), and CJK and emoji
take two columns in a monospaced editor. The proposal named `unicode-width` and left its licence
and maintenance to be checked in step 2, with counting `char`s as the fallback.

## Decision

`unicode-width` 0.2.3 (MIT OR Apache-2.0; unicode-rs; published 2026-10-28; `default-features =
false`, so without the CJK-ambiguous tables) measures a cell's display width by UAX #11 East Asian
Width, in vault-core (`format::table_edit`) and its table property test. Checked on 2026-12-02: the
crate has no dependencies of its own, hundreds of millions of downloads of its 0.2 line, is maintained by
the unicode-rs organisation (the same as `unicode-normalization`, already in use) and is what
rustc's own diagnostics use; `cargo deny check` passes with it, and it enters the fuzz workspace's
lockfile too. Every character counts as `unicode-width` says (a tab as one column).

## Alternatives turned down

- **Counting `char`s.** No dependency, but a column holding CJK text or emoji never lines up, and
  those are the cells most often misaligned in hand-written tables.
- **Counting grapheme clusters (`unicode-segmentation`).** Closer for combining marks, but a CJK
  character is still one cluster and two columns wide; width, not clusters, is what lines pipes up.
- **The `cjk` feature (ambiguous-width characters as two).** Only right in East Asian legacy
  terminals; editors and GitHub's monospace fonts draw them one wide.
