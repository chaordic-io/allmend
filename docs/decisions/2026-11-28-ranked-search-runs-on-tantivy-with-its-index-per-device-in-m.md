---
title: Ranked search runs on Tantivy with its index per device in .mimirbase/local
date: 2026-11-28
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [queries, ux]
spec: ["3.2", "3.3", "3.6", "3.10"]
tests:
  - crates/vault-core/src/search/tests.rs
  - crates/vault-core/src/search/snippet.rs
  - crates/vault-core/src/search/words.rs
  - crates/vault-cli/tests/cli.rs
  - crates/vault-mcp/tests/mcp.rs
superseded-by:
---

## Trigger

docs/proposals/search-and-rag.md, accepted; step 1 scheduled by the product owner on 2026-11-27:
"let's stop at regular search first (step 1), before going to embeddings etc. ... Just a decent text
search that's not just substring matching will be a huge imprvement on most tools in this space."
The proposal's §Q-a 4(a): the web app uses an in-browser index if Tantivy runs in wasm, else the
simple search. SPEC R-3.2.29 (written before the build) names the behaviour; this records the
technical choices under it.

## Decision

- **Tantivy 0.27** (quickwit-oss, MIT) in `vault-core::search`, only on native targets, with
  `default-features = false` and the features `lz4-compression`, `stemmer` (and `mmap` natively).
  No zstd (C code that does not cross-compile for every portability target). Its Snowball stemmers
  (the `frostem` crate, BSD-3-Clause) cover every UI locale: English, German (also `de-CH`), French,
  Italian, Spanish, Dutch, Swedish, Danish, Norwegian (`nb`), Finnish.
- **One document per note and per task**, each text field indexed twice: stemmed with positions
  (exact words, phrases; BM25) and as written (prefix of the last word, one edit for words of 5
  letters or more; constant scores at 0.4 and 0.25 of the field's boost). Boosts: note title 10,
  headings 6, task title 5, tags 4, body 2, task description 1.5, path 1. Words are split by our
  own tokenizer (`search::words`, the R-3.2.24 split, NFC lower case), registered in Tantivy, and
  the snippets and highlights are computed by the same code from the session's text, so what the
  index matched is what the snippet marks. Tantivy's own query parser and snippet generator are
  not used: its syntax would clash with the query language, and its snippets do not mark prefix or
  fuzzy matches.
- **The index on disk** in `.mimirbase/local/search/v<schema>-<language>/` (`MmapDirectory`) where
  the vault is a local folder (`Fs::local_dir`; not through a symlinked `.mimirbase/` or
  `local/`), else in memory. Opened on a session's first search, read back, then caught up by
  content hash (notes changed while closed re-indexed, missing ones dropped); unreadable or of
  another schema: rebuilt; folders of older schema versions removed. After that it follows every
  note the session re-reads (watcher, own writes) and commits before the next search.
- **One writer per index**: Tantivy's lock file. A second process (the CLI or stdio MCP beside the
  running app) does not wait or fight for it: its session builds its own index in memory, which
  `index status` reports as `memory`.
- **The query-language part** is the 02 parser's: top-level words and phrases are the full text,
  every other term filters through the query engine (tasks) or a note reading of the same terms
  (tags, `in:`, `note:`, `project:`, `links:`, `vault:`; task-only terms never match a note).
- **The web build keeps the suggestion search's matching** for ranked search's API (product
  owner, 2026-11-28: docs/decisions/2026-11-28-the-search-assumptions-of-step-1-are-confirmed-as-built.md;
  SPEC R-3.2.29). The spike (scratch crate, 2026-11-28): Tantivy 0.27
  builds for `wasm32-unknown-unknown` (with getrandom's `wasm_js` backend and uuid's `js`) and
  searches correctly with `SingleSegmentIndexWriter`, but `IndexWriter` cannot start there (its
  segment updater always builds a rayon thread pool: "Failed to spawn segment updater thread"), so
  there are no incremental updates: every edit rebuilds the whole index (about 63 ms for 10,000
  short documents in Node, far more for real notes with bodies). It adds about 1.16 MB gzipped to a
  stripped opt-level 3 build (1.27 MB with the name section; 0.88 MB at opt-level z, 2 to 3 times
  slower), above the +1 MB the brief allowed. So `vault-core` takes Tantivy only off wasm32, and
  the web client's `search` answers with R-3.2.24's matching (every word a prefix, no stems), every
  hit scored 0 in path order, with snippets and highlights from the same code.
- **Cost**: 45 crates enter the lockfile (tantivy and its own sub-crates, rayon, crossbeam,
  memmap2, fs4, lz4_flex, frostem, levenshtein_automata, bon, typetag and others); all pass
  `cargo deny` (licences, advisories, sources). Binary size: see "Size" below.
  Index rebuild of 10,000 notes and 50,000 tasks: 0.32 s; searches 4 to 43 ms (release, in
  memory; the slowest a fuzzy word over 20,000 tasks with a tag filter).

## Size

The release `mimirbase` CLI (Linux x86-64), stripped, is 24.2 MB; the symbols of Tantivy, its
crates (rayon, crossbeam, frostem, lz4_flex, fst, columnar, sstable, typetag and the rest) and
`vault_core::search` add up to about 3.0 MB of it (measured from `nm` symbol sizes, 2026-11-28).
The desktop app links the same code, so its binary grows by about the same 3 MB before the
AppImage's compression; the web build's WASM does not change (Tantivy is not in it).

## Alternatives turned down

- **SQLite FTS5** (rusqlite): C code, weaker per-language stemming, and turned down for the client
  index already (docs/decisions/2026-11-25-clients-index-in-memory-and-keep-local-history-as-files-with.md).
- **Our own inverted index with BM25** on the existing in-memory index: small, but stemming,
  phrases with positions, fuzzy matching and ranking would all be ours to write and keep.
- **Other Rust engines** (milli/meilisearch's core, sonic, bm25 crates): milli brings LMDB (C) and
  a larger tree; the small BM25 crates have no stemming per language, phrases or fuzzy matching.
- **Tantivy in the web build** (single-segment rebuilds): turned down for the cost above; revisit
  when Tantivy's writer runs without threads or the web build gets wasm threads.
- **Syncing the index**: derived data, per device (the proposal §4).

## Tried and abandoned

- Tantivy's `IndexWriter` in wasm32 with one worker thread, no merge threads and `NoMergePolicy`:
  fails to start every time (above).

## Conventions taken during the build

- A request without a status choice gets every task (MCP, the CLI); the app's search page sends
  its own, starting at To do (both confirmed by the product owner, 2026-11-28:
  docs/decisions/2026-11-28-the-search-assumptions-of-step-1-are-confirmed-as-built.md; SPEC R-3.2.29).
- A note hit's line is its first line with a matched word (the title's `# ` heading counts), else 1.
- Snippets: about 160 characters from up to 40 before the first match, whitespace collapsed, `…`
  where cut.
- Text that does not parse as a query is searched word by word; the last word is a prefix unless
  the text ends in a phrase.
- The CLI and stdio MCP stem in the system's language (`LC_ALL`, `LC_MESSAGES`, `LANG`), else en-US.
- No error is logged when the disk index is busy or unusable: an in-memory index is an expected
  outcome, reported by `index status` (E9).
