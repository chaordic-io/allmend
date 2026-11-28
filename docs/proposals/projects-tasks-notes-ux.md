---
title: Project folders, editing and adding tasks in place, and a notes tree
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [format, ux]
decisions: [docs/decisions/2026-11-27-projects-are-folders-and-name-names-a-project-in-capture.md, docs/decisions/2026-11-27-the-notes-tree-folders-and-notes-in-the-sidebar-changed-in-p.md, docs/decisions/2026-11-27-tasks-are-added-and-edited-in-place-in-every-task-list.md, docs/decisions/2026-11-27-a-to-do-done-and-all-toggle-on-every-task-list.md, docs/decisions/2026-11-27-drag-a-task-onto-a-day-in-upcoming-to-reschedule-it.md, docs/decisions/2026-11-27-a-recurring-task-s-chip-words-its-rule.md]                # the docs/decisions/ files this proposal led to
---

> Points marked *(convention)* are settled here without asking. The
> questions in §Q are the user's call. Statements about laws, standards or third-party behaviour cite a
> source; those marked **(verify)** must be checked against the primary source before the step that
> implements them. The spec and `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

"Currently any and all tasks I add turn up in inbox, even if I add it to today, or as #today. How do I
assign them to boxes?" Then: "I'm also not sure about projects as a construct, it overlaps with
folders. But perhaps we should be able to mark folders as project folders, and derive projects
thusly?" Then: "I think we need your suggestions. I think we also need a way of editing existing tasks
without opening the enclosing note, as well as adding them under each view (inbox, today, upcoming,
and each project). Furthermore: we should be able to create a new project with a task, by adding
#<project-name>, if the name does not match an existing project, create a new one, otherwise, add it
to the project in question. Finally, notes and folders should be a first-class member, we should be
able to click notes, and have it expand a folder view below, or something similar that is a nice UX
to work directly with notes." (product owner, 2026-11-27, trying the first local build)

## Summary

- **Projects are folders.** Every folder directly under `projects/` (configurable) is a project,
  named after the folder. An optional `index.md` holds its key, status and description, and its
  tasks. One construct, nothing to mark by hand.
- **`#Name` in quick capture and in every "Add task" row picks a project.** An existing one
  matches by name, ignoring case. An unknown name shows a "New project: Name" chip, and the folder
  is created when you save.
- **"Add task" in every list:** the Inbox, Today, each day in Upcoming, each project page, and
  views. A new task takes the list's fields: Today means due today, a day in Upcoming means due
  that day, and a project page means that project.
- **Edit a task without opening its note:**
  - the task detail panel becomes editable: title, description, due date and time, start date,
    priority, project, assignees, repeat and reminders;
  - each row gets hover actions for date, priority, project and more;
  - a click on the title edits it in place.
- **Notes and folders in the sidebar:** "Notes" becomes a folder tree. Folders expand and
  collapse, and a click opens a note. New note, new folder, rename, move (drag) and delete
  (undoable) work there.
- **A project page gets a Notes tab** showing its folder's notes.
- **Effort:** about 5 to 7 build hours in 6 steps (§6), plus review, gate and e2e.

## Assumptions

None is built on yet. The open points are §Q, each with a recommendation.

## Purpose fit

Section 0's first success measure is daily use as the product owner's only task manager and
notebook. The first build failed the basic loop:
- captured tasks couldn't be put anywhere but the Inbox;
- the only way to edit a task was through its note, or keyboard shortcuts nobody would find;
- notes were a flat list.

Folders-as-projects also makes the vault easier for agents, a stated user group: a task's project
is visible from its path alone. Non-goals: Obsidian compatibility is not a goal. The folder tree is
our own UI, and `#` in capture meaning "project" is a capture-grammar choice that leaves the file
format unchanged (§3, §Q6).

## 1. Current state

- **Projects** (R-3.1.36 to R-3.1.40) come in two kinds, both declared by front matter
  `type: project`:
  - a single note, such as `projects/Website.md`;
  - a folder project, the `index.md` of a folder, whose notes and subfolders all belong to it.

  A task's project is its own `@project(key)`, else its parent task's project, else its location
  (R-3.1.39). The app can't create a project. The CLI can: `mimirbase project new` writes
  `projects/<Title>.md`, R-3.3.58.
