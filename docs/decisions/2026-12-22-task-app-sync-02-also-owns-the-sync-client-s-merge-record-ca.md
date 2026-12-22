---
title: 'Task app-sync/02 also owns the sync client''s merge record call sites'
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                 # one or two of the spec's areas, e.g. invoicing
spec: [R-3.4.24]             # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md#a5 # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Assumption app-sync#a5 (blocking): task app-sync/02 must add the callouts' local text to the sync
merge's history record (MergeNote, R-3.4.24), but the two struct literals that build it,
crates/vault-core/src/sync/client.rs (SyncClient::merge) and crates/vault-core/src/vault/tests.rs
(losing_due), were outside the task's owns. The builder asked rather than step outside them.

## Decision

Option (a): the task also owns those two files. client.rs builds the note with `MergeNote::of(&merged)`,
the test literal gets `..MergeNote::default()`. A scope correction in the task plan; no product
behaviour changes beyond what R-3.4.24 and the proposal already say.

## Alternatives turned down

- (b) Build without the record for now: text callouts would keep "Edit the note to choose" and a
  follow-up task would do the wiring; more work for the same end, and a worse result meanwhile.
- (c) Mark the local stretch in the file: changes the vault format (R-3.4.13), turned down in the
  proposal §4.6, and would need the owner.
