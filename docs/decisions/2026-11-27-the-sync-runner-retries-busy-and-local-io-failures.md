---
title: The sync runner retries busy and local IO failures
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [sync]
spec: [R-3.4.26]
tests: [crates/vault-core/src/sync/tests.rs r_3_4_26_which_failures_are_retried, crates/vault-core/src/sync/tests.rs r_3_4_26_a_busy_round_is_retried_with_backoff]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 30: "Which failed rounds should the runner retry with backoff?" The runner retried only transient transport errors; after a busy round or a local IO error no round ran until the next edit or server event. The product owner answered "Take the recommendation" (2026-11-27, in the review report).

## Decision

`SyncError::is_retried` is the one list: a transport error that is transient (offline, 5xx, 429), busy, and a local storage IO error (in the vault or the sync state) are retried with the backoff from 1 s doubling to 60 s. Unauthorized, forbidden, protocol errors, other refusals (4xx), a corrupt sync state and other vault errors are not: the next round runs on the next edit or server event.

## Alternatives turned down

- Retry only transient transport errors (the old behaviour): a busy push on a quiet vault waited indefinitely.
- Retry every failure: retrying a refused token or a missing permission only repeats it, every minute.
