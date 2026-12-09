---
title: Lean reads for large vaults: an unreviewed count, a suggestion limit, kept agents, heading words, a refresh that normalises only new names
date: 2026-12-09
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.23, R-3.10.5, R-3.2.24, R-3.3.88, R-3.12.3, R-3.6.154]
tests:
  - crates/vault-core/src/session/tests.rs (history_unreviewed_filter_and_paging_by_limit)
  - crates/vault-core/src/session/tests/links.rs (r_3_2_24_a_limit_keeps_the_first_suggestions_across_kinds; scale_r_3_2_24_suggestions_per_key_on_a_large_vault, make scale)
  - crates/vault-core/src/session/tests/agents.rs (scale_r_3_6_154_history_page_and_agents_on_fifty_thousand_changes, make scale)
  - crates/vault-core/src/index/suggest.rs (headings_are_found_as_splitting_each_heading_would_find_them)
  - crates/vault-core/src/history/tests.rs (r_3_3_88_the_agents_kept_equal_a_pass_over_the_records)
  - crates/vault-wasm/src/tests.rs (r_3_12_3_the_refresh_plans_as_normalising_every_name_would, r_3_12_3_unchanged_files_are_not_read_and_removed_ones_go)
  - crates/vault-wasm/js/test/wasm.test.ts (historyUnreviewedCount, suggest's limit)
  - app/src-tauri/tests/core_bridge.rs (scopes_read_one_vault_or_merge_all)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-09, on lag with several large vaults open (see
docs/decisions/2026-12-09-the-folder-scan-runs-at-the-interval-only-where-the-watcher-.md).
Measured: after every change the sidebar asked each open vault for a page of 500 history entries
only to count the unreviewed ones (25 ms per vault on a log of 50,000 changes, 24 ms even when
nothing changed: the page copies the whole log and reads versions for overwrite flags), and the
Agents listing passed over the whole log each time (6 ms per vault). `[[` suggestions took
124–132 ms a key even with one vault; of that, about 100 ms is the editor's own wait before it
asks (CodeMirror's `activateOnTypingDelay`, 100 ms by default), and the core's `suggest` about
3–4 ms natively, most of it working out an insert for each of the ~1,600 notes a first letter
matches, and splitting every heading of the vault again on every key. The web build's refresh
every 3 seconds made every listed file's name a vault path again (Unicode normalisation), the
largest part of its WASM time at rest.

## Decision

- **`history_unreviewed_count(scope)`** (Tauri `core_history_unreviewed_count`, WASM
  `historyUnreviewedCount()`): how many changes are unreviewed, a count over each vault's log
  (`History::count`, no record copied, no version read), summed over the scope.
  `Session::reviewed` is the one place that says whether a change is reviewed, for the count and
  the feed's entries alike. The sidebar counts every unreviewed change, not those among the newest
  500; until review mode exists both are 0.
- **The Agents listing's newest change per agent is kept as the log is read** (`LogState::agents`,
  rebuilt with the rest of the state when the log is rewritten), not found by a pass per listing.
- **`suggest` takes an optional `limit`** (Tauri `limit`, WASM 4th argument;
  `Session::suggest_at_most`): the whole answer's first that many hits, notes then headings then
  tasks; nothing past it is worked out. Without it the answer is as before.
- **Headings have their own word table** in the index (`Derived::heading_terms`), searched as the
  notes' words are, instead of splitting every heading on every key; same hits, same order.
- **The web refresh plans from what the walks before saw** (`MirrorFs::plan_refresh`): a file
  listed at the same name, size and time as before is passed over without making its name a vault
  path again; the files gone are found without copying every path the mirror holds.

## Alternatives turned down

- **Caching the history page:** the page's overwrite flags and undoable states change with every
  write, and the sidebar needs only a number.
- **Capping the count at the newest 500:** a cap that only existed because a page was asked for.
- **A prefix tree for titles:** the index's word table already finds the matches in well under a
  millisecond; the time was per hit, after the match.
- **Ranking fewer notes** (cutting before the ranking): would change which notes come first.
- **Making the web refresh rarer:** the owner's agents write files directly; a cheaper refresh
  keeps the same delay. Its remaining cost is the browser's own `getFile()` per file for the size
  and time (the File System Access API has no cheaper stat), in the JavaScript walk.

## Conventions taken during the build

- The suggestion limit counts hits after those left out (a note no link can name, a heading with
  `#`), so a limit of n gives n hits when there are as many.
