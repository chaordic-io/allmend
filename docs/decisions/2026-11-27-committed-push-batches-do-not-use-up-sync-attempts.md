---
title: Committed push batches do not use up sync attempts
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [sync]
spec: [R-3.4.25]
tests: [crates/vault-core/src/sync/tests.rs r_3_4_25_a_first_sync_of_more_than_five_thousand_files_finishes, crates/vault-core/src/sync/tests.rs r_3_4_25_pushes_that_always_conflict_end_as_busy]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 19: "Should committed pushes count toward the 5 attempts? A first sync of more than 5000 files ends in a busy error" (`round()` capped each push at 1000 ops and every `Committed` outcome used up one of its 5 attempts, so `vault sync` of a 10,000-note vault failed with "`push` kept changing during sync; try again" though nothing conflicted). The product owner answered "Take the recommendation" (2026-11-27, in the review report).

## Decision

Conflicts, missing blobs and 422 `invalid_path` refusals use up the round's 5 attempts. A committed push that left more ops waiting (it was cut at 1000 ops or at the 1 MiB body) does not, so one round pushes a vault of any size. A committed push that carried every pending op and still leaves changes (a file edited during the round) does count, so a file a program keeps rewriting cannot keep a round going for ever. Leaving out a file the server refused as too large does not count either (decision 2026-11-27-a-file-too-large-for-the-server-is-skipped-and-reported).

## Alternatives turned down

- Every push counts (the old behaviour): a large first sync fails as busy with a misleading message.
- Committed batches count, but running out after progress ends the round as successful with the rest pending: the status would say synced while files wait.

## Conventions taken during the build

- "Committed batches do not count" is read as "a batch with more behind it"; a push of everything that still leaves changes counts, so the round always ends (agent, 2026-11-27).
- A file refused as too large leaves the push without using up an attempt the first time it is refused in a round; refused again in the same round under new content (it changed since, as an export still being written does), it is a file edited during the round and uses one up, so such a file ends the round as busy instead of keeping it going (agent, 2026-11-27, review finding vault-core-sync#2).