- **Capture** (R-3.6.4, R-3.7, 06-ux "Quick capture"):
  - it saves to the Inbox note;
  - `>Name` picks a target note or project;
  - date words set `@due`;
  - `#word` is a tag (R-3.1.21), so `#today` is just a tag.
- **Lists:**
  - Inbox = no project and no future start (R-3.2.26);
  - Today = `(due:<=today or start:today) is:open`;
  - a task due today with no project is in both.
- **Editing tasks:**
  - keyboard only: `e` title, `t`/`m`/`d` dates, `1`–`4` priority, `p` move to project (R-3.6.14);
  - the detail panel (R-3.6.17) shows the fields but doesn't edit them;
  - no list has an "Add task" row.
- **Notes:** the sidebar's Notes place is a list (R-3.6.1). There's no folder tree, and no way to
  create, rename, move or delete a note or folder from the app.

## 2. Requirements and sources

- **The markdown files are the source of truth** (CLAUDE.md). A project is a folder on disk, a
  task's project is where its line lives (or its `@project` token), and the tree shows the real
  folders.
- **Minimal writes; every write has an actor; only vault-core writes markdown** (CLAUDE.md).
  Creating a project, a note or a folder, renaming, moving and deleting are all core operations
  that the app calls.
- **Never lose an edit.** Delete goes through history and can be undone (R-3.3.11). It shows in
  "Recently deleted" once version history is built (docs/proposals/version-history.md).
- **Portable paths** (R-3.1.1). Folder and note names typed in the app are made portable by the
  same rules as attachments (R-3.1.59).

## 3. Design

**Format and core** (`vault-core`)
- `projects = "projects"` in `config.toml`. *(convention: same pattern as `attachments`)*
- A **project** is:
  - each direct subfolder of the projects folder, titled by its folder name, or by `title` in
    its `index.md` when that is set;
  - any other folder whose `index.md` has `type: project` (the escape hatch, §Q2).
- A project's key is its folder name made into a key by the existing rule (R-3.1.38), unless
  `index.md` sets `key`.
- **Membership** stays R-3.1.39: own `@project`, else parent task, else location (any note in the
  folder or below).
