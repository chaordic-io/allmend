---
title: 'Bulk undo plans each change against the run''s own texts; agents take back only their own changes, checked in the core'
date: 2026-12-01
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [history, agents]      # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.42, R-3.3.101, R-3.3.40, R-3.3.42, R-3.3.60, R-3.6.114, R-3.6.115, R-3.6.116, R-3.9.7]
tests:
  - crates/vault-core/src/session/tests/bulk_undo.rs (r_3_10_42_*)
  - crates/vault-mcp/tests/versions.rs (r_3_10_42_*)
  - crates/vault-cli/tests/cli.rs (r_3_3_101_undo_since_note_history_show_at_restore_and_deleted)
  - app/src/shell/changes/BulkUndo.test.tsx
  - app/src/shell/history/RecentlyDeleted.test.tsx
  - app/src/test/e2e/versionHistory.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building steps 3 to 5 of docs/proposals/version-history.md (accepted 2026-11-27, "All
recommended"): §Q-a 4 (a) "undo what's clean, leave the rest, and report it", a `--dry-run`
that reports without writing, and §Q-a 6 (a) "agents read history and versions, and undo or
restore only their own changes". The proposal left open how a dry run knows what a run would do
when several changes touch one file, where the agents' limit is enforced, and how the CLI names
fit the commands that exist by now.

## Decision

- **One engine, newest first.** `Session::undo_since` (an actor and/or a kind, `since`, `until`)
  and `Session::undo_changes` (ids) both run `undo_records`: the targets in history's order,
  newest first, each through the existing one-change undo (`Session::undo_change`, R-3.10.7),
  so every write is an ordinary change by the caller that `undoes` its target.
- **Plan first, against the run's own texts.** Before each undo, `plan` decides what it would do
  with the same checks `Vault::undo_with` makes (the file still at the after-version: the
  before-version; else the clean `undo3`, the check now shared as `clean_undo`), on a map of the
  files' texts that starts from the disk and, in a dry run, takes each planned result. So a dry
  run says what the run does even where three changes touch one file; a run writes only what the
  plan allows and reads the file again after each write. A property test pins dry run = run.
- **Skip reasons** are `moved_on`, `already_undone`, `unavailable` and `failed`. "Already undone"
  is computed over the `undoes` links (an undo stands unless it was undone in turn), with the
  run's own undos added as it goes, so undoing a change and its undo in one run gives the text
  before both. A file removed since a change that left it is `moved_on`: the existing one-change
  undo would write the clean merge of an empty file, bringing a note back as a fragment.
- **`until`.** A dry run returns the time it covered; the confirm passes it back, so a change an
  agent made after the user looked is never undone unseen.
- **Agents in the core.** `check_own` refuses (`invalid` with the refusals `notOwnChange` and
  `notOwnActor`, MCP `not_permitted`) any undo or restore by an `agent:` actor that would take back
  another actor's change: `undo_since` naming another actor or a kind, `undo_changes`, `undo`
  (`Session::may_undo`, also used by the CLI's `allmend undo <change> --as`), and
  `restore_version` when a change after the version (or the delete it brings back) is another's.
  Every route (MCP stdio, remote MCP, CLI `--as`) goes through it; people, the app and `cli` are
  not limited.
- **MCP tools:** `note_history`, `read_version` (text, rev, compare; no parse), `deleted_notes`,
  `restore_version` (needs `expected_rev` while the note exists, as `write_note`) and one `undo`
  tool for both ids and `since`. `restore_version` and `undo` carry `destructiveHint` (assumed in
  R-3.3.40). `unavailable` became an MCP code.
- **CLI names:** `allmend note history|show --at|restore|deleted`, and `allmend undo --since`
  beside `allmend undo <change>`, both taking `--as` (R-3.3.101).
- **Server logs:** a sync event stream's access re-check runs in its request's span, so its error
  log carries the request's trace id (found when a test took its twin's untraced log line).

## Alternatives turned down

- **A dry run by calling the real undo on a copy of the vault:** no copy of a native folder is
  cheap, and the server's store has no such copy.
- **A dry run that checks each change against the disk alone:** wrong as soon as two of the
  changes touch one file (the second's after-version is only there once the first is undone).
- **Skipping a change whose undo is also in the set:** gives the same text, but only when both are
  clean; the `undoes` chain gives "undo each newest first" exactly.
- **Enforcing "own changes only" in the MCP layer:** the CLI with `--as` and the remote MCP would
  each need it again; the core sees every route.
- **Separate MCP tools `undo_since` and `undo_changes`:** one `undo` keeps the tool list short;
  the arguments say which.
- **The proposal's `allmend history <note>`, `allmend show <note> --at`, `vault restore`:**
  `show <id>` is a task's and `history` already lists the change log with a `compact`
  subcommand; a note's commands sit under `note` (marked assumed in R-3.3.101).

## Conventions taken during the build

- `allmend undo --since` exits 4 when it left a change other than one undone already, 0 for a dry
  run; its `--actor` takes an actor or a kind and defaults to the `--as` agent.
- An agent's restore is allowed when every change since the version is its own (a delete it
  brings back included), not only the version's own author (R-3.10.42, assumed).
