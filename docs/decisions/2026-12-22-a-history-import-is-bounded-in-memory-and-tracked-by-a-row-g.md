---
title: A history import is bounded in memory and tracked by a row GC purges after it stops; the web export is a browser download
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [server, sync/app]     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.24, R-3.8.23, R-3.6.175] # the docs/SPEC.md section(s)
tests: [crates/allmend-server/tests/db/cases/vault_move.rs, crates/allmend-server/src/moving/tests.rs, app/src/shell/settings/ServerPanel.test.tsx, app/src/core/webServer.test.ts] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The review loop of 2026-12-22 on the vault move (decision
2026-12-22-a-vault-moves-between-servers-as-a-json-lines-history-archiv): an import held every
change of an unbounded body in memory, so one signed-in account could exhaust a shared server's
memory; an import stopped part-way (a restart, a dropped request) left its store vault for good,
as GC lists vaults only from the account database; imported changes were not held to a push's
1 to 1,000 ops; and the web app read the whole archive into the page before saving it.

## Decision

- **What an import holds is bounded while it reads** (crates/allmend-server/src/moving.rs): a
  change line past the header's `head` and one with more than 1,000 ops (`sync::MAX_OPS`, shared
  with pushes) are refused at their line (`invalid_archive`); the change lines read are counted
  against `[sync] max_import_history_bytes` (128 MiB by default) and refused beyond it with 413
  `payload_too_large`; one process runs `IMPORTS_AT_ONCE` (2) imports at a time, the others
  waiting before their body is read. The plan, a replay of the whole history, runs on a blocking
  thread.
- **An import row stands for its store vault** (migration 0008, table `imports`): written before
  the store vault is made, touched at most once a minute while the import makes progress, and
  deleted just before the account record is written. GC purges the store vault of a row untouched
  for an hour (`moving::purge_stopped_imports`), taking the row first, so an import that comes
  back to life finds it gone and stops (`Abandoned`); a vault with an account record is never
  purged. The HTTP handler runs the import in a task of its own, so a dropped request ends the
  body with an error and the import cleans up as any refusal does.
- **Snapshots of an import and of a push share one function** (`sync::snapshot_if_due`).
- **`allmend-server export` bounds the archive at the head whose files it wrote**, so the two
  describe one state on a running server.
- **The web app's export is a browser download**: `exportVault` asks `GET /vaults/{id}` (so a
  vault gone or a session ended is said in the page) and returns `/vaults/{id}/export`, which an
  `<a download>` hands to the browser; the page never holds the archive.
- `GET /server/accounts` answers an agent token with the 404 anyone else gets (R-3.8.23), not
  `user_token_required`; `users (created_at, id)` is indexed for the operator lookup on every
  `GET /me`.

## Alternatives turned down

- Spilling the parsed changes to a temporary file and streaming them back for the plan and the
  commits: bounded by disk instead of memory, but a second store of the archive to manage and
  clean up, for vaults far beyond what the limit lets through; the limit can be raised.
- A drop guard that spawns the purge: never runs when the process stops, which is the case that
  leaks most.
- Keeping the Blob export and wrapping its read: the page would still hold archives that can be
  several GB.

## Conventions taken during the build

- The hour and the minute (`IMPORT_STALE_SECS`, `IMPORT_TOUCH_SECS`), the 128 MiB default and two
  imports at once are constants or defaults that can change.
- The refused import's list names the first five files (`NAMED_FILES`) and counts the rest, in the
  locale's list form (`Intl.ListFormat`).