- **Single-note projects:** per §Q1.
- **Order on a project page:** the project's `index.md` tasks come first, in their order in the
  file; then the folder's other notes in path order (byte order of the NFC path), each in document
  order. Drag-to-reorder (R-3.6.16) works as before. (Added at the product owner's request, §Q-a.)
- **`create_project(name)`** makes `projects/<Name>/index.md` with `# <Name>`. *(convention)*
- **`add_task(text, defaults)`** saves a captured task with defaults from the list it was added in.
  A `#Name` project in the text wins over the list's project. A project task goes into the
  project's `index.md`, under its `tasks_heading` if set, else at the end. *(§Q5)*
- **`#Name` in the capture grammar** (per §Q6 and §Q7):
  - the capture result gains `project: { name, exists }`;
  - names match an existing project's title, folder name or key, ignoring case and accents;
  - several words are typed `#"Website relaunch"`, as `>` takes quoted names.
- **Notes and folders:** `create_note(folder, name)`, `create_folder(path)` and
  `rename_folder(from, to)`, which rewrites links as note renames do (R-3.1.49). Delete goes
  through history.

**App**
- **"Add task" row** at the top of every task list:
  - it is an inline capture field with the same parsing, chips and `>`/`@`/`#` pickers;
  - Enter saves and keeps the row open for the next task;
  - Upcoming has one per day heading.
- **Defaults per list:**
  - Inbox: none;
  - Today: due today;
  - a day in Upcoming: due that day;
  - "No due date" in Upcoming: none;
  - a project page: that project;
  - By project: one row per project heading;
  - your own views: the simple fields their query fixes, when unambiguous (a single `due:`
    date, `#tag`, `p:`, `project:`), else none. *(§Q8)*
- **Editable detail panel:**
  - title;
  - description (the indented lines);
  - due date and time, start date, priority, project, assignees, repeat and reminders;
  - each field is a control that writes through `update_task`;
  - Escape or clicking away keeps what was saved (each field saves on change, as the editor
    does);
  - "Open in note" stays.
- **Row hover and focus actions:** a date chip, a priority picker, a project picker and a "…" menu
  (delete, promote to note, open in note). A click on the title edits it in place, as `e` does.
  Keyboard shortcuts stay.
- **Notes tree** in the sidebar, replacing the Notes list:
  - **Shows:** the vault's folders and notes, folders first, alphabetical. A disclosure arrow
    expands or collapses a folder, and the expanded state is remembered per device.
  - **Hidden:** the projects folder, which has its own "Projects" section; `views/` (under Views);
    `attachments/` (§Q10); and `.mimirbase/`.
  - **Actions:** a click opens a note in the editor. A "+" on hover makes a new note or folder.
  - **Right-click or "…":** rename, move to…, delete.
  - **Drag:** drag a note onto a folder to move it.
  - **Keyboard:** arrow keys move and expand; Enter opens; F2 renames.
  - **Filter:** a field above the tree.
- **Projects section:**
  - lists project folders, with "+ New project";
  - a project page has a Tasks tab (as now) and a Notes tab (that folder's tree).
- **Strings:** every new string goes in all 12 catalogues, written for each market.

**Status toggle on every task list** (added 2026-11-27, §Q-a)
- A segmented control "To do · Done · All" at the top of every task list (Inbox, Today, Upcoming,
  project pages, By project, your own views), worded per market in all 12 catalogues.
- Default "To do"; the choice is remembered per list, per device.
- "Done" includes cancelled tasks, shown greyed with a "cancelled" mark.
- In "Done", tasks are ordered by completion, newest first. The view's grouping stays, except that
  a list grouped by due date is grouped by completion day.
- In your own views the control replaces the query's status term (`is:open`); a view whose query
  asks for another status (`is:done`, …) shows no control.
- Drag-to-reorder stays in "To do" only.
- Today in "Done" shows what was completed today; Upcoming in "Done" shows completed tasks that had
  a due date.

**Drag to reschedule in Upcoming** (added 2026-11-27, §Q-a)
- In Upcoming, a task can be dragged onto another day's section (its heading or any row in it):
  its `@due` becomes that day, keeping its time (the core's `set_due`, R-3.6.14).
- "Today" and "Tomorrow" are targets like any day; "Overdue" is not a target (no past day to pick).
- Dropping on "No due date" clears the date (recommended; the product owner may object).
- Order within a day stays the view's sort, so a drop never reorders inside a day; one undo
  restores the old date; keyboard users keep `t`, `m` and `d`.

**Recurring tasks** (added 2026-11-27, §Q-a)
- Already built and kept: completing a recurring task writes its next instance (R-3.1.47, R-3.1.51)
  and the toast names its date (R-3.6.15); rows carry a repeat mark (R-3.6.13).
- The mark becomes a chip with the rule in words ("↻ every Monday", worded per locale from the core's
  canonical rule), with the next date in its tooltip; the same chip in the detail panel, where the
  rule is edited (§3 "Editable detail panel").
- An e2e journey pins it in the app: complete "Water plants every friday" in Today, see the toast with
  the next date, and the next instance in Upcoming with its chip.

**CLI and MCP** *(convention: kept small)*
- `mimirbase project new` creates the folder.
- `mimirbase note new` and `mimirbase folder new` are added.
- MCP `create_task` accepts `project` by name, as it does by key.

## 4. Options considered

`discipline decisions search project` found no decision on projects as such, only
2026-11-27-untitled-project-file-names (naming) and the By project view decision (2026-11-26).
Both still fit.

- **Keep both kinds of project:** turned down. Two constructs overlap with folders, which is what
  the product owner pointed out.
- **A hidden `.project` marker file:** turned down. People and agents miss it, and some sync tools
  skip dot-files.
- **Every folder is a project:** turned down. `daily/`, `views/` and `attachments/` would become
  projects.
- **A `+project` or `>project` syntax instead of `#`:** offered in §Q6. The product owner asked for
  `#`, and Todoist users expect it. The cost is tags in capture.
- **A separate "Files" page instead of the sidebar tree:** turned down. The product owner asked
  for notes to expand below in place.

## 5. Tests and verification

- **Core:**
  - projects from folders, the escape hatch, and keys from folder names;
  - membership by location, nested folders and `@project`;
  - single-note projects per §Q1, with the lint finding and the fix;
  - `create_project`, `create_note`, `create_folder` and `rename_folder`, with link rewriting.
- **Capture:**
  - property test: every capture still parses without panicking (R-3.7.13);
  - `#Name` resolving to an existing project and to a new one;
  - quoted names;
  - `\#x` staying text.
- **`add_task` with each list's defaults:** a `#Name` wins over the list's project, and a task goes
  into the project's `index.md`.
- **App (Vitest):**
  - "Add task" rows and their defaults per list;
  - editing in the detail panel, field by field;
  - hover actions;
  - the notes tree: expand, open, new, rename, move by drag, delete with undo, filter, keyboard.
- **End to end** on desktop and web:
  - type `Buy domain #Website today` in Today: a "New project: Website" chip appears, the
    project folder appears in Projects, and the task shows in Today and on the project page, not
    in the Inbox;
  - edit its date in the detail panel;
  - create a folder and a note in the tree, move the note, rename the folder, and check the link
    to the note still resolves.

## 6. Build steps

| # | Step | Estimate (agent time) |
|---|---|---|
| 1 | Core: project folders, config key, §Q1 handling (lint + fix), `create_project`; spec and decision | ~1 h |
| 2 | Core + capture: `#Name` projects, `add_task` with defaults, note/folder ops; CLI and MCP bits | ~1 h |
| 3 | App: "Add task" rows with per-list defaults; `#` picker and chip; i18n | ~1 h |
| 4 | App: editable detail panel and row actions; i18n | ~1 h |
| 5 | App: notes tree, Projects section, project Notes tab; i18n | ~1–1.5 h |
| 5b | App + core: status toggle on every list (To do · Done · All), Done ordering, per-list memory; drag to reschedule in Upcoming; i18n | ~1–1.5 h |
| 6 | e2e journeys, review loop, gate | ~1–2 h wall clock |

## Q. Questions for the user

1. **Single-note projects (a note with `type: project` that isn't an `index.md`)?** Options:
   - (a) no longer projects; `mimirbase lint` reports each one, and `lint --fix` (or a button in the
     app) moves it to `projects/<Name>/index.md` *(recommended: one construct)*;
   - (b) keep them as a second kind for small projects.
2. **Project folders outside `projects/`?** Options:
   - (a) yes, any folder whose `index.md` has `type: project`, as an escape hatch (for example
     `clients/acme/`) *(recommended)*;
   - (b) no, only folders under `projects/`.
3. **Folders inside a project folder** (`projects/Website/Design/`)? Options:
   - (a) plain folders: their notes and tasks belong to Website *(recommended)*;
   - (b) each one a sub-project.
4. **Notes directly in `projects/`** (not in a subfolder)? Options:
   - (a) no project, so their tasks show in the Inbox, and lint gives a hint to move them into a
     folder *(recommended)*;
   - (b) each such note is its own project.
5. **Where does a task added to a project go?** Options:
   - (a) the project folder's `index.md`, created when needed *(recommended: one predictable
     place)*;
   - (b) a `Tasks.md` in the folder;
   - (c) wherever you are on the project page (pick a note).
6. **`#` in capture means a project. What about tags?** Options:
   - (a) in quick capture and "Add task", `#Name` is a project; tags are added in the detail panel
     or the editor, and `#tag` in note text stays a tag as now *(recommended: does what you asked
     with no new syntax in files)*;
   - (b) `#Name` is a project, and `+tag` in capture saves a `#tag` (a capture-only spelling);
   - (c) keep `#` for tags and use another sign for projects (`+Website`).
7. **An unknown `#Name`:** Options:
   - (a) a "New project: Name" chip shows while you type, the picker lists close existing names
     first, and the folder is created on save *(recommended: a typo is visible before it becomes
     a project)*;
   - (b) create it silently on save;
   - (c) ask in a dialog on save.
8. **"Add task" in your own views:** Options:
   - (a) take the simple fields the view's query fixes when unambiguous (a single `due:`, `#tag`,
     `p:`, `project:`), else none *(recommended)*;
   - (b) never take fields from your own views;
   - (c) no "Add task" row in your own views.
9. **Editing in the detail panel:** Options:
   - (a) each field saves as you change it, with Undo through the Changes feed, as the editor
     saves *(recommended)*;
   - (b) an Edit mode with Save and Cancel.
10. **What the notes tree shows:** Options:
    - (a) everything except `.mimirbase/`, the projects folder (its own section), `views/` (under
      Views) and `attachments/` (reached from notes and the task panel) *(recommended)*;
    - (b) everything except `.mimirbase/`, `attachments/` included;
    - (c) everything except `.mimirbase/`, the projects folder included as a plain folder too.
11. **Deleting a note or folder from the tree:** Options:
    - (a) asks first, then deletes through history (undoable, and listed under "Recently deleted"
      once version history is built) *(recommended)*;
    - (b) no confirmation, an Undo toast instead.
12. **When?** Options:
    - (a) right after the current round (review, gate, e2e, verified build), **before** version
      history, since it fixes the basic daily loop *(recommended)*;
    - (b) after version history;
    - (c) now, alongside the review.

## Q-a. Answers

"agree to all." (product owner, 2026-11-27)

Every question takes its recommended answer (a): 1 single-note projects are no longer projects,
lint reports and fixes them; 2 `index.md` with `type: project` marks a folder anywhere; 3 folders
inside a project are plain folders; 4 notes directly in `projects/` are not projects (lint hint);
5 a project's new tasks go into its `index.md`; 6 `#Name` in capture is a project, tags are added in
the detail panel or editor; 7 an unknown name shows a "New project" chip and is created on save;
8 "Add task" in your own views takes the fields their query fixes when unambiguous; 9 detail-panel
fields save as they change; 10 the tree hides `.mimirbase/`, the projects folder, `views/` and
`attachments/`; 11 deleting asks first and is undoable; 12 built right after the current round,
before version history.

Added the same day: "Can we make sure that we prioritize the project index.md first when ordering?"
(product owner, 2026-11-27): on a project page, `index.md`'s tasks come first, then the other notes
in path order (§3 "Order on a project page").

Also added: "for each view of tasks, I think we should be able to toggle between view all, view
completed, view open (not sure about "view open" as wording, suggest)." Suggested "To do · Done ·
All" with six points of behaviour; "agree to all." (product owner, 2026-11-27): §3 "Status toggle on
every task list". Build: one more step after step 5 (~1 h).

Also added: "for dated tasks, we should also allow drag and drop in the "Upcoming" view to a new date
section to reschedule." (product owner, 2026-11-27): §3 "Drag to reschedule in Upcoming", built with
step 5b.

Also added: "Remember recurring tasks as well: when one is clicked done, the next instance should be
created. And we should highlight them in views as recurring." (product owner, 2026-11-27): §3
"Recurring tasks", built with step 4 (row chips) and pinned by an e2e journey in step 6.

## Built

### Project folders, `#Name` capture, list defaults, status choice, note and folder ops (agent "core")

- **Code:** `crates/vault-core`: `project/mod.rs` (projects from folders, `by_name`,
  `is_single_note_project`), `index/` (projects refreshed when a note in `projects/` or an
  `index.md` comes or goes; `sort: completed`, `group: done`), `lint/` (`single-note-project`,
  `note-outside-project`, `project_moves`), `capture/` (`#Name` chip), `ops/create.rs`,
  `ops/project.rs`, `ops/remove.rs` (new: `delete_task`, `set_description`), `session/lists.rs`
  (new: status choice, list defaults, project page order, recurrence data,
  `fix_project_notes`), `session/capture_save.rs` (new: capture with defaults, new projects),
  `session/files.rs` (new: note and folder ops, `list_folders`), `vault/config.rs` (`projects`).
  `vault-cli`: `mimirbase note new`, `mimirbase folder new`, `project new` makes the folder, `lint --fix`
  moves single-note projects. `vault-mcp`: `create_task` takes a project by name. Bridges:
  `core_query_tasks` (`status`), `core_list_folders`, `core_capture_preview` (`vault`); wasm
  `queryTasks(query, status)`, `listFolders(root)`. All writes go through `applyOps` with the new
  ops (`create_project`, `create_note`, `create_folder`, `rename_note`, `move_note`,
  `rename_folder`, `delete_note`, `delete_folder`, `delete_task`, `set_description`), which return
  every change in `ApplyResult.changes`; `FieldChange::Title` is now `{kind: "title", title}`.
- **Spec:** R-3.1.36, R-3.1.38, R-3.1.39, R-3.1.43, R-3.1.54 to R-3.1.56, R-3.2.25, R-3.3.4,
  R-3.3.45, R-3.3.58, R-3.7.1, R-3.7.10, R-3.10.8 changed; R-3.1.60, R-3.1.61, R-3.3.69, R-3.3.70,
  R-3.7.15, R-3.10.14 to R-3.10.21 new; 01 "Projects", 02 sorting, 03 CLI, 06 "Projects".
- **Conventions:** a project's title is `title:` in `index.md`, else the folder name (the
  heading of `index.md` does not name it); `lint --fix` moves a single-note project only into a
  folder no note uses, writing the key it had; a created `index.md` is `# <Name>` then its tasks;
  the index cache version is 2; "All" is written as every status (a filter without one lists open
  tasks, R-3.2.4); the e2e vault's project is now `projects/Website relaunch/index.md`;
  `create_folder` makes an empty folder (decided 2026-11-27, replacing the assumed `index.md`:
  docs/decisions/2026-11-27-new-folder-makes-an-empty-folder-numeric-dates-follow-the-da.md); with both
  `>Note` and `#Name` typed, the task goes to the note with a `@project` token.

### Notes tree, Projects section, project Notes tab (agent "notes")

- **Code:** `app/src/shell/notes/` (new): `tree.ts` (rows from the core's `listFolders`, filter,
  open folders per device), `NotesTree.tsx`, `NotesDialogs.tsx` (name, move, delete),
  `SidebarSections.tsx` (projects and trees below Projects and Notes, "New project"),
  `projects.ts` (`create_project`, then the project listed with that folder). The sidebar, the
  Projects page ("New project"), the project page (Tasks · Notes; route `tab=notes`) and the Notes
  place (points to the tree) use them. The fake core's tree is `app/src/test/fakeFolders.ts`.
- **Spec:** R-3.6.1 changed, R-3.6.41 to R-3.6.43 new; 06-ux "Information architecture",
  "Projects", "Notes".
- **Conventions:** a note shows by its title; names are asked in a small dialog; a move and a
  delete toast Undo (all of a multi-file op's changes, newest first), a rename or a create doesn't;
  dropping on the tree outside a folder moves to its top level; "Move to…" offers the same tree's
  folders; a new folder's `index.md` shows as a note in it (replaced 2026-11-28: a click on the folder opens it, docs/decisions/2026-11-28-morning-answers-notes-tree-projects-agents-md-print-licences.md).

### Add task rows, editing in place, status toggle, reschedule by drag, recurring chip (agent "tasks")

- **Code:** `app/src/shell/CaptureField.tsx` (new: the capture field shared by quick capture and the
  rows, with the `#` picker and the "New project" chip), `app/src/shell/tasks/AddTaskRow.tsx`,
  `StatusToggle.tsx`, `statusMemory.ts`, `RowMenu.tsx`, `TaskFields.tsx` (the editable panel),
  `recurrence.ts` (the rule in words, and the `@every` value the panel writes); `TaskList.tsx`
  (heading rows, drop on a day, row actions), `TaskRowView.tsx`, `TaskDetailPanel.tsx`,
  `views/TaskSection.tsx` (bar with row and toggle). Core boundary: `queryTasks(…, status)`,
  `capturePreview(…, vault)`, `CaptureRequest.defaults`, the `update_task`, `set_description` and
  `delete_task` ops, `TaskRow.recurrence` and `cancelled`, `TaskDetail.reminders`.
- **Spec:** R-3.6.4, R-3.6.13, R-3.6.14, R-3.6.16, R-3.6.17, R-3.6.18 changed; R-3.6.44 to R-3.6.47
  new; 06-ux "Quick capture", "Task views".
- **Conventions:** the top row is an "Add task" button until clicked, heading rows open from a "+";
  the row says what its defaults give; no row with "Done"; the repeat field is a structured control
  and reminders use the platform's date-and-time field, so neither depends on the capture grammar;
  the panel's project field has no "None"; the status choice is
  kept in browser storage per list; drag to reschedule is Upcoming only; a click on a row's title
  edits it, the meta line and the Details action open the panel (existing tests changed to open it
  from the action, citing §3).
