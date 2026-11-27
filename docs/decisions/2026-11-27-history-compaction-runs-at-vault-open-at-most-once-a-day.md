---
title: History compaction runs at vault open at most once a day
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [history, cli]
spec: [R-3.3.12, R-3.3.60]
tests: [crates/vault-core/src/history/tests.rs r_3_3_12_compaction_runs_at_most_once_a_day_and_only_when_due, crates/vault-core/src/vault/tests.rs r_3_3_12_opening_a_vault_compacts_old_history, crates/vault-cli/tests/cli.rs r_3_3_12_history_compact]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 42: "Nothing ever runs History::compact; when should retention run?" History, blobs included, grew without limit on every device. The product owner answered "Take the recommendation" (2026-11-27, in the review report).

## Decision

`Vault::open` calls `History::compact_if_due` with the default retention (30 days): it looks at most once a day (the time it last looked is written to `.vault/local/history/compacted`, also when there was nothing to do, so opening reads the whole log at most once a day for it; a time in the future or an unreadable file counts as due) and compacts when the oldest record is older than the retention period. A failure leaves history as it was (the log is rewritten atomically) and never stops the vault opening; the next open tries again. `vault history compact` runs compaction at once and prints the records before and after, the blobs removed and the unreadable lines kept (`--json` for the numbers).

## Alternatives turned down

- Leaving compaction to a command only (the old state, minus the command): history grows on every device nobody maintains.
- A periodic background task in the app or daemon: one more moving part per platform, and the CLI and the web client would still need their own.
