---
title: 'The notes tree: folders and notes in the sidebar, changed in place'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/notes/NotesTree.test.tsx"
  - "app/src/shell/notes/tree.test.ts"
  - "app/src/shell/views/Views.test.tsx: points to the notes tree instead of listing notes"
  - "app/src/shell/views/Views.test.tsx: lists projects with their open tasks, and shows a project's tasks and notes"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

"Finally, notes and folders should be a first-class member, we should be able to click notes, and
have it expand a folder view below, or something similar that is a nice UX to work directly with
notes." (product owner, 2026-11-27, trying the first local build). The design is
docs/proposals/projects-tasks-notes-ux.md §3 "Notes tree" and "Projects section"; the product owner
answered its questions with "agree to all." (2026-11-27): §Q10 (a) the tree hides `.vault/`, the
projects folder, `views/` and `attachments/`; §Q11 (a) deleting asks first and is undoable.

## Decision

- The sidebar shows, below Notes, the notes tree of each open vault (under the vault's name when
  several are open), replacing the Notes list; the Notes place points to the tree (SPEC R-3.6.1,
  R-3.6.41).
- The tree is the core's folder listing (`listFolders`): folders first, alphabetical, notes by title,
  without `.vault/`, the projects folder, `views/` and the attachments folder. Folders open and close,
  remembered per vault on the device; a click opens a note; a filter field narrows it; keyboard as a
  tree (arrows, Home/End, Enter, F2, Delete, Shift+F10).
- New note and new folder ("+" and a folder's menu), rename, move to…, delete (asked first) and
  dragging a note onto a folder are core ops through `applyOps`; every one goes through history, a
  move and a delete show Undo, and Undo of a multi-file change undoes each change, newest first
  (SPEC R-3.6.42).
- Below Projects: the projects and "New project", which makes `projects/<Name>/index.md` through the
  core and opens the project; a project page's second tab is Notes, the tree of the project's folder
  (SPEC R-3.6.43).

## Alternatives turned down

- A separate "Files" page instead of the sidebar tree (proposal §4): the product owner asked for
  notes to expand below in place.
- Showing `attachments/` in the tree (§Q10 b), or the projects folder as a plain folder too (§Q10 c):
  attachments are reached from notes and the task panel, projects have their own section.
- Deleting with no confirmation, only an Undo toast (§Q11 b).
- Keeping the Notes place as a list of every note beside the tree: two lists of the same notes.

## Conventions taken during the build

- The tree shows a note by its title (the core's `NoteSummary.title`), as the core lists it.
- Rename, new note, new folder and new project ask for the name in a small dialog rather than
  editing in the row.
- A new folder is stored with an `index.md` titled after it (an empty folder can't be stored or
  synced; the core's convention), which the tree shows as a note in the folder *(assumed 2026-11-27, confirmed by the owner 2026-12-08)*.
- A move and a delete show a toast with Undo; a rename or a new note or folder doesn't (Changes has
  them).
- Dropping a note onto the tree outside any folder moves it to the tree's top level.
- "Move to…" offers the folders of the same tree (a project's Notes tab: that project's folders).
