---
title: Link suggestions put title matches first and leave out the note being edited
date: 2026-12-08
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [queries, ux]          # one or two of the spec's areas, e.g. invoicing
spec: ["3.2", "3.6", "3.10"]
tests: [crates/vault-core/src/index/suggest.rs, crates/vault-core/src/session/tests/links.rs, app/src-tauri/tests/core_bridge.rs, crates/vault-wasm/js/test/wasm.test.ts, app/src/core/tauri.test.ts, app/src/core/wasm.test.ts, app/src/shell/editor/NoteEditor.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Typing `[[Launch p` in the note "Launch announcement" listed "Launch announcement" itself first,
above "Launch plan": the suggestion search (R-3.2.24) gave its notes in path order and matched the
note's own body. The product owner had earlier suggested ranking title matches first. Offered as a
recommendation (title matches first, the note being edited left out); the owner's answer on
2026-12-08: "recommendations".

## Decision

- The `suggest` request (`[[` in the editor and in fields, the capture pickers, Link a note…)
  ranks its notes: first those whose title starts with the typed words (its first words are the
  typed ones, the last typed word starts the next), then those whose title has every typed word,
  then those that match only in the body. Within the first two groups a title of fewer words
  comes first, then a shorter title in characters; path order breaks every remaining tie, so the
  order does not depend on how the matches were found. Headings and tasks keep path order after
  the notes. Words are split and folded as the suggestion search already does (NFC lower case).
- `suggest` takes `from`, the note a link is being written in; that note is left out of the notes.
  Its headings (`[[#…`, `[[Note#…`) and its tasks (`[[@…`) are still offered, since a link to them
  is a real link. The note editor sends its own note; fields outside a note send none. `from`
  names a note of one vault: with every vault in scope it is refused as `invalid`.
- One implementation, in the core (`Index::suggest_notes`, `crates/vault-core/src/index/suggest.rs`);
  the app does not re-rank or filter.

Spec: R-3.2.24, R-3.6.21, R-3.10.5; docs/spec/06-ux.md (the editor).

## Alternatives turned down

- Ranking with ranked search's Tantivy scores (decision
  2026-11-28-ranked-search-runs-on-tantivy-with-its-index-per-device-in-m): the web build has no
  Tantivy index (R-3.2.29), so the same `[[` would order differently there; BM25 has no notion of
  "the title starts with what is typed", and its scores move with the vault's word statistics,
  so the order would not be stable. The suggestion search stays the index's own matching, ordered
  by a small deterministic key.
- Leaving the current note out in the app (filtering the editor's hits): every client (desktop,
  web, and later MCP or the CLI) would need its own copy of the rule; the core already knows each
  hit's path, so it filters once, before any limit is applied.
- Leaving the note out of every suggestion list: a link to one of its own headings or tasks is
  common and legitimate (procedures link `[[#Standard setup]]`), so only the note itself goes.
- Applying the same exclusion to the "Link to…" picker (R-3.6.98): left as it is for now; it
  lists notes through ranked search, and its heading rows need the note part to find the note
  itself (`Note#Heading`). Not asked for; raise it with the owner if it bothers.

## Conventions taken during the build

- "Closer" titles are measured by word count, then length in characters (assumed 2026-12-08, not
  confirmed): the fewer words beyond the typed ones, the closer the title.
- A note whose title matches but not at its start ranks after every title that starts with the
  typed words, however short it is.
- Over several vaults each vault's ranked hits follow the previous vault's, as before.
