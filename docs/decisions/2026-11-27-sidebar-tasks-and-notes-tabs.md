---
title: Sidebar Tasks and Notes tabs
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - "app/src/shell/SidebarTabs.test.tsx"
  - "app/src/shell/Shell.test.tsx: lists Capture, Inbox, Today, Upcoming, Views and Projects in the Tasks tab, Changes and Settings below"
  - "app/src/shell/notes/NotesTree.test.tsx"
  - "app/src/shortcuts/keymap.test.ts: switches the sidebar's tabs with Mod-1 and Mod-2"
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner tried the MVP: the notes tree sat below the task places in one long sidebar. Of
the redesigns offered they answered "Accept all three recommendations." (2026-11-27), among them a
"Tasks · Notes" switch at the top of the sidebar. While it was built they added (2026-11-27):

- "Also "New Project" under "Projects" almost looks same as just a project listing."
- "Project folders should be first class notes in our new notes navigation tab."
- "For notes we have a plus sign next to notes to add notes, projects should be similar."

## Decision

- The sidebar has two tabs at its top (the ARIA tabs pattern; arrows, Home and End move between
  them): **Tasks** (Capture, Inbox, Today, Upcoming, Views, Projects with its project folders) and
  **Notes** (one filter field, "Recent", then the notes tree of each open vault). Changes and
  Settings (and the sync, conflict and unavailable-vault indicators) stay below both. The same tabs
  are in the narrow-screen drawer (SPEC R-3.6.1, R-3.6.11).
- `Mod+1` shows Tasks, `Mod+2` Notes (also from a field; by physical key on layouts where the digit
  needs Shift); the palette lists both, with the shortcut beside them (R-3.6.3).
- The tab shown is remembered on the device. Going to a note (or the Notes place) shows Notes;
  going to Inbox, Today, Upcoming, Views or a project shows Tasks; Changes, conflicts and Settings
  keep the tab. At start the address decides when it names a place, else the remembered tab.
- "Recent": the last 5 notes opened on the device (per device, newest first, once each), those that
  still exist, by title; the filter narrows them too.
- Every "make a new one" action is the same "+" control beside its heading: "New project" beside
  Projects in the Tasks tab, "New note or folder" (a menu: New note, New folder) beside the Notes
  heading of each tree (the vault's name when several are open), and the "+" above a project's
  notes tree. It is a bordered button with a tooltip and the action's name as its accessible name;
  the project list has no "New project" row. The Projects page has a "New project" button above the
  list.
- The tree lists the projects folder like any folder; each project folder (matched by
  `ProjectSummary.folder`) carries a small project mark that opens the project's page, and its menu
  offers "Open project". Expanding it shows its notes (`index.md` and the rest) like any folder's
  (R-3.6.41, R-3.6.43). This needs the core's `listFolders` to stop leaving the projects folder out
  without a root; the app is built against the fake core that lists it until that change lands.

## Alternatives turned down

- Keep one sidebar with the tree below Notes (as built): the tree pushed the task places and
  projects out of view; the product owner chose the tabs.
- A "New project" row at the end of the project list (as built): read as one more project
  ("almost looks same as just a project listing").
- Separate "New note" and "New folder" buttons in the Notes tab: the product owner asked for the
  same "+" next to the heading for projects and notes; the "+" opens a menu with both.
- A project mark beside Projects only, hiding the projects folder in the tree (R-3.6.41 as it was):
  the product owner asked for project folders as "first class notes" in the Notes tab.
- Switching to Notes only when the user isn't in the middle of a task list: kept simple, as asked
  ("keep it simple: navigating to a note route shows the Notes tab, to a task route the Tasks tab").

## Conventions taken during the build

- "Recent" keeps 5 notes, filtered by the Notes tab's filter, and shows nothing when none is left.
- The start tab follows the address when it names a place (a reload of `#/notes/...` shows Notes),
  so the remembered tab decides only for a start without an address (the desktop app).
- Browsers keep `Ctrl+1`/`Ctrl+2` for their own tabs in the web build; the palette and the tabs
  themselves still switch there.
