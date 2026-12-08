---
title: A PDF page cut short by a text cap is listed as skipped for too much text
date: 2026-12-02
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [search]               # one or two of the spec's areas, e.g. invoicing
spec: ["R-3.2.48", "R-3.3.76", "R-3.6.135"]
tests:
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_no_capped_text_is_dropped_unreported
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_a_page_cut_short_is_sent_cut_and_listed_as_skipped_for_too_much_text
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_a_page_just_under_the_page_cap_is_whole_and_one_just_over_is_cut
  - crates/vault-core/src/pdf/tests.rs r_3_2_48_the_text_kept_of_one_file_is_bounded
  - crates/vault-cli/src/output.rs r_3_3_76_index_status_says_how_far_the_pdfs_were_read
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question delta1#3 (2026-12-02), on decision
2026-12-02-pdf-text-is-capped-per-page-and-per-file: the per-page cap (1 MiB,
`MAX_PAGE_TEXT_BYTES`) and the per-file cap (64 MiB, `MAX_FILE_TEXT_BYTES`) dropped text silently,
and a PDF that lost text to them still counted as fully read, so a user could never learn that
search misses part of it. The question waits for the product owner; this is the recommended answer,
built as an assumption (assumed 2026-12-02, confirmed by the owner 2026-12-08).

## Decision

- Both caps stay as they are.
- A page whose text the extractor cut short at the page's cap keeps the text read up to the cap
  (it is searched) and is also listed in the cache entry's `skipped` with the new reason
  `too-much-text`. The extractor says so per page (`PageRead.cut`), and the helper's page line
  carries it (`{"page":N,"text":…,"cut":true}`); the web's worker sends the same line.
- A page left without text because the file's cap was reached is listed the same way.
- Being skipped, such a page makes its PDF "not fully read": it is counted in `skipped_pages`,
  listed in Settings → Search's "Not fully read" as "Page N skipped: had too much text" (in every
  locale), and Open goes to its first skipped page, as for the other reasons. `allmend index
  status` adds ", N for too much text" after the skipped pages; `--json` and MCP carry the reason.
- The extractor's name became `lopdf 0.47.0 + allmend walk 3`, so entries written before are read
  again and a page capped then is reported now.

Confirmed by the product owner on 2026-12-08 ("agree to all assumptions"; decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08).

## Alternatives turned down

- (a) Keep dropping silently: the user can't tell search misses text; turned down by the question
  itself.
- A separate state or count for capped text beside `skipped`: a second way to say "not fully
  read", in the core, the protocol, the CLI and the app, for the same user meaning.
- Dropping the cut page's text altogether, so a skipped page has no text as for the other
  reasons: it throws away up to 1 MiB of good text for no gain.
- A second protocol line (`{"page":N,"skipped":"too-much-text"}` after the page's text): a helper
  killed between the two lines would lose the report; one line keeps it atomic.
