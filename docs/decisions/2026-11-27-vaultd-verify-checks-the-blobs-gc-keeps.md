---
title: vaultd verify checks the blobs GC keeps
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [server]
spec: [R-3.9.11, R-3.9.9]
tests: [crates/vaultd/tests/db/cases/sync.rs gc_keeps_what_history_needs, crates/vaultd/tests/db/cases/sync.rs snapshots_and_verify, crates/vaultd/tests/db/cases/process.rs verify_reports_damage]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 39: "R-3.9.11 against R-3.9.9: `vaultd verify` reports every blob GC was allowed to purge as a problem" (verify read every blob the whole log ever referred to, so a vault GC had cleaned looked damaged and verify exited 1). The product owner answered "Take the recommendation" (2026-11-27, in the review report).

## Decision

`verify` checks the blobs GC keeps: `VaultStore::gc_reachable(now - retention)` with the configured `[gc] retention_days`, which is the head's files plus every blob put by a change inside the window. It still reads the whole log for gaps and replays it (the manifest at the head). R-3.9.11 is reworded to match.

## Alternatives turned down

- Checking every blob the log ever referred to (the old behaviour): false problems once GC has run.
- Checking everything but reporting missing blobs outside the window as information: a longer report for no gain, and the exit code would hide nothing more.
