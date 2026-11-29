---
title: 'File ops are applyOps ops, add_file carries raw bytes, and the desktop window hands file drops to the page'
date: 2026-11-28
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.14, R-3.10.25, R-3.10.26, R-3.10.27, R-3.6.62, R-3.6.63, R-3.6.64, R-3.1.59, R-3.1.68]
tests: [crates/vault-core/src/session/tests/file_ops.rs, app/src/shell/notes/NotesTree.test.tsx, app/src/shell/attachments/FilePage.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building docs/proposals/files-in-the-tree.md (accepted; product decision
2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t), which names the core ops
`rename_file`, `move_file`, `delete_file` and `add_file { folder, name, bytes }` as conventions and
leaves how they reach the core open.

## Decision

- `rename_file { path, name }`, `move_file { path, folder }` and `delete_file { path }` are `Op`s
  through `applyOps`, as the notes tree's note and folder ops are (R-3.10.25): one path for the
  desktop bridge, the web build and tests, results with `changes` for Undo and `created` for the new
  path. `rename_file` takes the name as typed, as `rename_note_as` does, so the core makes it
  portable; the link rewriting is the existing `ops::rename_file_links`.
- `add_file(folder, file_name, bytes)` is a session method, not an `Op`, with its own bridge
  command `core_add_file` carrying the bytes as the raw request body and the vault, folder and name
  in percent-encoded headers, exactly as `core_add_attachment` does (R-3.10.13, R-3.10.27); the web
  binding `addFile` takes a `Uint8Array`. An `Op` is JSON, and a 32 MiB file in JSON (an array of
  numbers or base64) would cost several times its size on every add.
- `list_folders` gives each folder's `files` with `kind` (`pdf`, `image`, `other`) from the core,
  by extension, so the tree's icons and what a click does come from one place; sizes come from the
  storage (`Fs::len`) without reading the file.
- The desktop window sets Tauri's `dragDropEnabled` to `false`, so files dropped from the file
  manager reach the page's own HTML5 drop events (the tree's "drop onto a folder", R-3.6.64, and the
  editor's drop, R-3.6.38) on Linux, macOS and Windows; with it on, Tauri takes file drops for its
  own drag-drop event and, on Windows, the page's HTML5 drag and drop does not work at all. No Rust
  code used Tauri's drag-drop event.

## Alternatives turned down

- `add_file` as an `Op` with base64 bytes: JSON size and a second, slower path for the same bytes
  the attachment bridge already carries raw.
- Tauri's own drag-drop event (paths on disk) for drops on the tree: the page would then read the
  dropped files through the shell from arbitrary paths, a wider permission than the bytes the page
  already holds; and the web build would need a second code path.
- `rename_file { path, to }` with a full path: the tree's Rename passes a name as typed, and making
  it portable belongs in the core (E12), as for notes.

## Conventions taken during the build

- Files sort with the notes of their folder by shown name, in the app (the core lists them apart).
- A name taken on `add_file`, `rename_file` or `move_file` is `conflict`, never numbered or
  overwritten (marked assumed in the spec).
