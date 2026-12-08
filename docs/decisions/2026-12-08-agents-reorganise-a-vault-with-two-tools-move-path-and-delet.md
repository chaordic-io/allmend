---
title: 'Agents reorganise a vault with two tools, move_path and delete_path'
date: 2026-12-08
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [agents, ux]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.3.40, R-3.3.124, R-3.3.125, R-3.3.126, R-3.10.17]
tests: [crates/vault-core/src/session/tests/reorganise.rs, crates/vault-mcp/tests/reorganise.rs, crates/vault-cli/tests/cli.rs, crates/allmend-server/tests/db/cases/mcp_http.rs]  # r_3_3_124_*, r_3_3_125_*, r_3_3_126_*
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Asked "does the MCP support reorganising notes, moving them, creating new folders, consolidating
etc?", the product owner answered on 2026-12-08: "We should support this, likewise, drag and drop
reorg in the notes tree. We should keep a minimal surface though, so if move, rename, delete are
enough, we should collapse it into a minimum set of tools". The core already had every operation
(the notes tree's rename, move and delete of notes, files and folders, with link rewriting,
project keys, history and undo; R-3.10.16, R-3.10.17, R-3.10.25), but MCP offered none of them
and the CLI had no folder commands. The design below is the recommendation the owner's request
was answered with; its open points are assumptions (docs/proposals/reorganising-notes.md §Q).

## Decision

Two MCP tools cover notes, other files and folders alike (SPEC R-3.3.124, R-3.3.125):

- `move_path { from, to, expected_rev? }`: renaming is a move. `to` is the full new path; it runs
  the notes tree's rename of a note, a file or a folder, so links are rewritten and project keys
  kept, and it makes the folders `to` needs, so no folder tool is needed. A taken `to` is
  `conflict`, never overwritten; `to` is checked, never made portable behind the agent's back.
- `delete_path { path, recursive?, redirect_to?, expected_rev? }`: deletes through history. A
  folder that holds anything needs `recursive`. `redirect_to` is how notes are merged: the agent
  moves what it keeps into one note with the tools it has, then deletes the other with
  `redirect_to`, which points every link to it at the kept note first and checks that every link
  still resolves (else nothing changes).

Both are write tools marked `destructiveHint`, refused for read-only callers, recorded as the agent
with its client and model, and reach `allmend-server` vaults only through the caller's role.
Agents without MCP get the least new CLI surface (R-3.3.126): `note delete --redirect`, `folder
move` and `folder delete [--recursive]`. The agent guide's "Working safely" (version 26) says how
to reorganise and merge.

## Alternatives turned down

- **One tool per operation** (`rename_note`, `move_note`, `delete_note`, `rename_folder`,
  `move_file`, `create_folder`, …, as the app's ops are split): eight or more tools for what two
  do; the owner asked for the minimum set, and every tool costs agents context in `tools/list`.
- **Separate rename and move tools**: a rename is a move within the folder; a full target path
  says both at once.
- **A `merge_notes` tool** that concatenates notes: the agent decides what to keep and how to
  word it far better with `edit_note`/`append_to_note`/`move_task`; what only the vault can do
  safely is pointing the links at the kept note, which `delete_path`'s `redirect_to` does.
- **A `create_folder` tool**: an empty folder doesn't sync (sync stores files), `move_path` makes
  the folders a target needs, and `write_note` to a new path makes its folder.
- **Deleting a non-empty folder without `recursive`**: one call could delete a whole tree by a
  mistyped path; history makes it undoable, but asking for the intent costs nothing.
- **Making `to` portable (as the tree's typed names are)**: an agent gives a full path and reads
  it back; a silently changed path would surprise it. An unportable path is refused instead.

## Conventions taken during the build

- `expected_rev` on a file or folder is `invalid_input` (MCP gives no file a rev).
- The results list `changes` as `{path, change, rev}`, as the other write tools do, read back
  from history so each change names its file.
- The kept note gets its file name in rewritten wiki links, or its path when another note shares
  the name.

## The review's two questions (recommended answers taken, assumed 2026-12-08, not confirmed)

The review loop asked two questions the spec did not settle; under the owner's standing mandate
the recommended answer was taken for each and marked as an assumption in the spec.

- **A failed `delete_path` changes nothing** (review question vault-core-session, "a recursive
  delete_path that fails part-way keeps what it deleted"; SPEC R-3.3.125, R-3.10.17). A recursive
  folder delete deleted file after file and stopped at the first failure (a file changed
  meanwhile, a storage error), leaving the files before it deleted and dropping their change ids.
  It now undoes what it deleted, newest first, as `move_path` does through `rename_folder`. The
  undo lives in `delete_folder` itself, not only in `delete_path`, so the notes tree's Delete
  gets it too: R-3.10.17 said nothing about a partial failure, and a delete that leaves some
  files gone and reports no change to undo them by is never what a user wants. `redirect_to`'s
  link rewrites were already undone with the delete (`delete_redirecting` runs both under
  `undo_on_error`); a test now injects a conflict into that delete. A change that can't be undone
  (its file moved on meanwhile) stays applied, in history. Empty folders have no history
  (R-3.10.17) and are removed only after every file is deleted, so a failed file delete never
  reaches them; a failure removing them undoes the file deletes too, though an empty folder
  already removed stays removed. Turned down: keeping the partial delete and returning the change ids with the error
  (agents would have to clean up after a failure the vault can clean up itself); the undo only
  in `delete_path` (the tree's Delete would keep the partial failure).
- **The views and attachments folders are not moved or deleted** (review question
  vault-core-session, "move_path and delete_path accept the configured views and attachments
  folders"; SPEC R-3.3.124, R-3.3.125, R-3.3.126). The notes tree never shows them, and
  R-3.10.22/R-3.3.58 already refuse them as projects; moving `views` would empty the sidebar's
  views and moving `attachments` (the `attachments` key in `config.toml`) would split new files
  from old ones. `move_path` and `delete_path` refuse the folder itself, and, conservatively, a
  folder that holds either (a parent of a nested configured folder), with `invalid_input` naming
  the folder; the CLI's `folder move`/`folder delete` exit 1 as for other invalid input. Notes
  and files inside them move and delete as any others. The views folder is not a `config.toml`
  key (it is `views`, the index's `views_dir`), so its message says "the views folder"; the
  attachments one names the `attachments` key. Turned down: allowing it (one call could delete
  every attachment, or detach every saved view); refusing only the folder itself (a parent's
  move takes the folder with it just the same). Whether a move *onto* the views path should be
  refused (a folder moved to `views` makes its notes views) is left open; not asked.
