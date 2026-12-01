---
title: 'Insights keep their counters in the index and history''s daily buckets'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [queries, tests]       # one or two of the spec's areas, e.g. invoicing
spec: [R-3.2.36, R-3.2.37, R-3.2.38, R-3.2.39, R-3.2.40, R-3.10.47]
tests: [crates/vault-core/src/index/graph_tests.rs, crates/vault-core/src/history/buckets.rs, crates/vault-core/src/session/tests/insights.rs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 1 of docs/proposals/insights.md (accepted with every recommendation, product owner
2026-11-28; decision 2026-11-28-insights-are-built-for-100-000-note-vaults-local-graph-first): "incremental
link and task counters, history buckets, the graph and stats APIs; scale benchmarks". The proposal
left where the counters live and how they stay right to the build.

## Decision

- **The link graph lives in the index** (`crates/vault-core/src/index/graph.rs`): every note's links
  resolved once, with links in and out per note, broken links, orphans (an ordered set) and hubs
  (ordered by links in). A link's target depends on other notes, so a change to one file
  re-resolves only the links filed under the keys that file is found by (its path, path without
  `.md`, name, stem and title, and its tasks' `@id`s): the backlinks' own keys, now one function
  (`note_keys`). Inside `Index::bulk` (opening a vault) it is rebuilt once at the end instead; a
  cache load rebuilds it too. The graph is part of the index's equality, so the existing property
  "incremental updates equal a rebuild" covers it, and a new one compares it with a recount from
  `links_from` after creates, edits, renames, removes, templates-folder and procedure flips and
  bookmarks moves.
- **Task counters are derived-table facts** (`index/stats.rs`, in `Derived`): open, done, cancelled,
  open tasks by `@due` and done tasks by `@done`, each date kept as written and placed on the
  viewer's day at query time (a lookup reads one written day either side).
- **History's daily buckets** (`history/buckets.rs`): per UTC day and actor, changes and the task
  events of R-3.3.95 that matter for stats, plus "undone by someone else", in
  `.allmend/local/insights/buckets.json`, absorbed from the last record seen (found by id, which
  compaction keeps for the last record of a day and file; else by time). Compaction brings kept
  buckets up to date before it merges, so a bucketed number never changes; a vault whose stats were
  never asked for pays nothing then.
- **Untouched notes** read history's in-memory "last record touching a path", no new state.
- **Scale benchmarks** at the 2026-11-28 decision's sizes are `#[ignore]`d tests run by a new gate
  target, `make scale` (`cargo test -p vault-core --release --lib -- --ignored --test-threads=1 ::scale_`: the benchmarks named `scale_…`, a guard test keeping the names and the ignore marker together, and the target failing when none ran), because a
  100,000-note vault takes minutes in a debug or coverage build. Measured on the build machine
  (release, AMD Ryzen 7 8845HS, 2026-12-01): building the index 9.9–11 s, of which resolving every
  link about 1.8 s (each wiki or task target resolved once per build: it names the same note from
  any note; 2.35 s before), the stats and first health pages 0.05–0.07 ms, a hub's neighbourhood
  5.5 ms, depth 2 8.5 ms, the clustered overview of the whole vault 350–370 ms and of one area
  75–100 ms, an edit to a hub's title 5.5 ms, a new note 0.1 ms.

## Alternatives turned down

- **Computing counts on demand from `links_from` per note:** a million resolutions per stats
  panel, far over 100 ms at 100,000 notes.
- **A graph built lazily on first use:** saves about a second of opening a large vault, but every
  read then needs interior mutability in the index or a `&mut` session; turned down while the full
  rebuild is under the benchmark's 3 s bound. Revisit if opening slows.
- **Buckets per local day:** the viewer's zone can change, and a day's bucket would then be wrong
  with no way to tell. UTC days are what compaction already merges by. Finer buckets (per hour)
  break on half-hour zones and grow the file 24 times. The Agents page's 7-day counts (R-3.10.37)
  stay per local day, read from the records.
- **A separate stats store (SQLite):** a second store for numbers the index and a small JSON file
  already hold (E1).
- **Running the 100,000-note benchmark in the coverage run with a slack factor** (as R-3.2.28's
  10,000-note one does): minutes of gate time for a test whose bounds then mean little.

## Tried and abandoned

- Timing an edit right after resolving every link again measured 65 ms instead of 5.5 ms: freeing
  the old graph's million entries leaves the allocator work the next allocation-heavy call pays
  once (a second edit took 3.8 ms). The benchmark resolves every link last, so each bound times
  only its own work.

## Conventions taken during the build

- The bookmarks note's links are no edges and it is never an orphan (as R-3.3.99 keeps it out of
  backlinks); the starter notes (`AGENTS.md`, `Inbox.md`, the views) are notes like any other.
- An overview clusters by the folder one level under its filter's folder; notes directly in that
  folder stay notes, the most linked first, as far as the bound allows.
- A broken link to a file that is not a note (an attachment) is left out by the session, not the
  index, which knows only notes.
- Task events in a template's or a procedure's note count for nothing in the buckets; compaction's
  catch-up knows templates by the folder the last absorb ran under, and procedures not at all (the
  window is the records since the last stats request).
