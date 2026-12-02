---
title: PDF text is capped per page and per file
date: 2026-12-02
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [search]               # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.2.48"]           # the docs/SPEC.md section(s)
tests:
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_a_form_drawn_again_and_again_gives_at_most_the_page_text_limit
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_the_text_kept_of_one_file_is_bounded
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_a_page_s_line_with_the_most_text_fits_the_parent_s_reader
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding vault-core-pdf#1 (security, medium): R-3.2.48's limits protected only the helper.
A small PDF whose page draws one compressed form `XObject` thousands of times makes tens of MB of
text per page, under the 64 MiB line limit and inside the page time, and the parent (desktop app,
CLI, stdio MCP; the web build's worker likewise) kept every page in memory, in the cache file and
in the index twice: gigabytes from one file.

## Decision

- The extractor stops adding text to a page at `MAX_PAGE_TEXT_BYTES` (1 MiB), keeping what it read
  so far, and stops walking the page's content there; the bound holds after NFKC too. It is in
  `vault_core::pdf::extract`, so the helper and the web's worker get the same bound.
- The helper's line limit (`MAX_LINE_BYTES`) is twice that plus 1 KiB: a page's text has no
  control character but the line break, so JSON escaping at most doubles it.
- A cache entry keeps at most `MAX_FILE_TEXT_BYTES` (64 MiB) of text per PDF
  (`CacheEntry::apply`); the pages past it are recorded as read, without text.
- In the spec as assumed (2026-12-02, not confirmed), beside §Q2's other limits; a normal page of
  text is a few KB, so no real document is expected to reach either cap.

## Alternatives turned down

- Only lowering the line limit: a page over it would end the helper as a `crash`, losing the
  page's text altogether, and the web build has no such line.
- A memory limit on the parent: the parent is the app, the CLI or MCP; it can't be capped, and a
  cap would end it instead of the one file.
