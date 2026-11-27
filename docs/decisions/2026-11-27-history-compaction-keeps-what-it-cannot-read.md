---
title: History compaction keeps what it cannot read
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]
area: [history]
spec: [R-3.3.9, R-3.3.12]
tests: [crates/vault-core/src/history/tests.rs r_3_3_12_compaction_keeps_unreadable_lines_and_unknown_fields, crates/vault-core/src/history/tests.rs r_3_3_12_unknown_fields_end_a_run, crates/vault-cli/tests/cli.rs r_3_3_12_history_compact]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 29: "Should compaction keep history lines it cannot read (records written by a newer app version)?" `History::compact` rewrote `log.jsonl` from the parsed records only, so lines it could not read and fields `ChangeRecord` does not know were deleted for good; the CLI and the desktop app can share a folder at different versions. The product owner answered "Take the recommendation" (2026-11-27, in the review report).

## Decision

Compaction keeps every line it cannot read verbatim, in its place in the log, and keeps the blobs such a line names as `before` or `after` (when it is JSON). `ChangeRecord` keeps unknown fields in a flattened `extra` map and writes them back; a record that has any is kept as it is and ends its file's run, so it is never merged into another. The compaction report counts the unreadable lines kept.

## Alternatives turned down

- Dropping unreadable lines and unknown fields (the old behaviour): an older client destroys a newer client's history.
- Refusing to compact while the log has unreadable lines: one damaged line would stop retention for good.
- Appending unreadable lines at the end: it breaks the log order that is the write order (R-3.3.9).
