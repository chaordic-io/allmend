---
title: Files in the notes tree — PDFs and images open like notes, every file listed, attachments folder-scoped
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-28
area: [ux, format]
decisions: [2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t]
---

> Points marked *(convention)* are settled here without asking. The spec and `docs/decisions/` are
> updated in the build step.

## Request (verbatim)

"can we make PDF equal to Notes as far as storage, so we can store PDFs straight in notes folders
without attaching them to Notes (attachment should still work of course, and notes can link to
PDF's). I'd like to be able to see PDFs in the notes file tree, as well as preview them (of course we
should also be able to open them in the systems pdf viewer)." Answers: "I think 1a, but attachments
still go to attachments, but perhaps folder scope them to the equivalent location in the attachments
folder. Attachments folder: keep hidden. 3) like a note for PDF's and images. b, after statuses and
priority." (product owner, 2026-11-28)

## Summary

- **Storage already allows it:** any file that is not a note is an attachment wherever it is
  (docs/spec/01-vault-format.md "Attachments"), links resolve to it (R-3.1.59), and folder moves carry
  files with their links rewritten. What changes is the app and a few core ops.
- **Every file in the tree:** `list_folders` lists each folder's files beside its notes (name, kind,
  size), sorted by name; the attachments folder stays hidden, as now.
- **PDFs and images open like a note:** a page in the main area: the PDF viewer (R-3.6.37) or the
  image; "Open in system viewer" (desktop) and "Download" (web); "Linked from" (the notes linking to
  it). Other files open in the system app (desktop) or download (web), as a file card does.
- **File operations:** Rename, Move to…, Delete (asked first, undoable) in a file's menu and by drag,
  every link to it rewritten (the core's existing file-rename link rewriting, R-3.1.59): core ops
  `rename_file`, `move_file`, `delete_file` *(names a convention)*.
- **Adding files to a folder:** "Add file…" in a folder's "+" menu, and files dropped from the file
  manager onto a folder; core op `add_file { folder, name, bytes }` *(convention)*.
- **Attachments stay attachments, folder-scoped:** a file attached to a note (paste, drop into the
  editor, "Add attachment", MCP `add_attachment`) goes into the attachments folder at the note's own
  folder path: a note `Work/Clients/Acme.md` attaches to `attachments/Work/Clients/<file>`; a note at
  the root to `attachments/<file>`, as now.
- **A moved or renamed note leaves its attachments where they are** *(assumed 2026-11-28, not
  confirmed: the conservative choice; its links keep resolving, as links by path are rewritten and
  links by file name still find the file)*.
- **When:** after statuses + priority, before the test build. About a day.

## Q-a. Answers

1 (a) every file in the tree, PDFs and images previewed; 2 (b) the attachments folder stays hidden,
and attachments are folder-scoped inside it; 3 (a) PDFs and images open as a page like a note;
4 (b) after statuses + priority (product owner, 2026-11-28, quoted above).

## Built

Built 2026-11-28 (step 3a): SPEC R-3.1.59 (folder-scoped attachments), R-3.1.68, R-3.10.14,
R-3.10.25 to R-3.10.27, R-3.6.62 to R-3.6.64; decisions
2026-11-28-files-are-first-class-in-the-notes-tree-attachments-mirror-t and
2026-11-28-file-ops-are-applyops-ops-add-file-carries-raw-bytes-and-the. The CLI and MCP have no
file ops yet (docs/spec/03-agents-mcp-cli.md, a follow-up).
