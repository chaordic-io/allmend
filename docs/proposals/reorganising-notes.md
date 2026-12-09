---
title: Reorganising notes through MCP and the CLI
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-08
area: [agents, ux]
decisions: [2026-12-08-agents-reorganise-a-vault-with-two-tools-move-path-and-delet.md]
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

Asked "does the MCP support reorganising notes, moving them, creating new folders, consolidating
etc?": "We should support this, likewise, drag and drop reorg in the notes tree. We should keep a
minimal surface though, so if move, rename, delete are enough, we should collapse it into a
minimum set of tools" (product owner, 2026-12-08)

## Summary

- Two MCP tools for notes, other files and folders alike: `move_path` (rename = move to a full
  path) and `delete_path` (with `recursive` for a folder that holds anything, and `redirect_to`
  for merging notes).
- Both run the notes tree's existing ops in `vault-core` (link rewriting, project keys, history,
  undo); the only new core logic is pointing a deleted note's links at another note, checked.
- No folder tool: `move_path` makes the folders its target needs; `write_note` already makes the
  folder of a new note.
- CLI parity for agents without MCP: `allmend note delete --redirect`, `allmend folder move`,
  `allmend folder delete [--recursive]`.
- The agent guide's "Working safely" (version 26) says how to reorganise and merge.
- Drag and drop in the notes tree is the app's part of the same request, built separately
  (SPEC 3.6).

## Assumptions

The seven answers in §Q were taken as recommended and confirmed by the owner on 2026-12-09 ("I think your decisions are fine").

## Purpose fit

Agents keeping a person's notes tidy is part of the product's promise (agents use the vault
through MCP or the files, SPEC section 0); without a move or delete, an agent could only rewrite
files and leave links broken.

## 1. Current state

- The core had every operation: `rename_note`, `move_note`, `rename_folder`, `delete_note`,
  `delete_folder`, `rename_file`, `move_file`, `delete_file`
  (`crates/vault-core/src/session/files.rs`, `file_ops.rs`; SPEC R-3.10.16, R-3.10.17,
  R-3.10.25), used by the app's tree through `applyOps`.
- The CLI had `note rename|move|delete` and `file rename|move|delete` (R-3.3.85, R-3.3.86) and
  `folder new`, no folder move or delete.
- MCP had no move, rename or delete of notes, files or folders.

## 2. Requirements and sources

- Minimal surface (the request). Never lose an edit; every write has an actor; links follow a move
  (CLAUDE.md, R-3.1.49, R-3.1.59).

## 3. Design

See SPEC R-3.3.124 to R-3.3.126. `Session::item_at`, `move_item` and `delete_item`
(`crates/vault-core/src/session/reorganise.rs`) dispatch to the existing ops;
`ops::redirect_note_links` (`crates/vault-core/src/ops/rename.rs`) points links at the kept note.

## 4. Options considered

In the decision: one tool per op, separate rename and move, a `merge_notes` tool, a
`create_folder` tool, deleting non-empty folders without `recursive`, making `to` portable.

## 5. Tests and verification

- Core: `crates/vault-core/src/session/tests/reorganise.rs` (12 tests, one a property test that a
  redirected delete never loses a link and undo restores every note byte for byte).
- MCP: `crates/vault-mcp/tests/reorganise.rs` (7 tests); `mcp.rs` destructive hints.
- CLI: `crates/vault-cli/tests/cli.rs` `r_3_3_126_*`; `cli.rs` unit test for `--as` and the guide.
- Server: `crates/allmend-server/tests/db/cases/mcp_http.rs` (every tool, viewer refused,
  never another vault).

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | Core: `item_at`, `move_item`, `delete_item`, `redirect_note_links`, tests | 2 h |
| 2 | MCP: `move_path`, `delete_path`, schemas, descriptions, tests | 1 h |
| 3 | CLI: `note delete --redirect`, `folder move`, `folder delete`, guide rows, tests | 1 h |
| 4 | Server tests (every tool, read-only, cross-vault); guide v26; spec, decision | 1 h |

## Q. Questions for the user

1. **Two tools, `move_path` and `delete_path`, for notes, files and folders?** Options: (a) two
   tools, rename being a move to a full path *(recommended; confirmed 2026-12-09)*, (b) one tool per kind and op.
2. **Folders: no `create_folder` tool; `move_path` makes missing folders?** Options: (a) yes
   *(recommended; confirmed 2026-12-09)*, (b) add `create_folder` (an empty folder doesn't sync).
3. **A folder that holds anything needs `recursive: true` to be deleted?** Options: (a) yes
   *(recommended; confirmed 2026-12-09)*, (b) delete without asking (history still undoes it).
4. **Merging is `delete_path` with `redirect_to` after the agent moves the text?** Options: (a) yes
   *(recommended; confirmed 2026-12-09)*, (b) a `merge_notes` tool.
5. **`to` is refused, not made portable, when it isn't a portable path or a note's name holds `#`,
   `[` or `]`?** Options: (a) refuse *(recommended; confirmed 2026-12-09)*, (b) make it portable as the tree does.
6. **Both tools marked destructive (clients may ask before each call)?** Options: (a) yes
   *(recommended; confirmed 2026-12-09)*, (b) not destructive, since undo takes everything back.
7. **CLI parity as `note delete --redirect`, `folder move`, `folder delete [--recursive]`?**
   Options: (a) yes *(recommended; confirmed 2026-12-09)*, (b) generic `allmend move`/`allmend delete`.

## Q-a. Answers

## Built

- `expected_rev` on a file or folder is `invalid_input` *(convention)*.
- Results list `changes` as `{path, change, rev}`, read back from history *(convention)*.
