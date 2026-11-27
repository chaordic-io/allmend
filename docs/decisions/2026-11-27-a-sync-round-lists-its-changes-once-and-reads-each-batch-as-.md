---
title: A sync round lists its changes once and reads each batch as it uploads
date: 2026-11-27
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.25]             # the docs/SPEC.md section(s)
tests: [crates/vault-core/src/sync/tests.rs r_3_4_25_a_round_of_several_batches_reads_and_asks_about_each_file_once_more, crates/vault-core/src/sync/tests.rs r_3_4_22_a_too_large_file_that_keeps_changing_ends_the_round_as_busy]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review finding vault-core-sync#1: once committed batches stopped using up attempts (decision 2026-11-27-committed-push-batches-do-not-use-up-sync-attempts), each of the N/1000 batches of a first sync listed the local changes again, read every file not pushed yet into memory, and asked the server about all their blobs: quadratic reads and queries, and every changed file held in memory on each pass.

## Decision

A round lists the local changes once (hashes only, no contents) and pushes them batch by batch from that list. Each batch's put contents are read when it uploads, checked against the listed hash (a file changed since is left out of the batch and found by the next listing), and the server is asked only about that batch's blobs. The round lists again after a conflict, a missing-blobs answer, a 422 refusal, a too-large refusal that leaves nothing else waiting, a pull after a commit that brought another device's change, and after the last batch. `SyncClient::local_changes` still returns the contents, for its callers.

## Alternatives turned down

- Listing once with contents (the whole changed set held for the round): one read per file, but a first sync of a large vault holds all of it in memory, which a phone cannot.
- Listing per batch with only hashes: bounded memory but still quadratic reads.
