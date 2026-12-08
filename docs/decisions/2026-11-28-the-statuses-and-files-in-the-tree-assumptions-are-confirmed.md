---
title: The statuses and files-in-the-tree assumptions are confirmed as built
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]
spec: [R-3.1.59, R-3.1.65, R-3.1.68, R-3.6.57, R-3.6.60, R-3.6.62, R-3.6.63, R-3.6.64, R-3.10.25, R-3.10.26, R-3.10.27]
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-28 (~23:30), asked to confirm the open assumptions after step 3a was
built and the status-menu correction shipped in test build 1b: "All as recommended."

## Decision

Every `(assumed 2026-11-28, not confirmed)` marker in docs/SPEC.md at that moment is confirmed as
built and now reads "(product owner, 2026-11-28)". Also review question app-ui-tasks#1: a vault with
`statuses = []` shows no status button in quick capture or an "Add task" row (R-3.6.57). In short:

- The CLI's `init` writes the English default status names (R-3.1.65).
- Choosing a checked Cancelled again reopens the task (R-3.6.57).
- `group: status` heads closed tasks "Done" and "Cancelled" in lists that show them (R-3.6.57).
- The sidebar's Projects filter is a menu button (R-3.6.60).
- Files in the tree (R-3.1.59, R-3.1.68, R-3.6.62–64, R-3.10.25–27): taken names refused on add,
  rename and move; 32 MiB for added files on every platform; `.md` never added as a file; dot files
  hidden and never made; a deleted file's links left as written; files sorted with notes; byte-equal
  reuse only under the note's own attachments folder; a moved or renamed note leaves its
  attachments; keys on file rows as on notes; other-file routes show a card; a file page is not in
  Recent; a file op that would break a link is refused and undone.

The marked lines as they stood:

- *(assumed 2026-11-28, confirmed by the owner 2026-12-08: only under that folder)*. The link for an added file is the embed of its full path,
- `![[attachments/Work/Clients/receipt.pdf]]`. A moved or renamed note leaves its attachments where they are; its links keep resolving, as links by path are rewritten and links by file name still find the file *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*. Deleting a note never deletes a file. Renaming a file rewrites
- *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*). A folder named on the desktop app's command line that
- *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*. A file whose name, or a folder above it, starts with `.` is hidden, as hidden folders are: never listed, never written by the file ops (R-3.10.25)
- *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*. A file never becomes a note: no file op gives it a name ending in `.md` (R-3.10.10).
- keys do (R-3.6.59): `set_status` with `null`, which on a cancelled task reopens it *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*. Each is undoable as any change (R-3.6.47). It moves and closes as
- no button in a vault with `statuses = []` *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*; a
- closed tasks (R-3.6.45), "Done" and "Cancelled" for the checkbox's ends *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*; a group's "+" adds a task with that status (none under No status, Done and
- radio items, moved through with the arrow keys *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*
- without `.md`, a file with its extension) *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*, each with an icon by kind (PDF, image, other file); the
- for a note, so every file action has a key (R-3.6.41) *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*; dragging a file onto a folder, or onto the
- open or download button *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*. The Notes tab's "Recent" (R-3.6.1) stays a list of notes: a file page is not remembered in it *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*.
- line) makes the op `invalid`, naming the note, and what was written is undone *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*; the folder a
- nothing is overwritten *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*; a folder in another spelling of one that holds files where storage folds case is `invalid`, as R-3.10.16 says for notes.
- and nothing is written *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*. A name that ends in `.md` in any letter case is `invalid` with `field` `file_name` (notes are made as notes, R-3.10.15) *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*;
- `field` `bytes`, on every platform, the web build included, as for attachments (R-3.10.10) *(assumed 2026-11-28, confirmed by the owner 2026-12-08)*.

## Alternatives turned down

The alternatives were the options listed with each assumption in the work file and the review
question; the product owner took the recommended one for every point.
