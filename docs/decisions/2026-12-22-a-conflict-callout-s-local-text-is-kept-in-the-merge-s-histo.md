---
title: 'A conflict callout''s local text is kept in the merge''s history record, and resolve_conflict names a callout by its lines'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync, ux]             # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.24, R-3.6.24]   # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/session/tests/conflicts.rs, crates/vault-core/tests/sync/main.rs, crates/vault-core/tests/syncclient/e2e.rs] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/02            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Task app-sync/02 (docs/proposals/app-sync.md §3.5, §4.6, §Q10 (a), answered by the product owner
on 2026-12-19): the core gets `Session::conflicts` and `Op::ResolveConflict` for R-3.6.24's
conflict cards. "Keep theirs" must know which local text a callout stands against, which the file
does not mark; the proposal's convention is to keep it in history, with no format change.

## Decision

- The sync merge's history record (R-3.4.24) gains `conflicts`, a field of the record beside
  `merge`: each conflict callout the merge wrote, as the merge reports it (`ConflictInfo`: kind,
  line in the merged text, the local text left in place, the remote text quoted, and whether the
  merge put a blank line after it to end the quote). `Vault::write_merge` takes it beside the
  `MergeNote` for the sync client and for Restore's merge (R-3.10.32). Compaction keeps a record
  with conflicts as it is and ends the file's run there (R-3.3.12), so each entry stays with the
  merge that wrote it and the newest record with a callout's quote is the one that tells its
  local text.
- `MergeNote` keeps fields it does not know (a flattened `extra`), and a record whose note has
  any is never compacted, so a later field inside `merge` survives too.
- Finding and resolving callouts is pure logic in `vault-core`'s `merge::callout` (no IO): it
  reads the callouts back out of the text (`> [!conflict]` in any letter case, as lint does; the
  quote is the lines after it that start with the header's indent and `>`), and plans a choice as
  edits of only the callout's lines and the local text it replaces. The session matches a callout
  to the newest record whose entry has the same quote, reads who and when from history and the
  header, and writes one compare-and-swap write.
- A callout is named by an `id` made from a hash of its lines (12 hex digits) and its place among
  callouts with the same lines, not by its line number: it stays the same when lines above it
  change, and a stale id is `notFound`, never another callout.
- Keep theirs of a text callout needs the recorded local text to be exactly right before the
  callout (a local text that ended the note without a terminator counts with the LF the merge
  added). A title callout knows its task line, a frontmatter callout its keys (the quote must read
  as exactly those YAML entries), so those need no record.
- Conflict copies of files that are not notes are recognised by name (`<stem> (conflict
  YYYY-MM-DD[ N]).<ext>` beside `<stem>.<ext>`), as `conflict_copy_path` makes them.

## Alternatives turned down

- Mark the local stretch in the file (an end marker or a line count in the header): always
  resolvable, but a format change every reader of callouts would have to follow, and noise for
  people and agents reading the note (proposal §4.6; §Q10 (b) not chosen).
- Only Keep mine and Keep both: weaker than R-3.6.24 promises (§4.6).
- `conflicts` inside `merge` (built first, then moved during the review of 2026-12-22): versions
  up to this one read `merge` without keeping unknown fields inside it, so an older CLI or app on
  the same folder would drop the entries when it rewrites the log (compaction), against R-3.3.12
  and decision 2026-11-27-history-compaction-keeps-what-it-cannot-read. A field of the record is
  kept by them in its unknown fields, and they never compact such a record.
- Concatenating the entries of a day's records in compaction (built first): the oldest entry
  with a quote then came first, so a compacted record told the older local text.
- Name a callout by its line (the proposal's sketch `{path, line, keep}`): any edit above it
  between listing and choosing would point at another line, or another callout.
- Record a binary conflict copy in the merge's record too: the name already says what it is a
  copy of; a copy whose stem was shortened to fit the 255-byte limit is not recognised (rare).

## Conventions taken during the build

- Keep both of a title callout writes the remote title as a description line under the task, not
  the quoted task line (which would be a subtask with the same `@id`); assumed, reported.
- Without a record, the local side's who and when are the note's last change, and its text the
  lines right above the callout up to a blank line; the remote side's time falls back to the
  record's, then the local side's, when the header has none.
- Keep mine and Keep theirs remove the blank line the merge put after a callout to end its quote
  when its record says the merge added it (`separated`), so a paragraph or a tight list is not
  split; without a record it stays (a blank line the note already had looks the same); assumed
  2026-12-22 (review question vault-core-merge#7), not confirmed. Built before that: it always
  stayed.
- A callout inside a fenced code block is a conflict only when a merge record names it (a clash on
  a line of code); otherwise it is an example of the format and is not listed (review finding
  vault-core-merge#2).
- Keep theirs of a title callout replaces the line above only when it is the quoted task (the same
  `@id`; without ids, the record's task line), so a subtask typed under the task is never
  overwritten (review finding vault-core-merge#1).
- A callout's times are written and read in the vault's zone (`timezone`, UTC when it is not a
  known zone), by every merge, the sync tools' Merge included.
- Callouts written by an edit merged in the app (R-3.10.6) or a replay get no record yet: Keep
  theirs is off for their text callouts; assumed, reported.
