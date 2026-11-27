---
title: One link resolver matching paths ignoring case
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [format]               # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.49, R-3.2.22]                  # the docs/SPEC.md section(s)
tests: [ops::resolve::tests, ops::tests::r_3_1_49_links_resolve_paths_ignoring_case, index::tests::links_resolve_by_path_then_file_name_then_title, vault-cli tests/cli.rs (lint of cased links)]                  # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review questions 8 and 15 (2026-11-27). Q8: "R-3.1.49 and R-3.2.22 give different link-resolution
rules": operations and lint matched paths ignoring case, the index (backlinks, the UI) matched them
exactly, so `[[Notes/plan]]` for `notes/Plan.md` was valid to lint and rewritten by a rename while
the app showed it as broken. Q15: "Wiki and markdown links are resolved by two implementations that
disagree" (`ops/set.rs` and `index/links.rs`). The product owner answered both with "Take the
recommendation" (product owner, 2026-11-27). The accepted answers read: Q8 "Case-insensitive path
matching (NFC-folded) everywhere; record a decision and update both rules"; Q15 "One resolver (exact
paths, case-insensitive names and titles), so the app and lint agree. Goes with 8." 

## Decision

One resolver (`crates/vault-core/src/ops/resolve.rs`: `resolve_wiki`, `resolve_markdown`) used by
operations, lint, rename (`NoteSet`) and the index, backlinks, views and the UI (`Index`), each over
its own lookup tables. A wiki target resolves by path (with or without `.md`), then, for a target
without `/`, by file name or stem, then by title; a markdown destination resolves relative to its
note's folder, by path only. Paths, names and titles all compare NFC-folded and ignoring letter case
(Q8). Where Q8 and Q15's wording differ on paths, Q8 (the question about path case itself) is
applied, and Q15's "exact paths" is kept as a tie-break: among paths that differ only in case (a lint
error, R-3.1.3) the one spelt exactly as written wins, else the first in path order. Backlink keys
for markdown links are folded the same way, so backlinks list every link that resolves to a note.

## Alternatives turned down

- Keep two resolvers (lint and rename ignore case, the index matches exactly): the app and lint
  disagree on which links are broken.
- Exact paths everywhere with case-insensitive names and titles only (amend R-3.1.49): turned down
  by Q8's answer; case twins are already a lint error, so ignoring case is unambiguous.

## Conventions taken during the build

- The target is trimmed before resolving, in the index as in operations (operations already did).
- Q15's accepted wording says "exact paths"; read together with Q8 it is applied as the exact-spelling
  tie-break above. If the product owner meant exact-only path matching, Q8 and this decision need
  revisiting (reported 2026-11-27).
