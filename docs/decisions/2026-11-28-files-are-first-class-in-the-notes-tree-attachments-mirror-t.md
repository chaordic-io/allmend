---
title: 'Files are first-class in the notes tree; attachments mirror their note''s folder'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.59, R-3.1.68, R-3.10.10, R-3.10.14, R-3.10.25, R-3.10.26, R-3.10.27, R-3.6.41, R-3.6.62, R-3.6.63, R-3.6.64]
tests: [crates/vault-core/src/session/tests/file_ops.rs, app/src/shell/notes/NotesTree.test.tsx, app/src/shell/notes/tree.test.ts, app/src/shell/attachments/FilePage.test.tsx, app/src/test/e2e/files.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner asked to keep PDFs in note folders as equals of notes, see them in the notes tree
and preview them, with attachments still working (docs/proposals/files-in-the-tree.md, request and
answers quoted there).

## Decision

- Every file appears in the notes tree beside its folder's notes; PDFs and images open as a page in
  the main area like a note (viewer, "Open in system viewer" / "Download", "Linked from"); other files
  open in the system app or download.
- Files get Rename, Move to…, Delete and "Add file…" (and dropping files on a folder), with every
  link rewritten.
- The attachments folder stays hidden. Attachments still go there, but at the attaching note's folder
  path (`Work/Clients/Acme.md` attaches into `attachments/Work/Clients/`).
- A moved or renamed note leaves its attachments where they are (assumed, to confirm).
- Built after statuses + priority, before the test build.

## Alternatives turned down

- Only PDFs, or only PDFs and images, in the tree: every file is listed, so the tree is honest.
- Showing the attachments folder in the tree.
- Opening PDFs from the tree in the overlay viewer embeds use.
- All attachments flat in one attachments folder, as now: folder-scoped instead.

## Conventions taken during the build

Settled conservatively in the build (2026-11-28), each marked assumed in docs/SPEC.md, to
confirm: a name taken on add, rename or move is refused, never overwritten or numbered; a file
added to a folder follows the attachments' 32 MiB limit everywhere, the web build included;
`.md` files are not added as files; hidden (dot) files stay hidden and no file op makes one;
deleting a file leaves the links to it, which then lead nowhere; files sort with notes by shown
name; same-bytes reuse of an attachment looks only under the note's own attachments folder; a
file page is not remembered in Recent; F2, Delete and Shift+F10 act on a file row as on a note.
