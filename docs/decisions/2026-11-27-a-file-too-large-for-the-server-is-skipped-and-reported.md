---
title: A file too large for the server is skipped and reported
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [sync]
spec: [R-3.4.22, R-3.9.2]
tests: [crates/vault-core/src/sync/tests.rs r_3_4_22_a_file_too_large_for_the_server_is_skipped_and_the_rest_syncs]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 44: "What should happen to a local file larger than the server's 32 MiB blob limit?" The 413 failed the round, it was not retried, and every later round failed on the same file, so one large video stopped every other edit on that device from syncing. The product owner answered: skip and report the too-large file, push everything else (the recommendation, 2026-11-27).

## Decision

When the server refuses a blob upload with 413, the client remembers that content (in memory, per client) and leaves every put of it out of this and later pushes, listing the file in the round's `skipped` and `too_large`; the rest is pushed in the same round. The file keeps its base, so it is never pushed as a delete, and other devices keep the version they have.

## Alternatives turned down

- Failing the whole round on every attempt (the old behaviour).
- Asking the server for its limit at connect time and leaving such files out up front: one more endpoint and a limit to keep in step, for a case the 413 already answers.

## Conventions taken during the build

- The refused contents are remembered per client in memory: a new process (each `vault sync`) uploads such a file once more before leaving it out (agent, 2026-11-27).
- The CLI and app show `too_large` (the CLI's JSON already lists `skipped`); the text wording belongs to the CLI and app.
