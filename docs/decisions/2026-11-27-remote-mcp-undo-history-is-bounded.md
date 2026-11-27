---
title: Remote MCP keeps 32 MiB of undo history per vault and answers "undo unavailable" past it
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [server]               # one or two of the spec's areas, e.g. invoicing
spec: ["3.13"]               # the docs/SPEC.md section(s)
tests: ["crates/vaultd/src/mcp/fs.rs: history_blobs_stay_under_their_bound_and_other_local_files_are_kept", "crates/vault-core/src/session/error.rs: r_3_13_2_undo_without_its_history_content_is_unavailable"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 24 (vaultd): "Remote MCP drops the oldest undo history past 32 MiB per vault
mirror." The bound `HISTORY_BLOB_BYTES` evicts the oldest before and after versions behind undo
and conflict records, so an undo of an older agent change found its version missing; how far back
remote-MCP changes can be undone is visible to users and nothing settled it. The product owner
answered on 2026-11-27: keep the 32 MiB bound and answer "undo unavailable" past it; record it in
the spec.

## Decision

A vault's in-memory copy on the server keeps at most 32 MiB of history versions (oldest dropped
first). Undoing a change whose versions were dropped is refused with the session error code
`unavailable` (undo unavailable), an expected outcome: never `internal`, never an error log. The
history also goes when the vault's copy closes with its last session (R-3.13.6). R-3.13.2.

## Alternatives turned down

- Bound by age or count (the last N changes, the last day): a count does not bound memory, and a
  busy agent could still exhaust it.
- Persist remote-MCP history blobs to the vault store so undo never loses them: more stored data
  and a second write per change, for undo far back in an agent's session.

## Conventions taken during the build

- The refusal uses vault-core's existing `unavailable` code. The mapping of
  `VaultError::MissingBlob` to it lives in `crates/vault-core/src/session/error.rs`.
