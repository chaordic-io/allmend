---
title: Vault operations are pure functions over a NoteSet returning per-file span edits
date: 2026-11-25
kind: technical
decided-by: agent
people: []
area: [format]
spec: ["3.1"]
tests: [crates/vault-core/src/ops/tests.rs, crates/vault-core/src/lint/tests.rs]
superseded-by:
---

## Trigger

Phase 1 step 3 (docs/proposals/local-core.md §3.2: "`ops` … each returns span edits"; §3.3: "a hash
mismatch makes it re-read, re-apply the ops (not the span edits) and retry"). The app, CLI, MCP,
lint and the indexer all need the same operations, and `vault` must be able to re-run them against a
newer file.

## Decision

- Every operation in `vault-core::ops` (create, update, status, complete with recurrence, move,
  triage, promote, rename, ensure id, the indexer's instance generation and dedup) and `lint::fix`
  is a pure function: input a `NoteSet` (the parsed notes plus the inbox path, with projects and the
  vault's used ids derived from them), an injected `IdGen`, and `today` where dates are written;
  output an `OpOutcome` of `FileChange`s (span edits per existing note, content per new note) plus
  warnings. No IO, no clock, no randomness inside.
- Edits are against the exact text the `NoteSet` was parsed from, so `vault` checks the content hash,
  applies, and on a mismatch re-parses and calls the operation again (the proposal's retry).
- Link resolution (`NoteSet::resolve_wiki`, `resolve_link`) lives here once and is meant to be reused
  by `index` for backlinks (E2).

## Alternatives turned down

- **Operations that read and write files themselves:** would duplicate the CAS and history logic in
  every operation and make them untestable without a filesystem.
- **Returning whole new file contents:** simpler to apply, but loses the minimal-write guarantee that
  tests can check (edits are line-local) and makes merges and history diffs noisier.
- **One trait object per operation (command pattern):** an extra layer with no second use yet (E1);
  plain functions with typed inputs are enough for the CLI, MCP and the app.

## Conventions taken during the build

- Multi-file operations return changes in path order; a note that does not exist yet is a `Create`.
- Several insertions into one missing note are concatenated into one `Create`.
