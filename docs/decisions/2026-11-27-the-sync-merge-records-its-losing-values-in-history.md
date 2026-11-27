---
title: The sync merge records its losing values in history
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [sync, history]
spec: [R-3.3.9, R-3.3.12, R-3.4.24, R-3.4.6, R-3.4.12]
tests: [crates/vault-core/src/sync/tests.rs r_3_4_6_a_merge_records_the_losing_values_in_history, crates/vault-core/src/history/tests.rs r_3_3_12_merged_records_keep_every_merge_note, crates/vault-core/src/history/tests.rs r_3_3_12_a_run_back_to_its_start_keeps_its_merge_notes]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 31: "E13: the sync client throws away the merge's losing field values and dropped recurrence duplicates, which 04-sync says are recorded in history". The product owner answered "Take the recommendation" (2026-11-27): after question 29 (decision 2026-11-27-history-compaction-keeps-what-it-cannot-read), add an optional merge field to the merge's history record.

## Decision

The history record of a sync merge's write (`Vault::write_merge`) carries an optional `merge` object: `resolutions` (task, field, winner side, rule, kept and lost value as written) and `dropped_duplicates` (prev, kept id, dropped id, the dropped text), each left out when empty, and the whole field left out when the merge decided nothing. When this side won everything, so the merged text is the file as it is, a record with the same before and after carries the note, so the losing values are never lost. Compaction merges the notes of the records it merges.

## Alternatives turned down

- Keeping them only in the sync report (the old behaviour): the report is gone after the round.
- One extra history record per losing value: more records in the feed for one merge, and a new kind of record older readers cannot read.

## Conventions taken during the build

- A merge whose result is the local file still gets a record (before = after) so the losing values are kept; it shows in the changes feed as a modification by this device. This is user-visible and is marked assumed in R-3.4.24 (agent, 2026-11-27, not confirmed).
- Amendment (review question, answered "as recommended." (product owner, 2026-11-27)): a day's run of changes that compaction would drop because it ends where it started (for example an edit, a merge this side won, and the edit undone) is kept as one record with the same before and after when any of its changes carry merge notes, so the losing values are never lost; without notes it is still dropped (R-3.3.12, `compact_once` in crates/vault-core/src/history/compact.rs).
