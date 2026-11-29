---
title: The sidebar lists active projects; the Notes menu shows closed ones; the Projects page sets status
date: 2026-11-29
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.60, R-3.6.61]   # the docs/SPEC.md section(s)
tests: [app/src/shell/notes/ProjectStatus.test.tsx, app/src/shell/notes/projectFilter.test.ts, "app/src/test/e2e/vault.e2e.ts (archiving a project)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-29, in this order:

1. "I think the active, archived etc toggle for projects on the task pane can be removed, think the
   projects will still be in notes and can be changed there? The toggle is quite ugly."
2. "I think the notes folder can maybe have a show/hide hidden folders (improve the wording)?"
3. On keeping the Projects page's control: "Projects page: agree. And also possibility to toggle
   there the status."

## Decision

- **Sidebar, Tasks tab:** the Projects filter menu button ("Active ▾") is removed. The sidebar's
  Projects list shows the active and paused projects only (paused counts as active,
  docs/proposals/project-archiving.md); no stored choice changes it. This supersedes the sidebar
  part of docs/decisions/2026-11-28-the-sidebar-s-projects-filter-is-a-menu-button.md.
- **Sidebar, Notes tab:** a "…" beside the Notes heading's "+" (one beside each vault's heading when
  several vaults are open; one choice for all) holds a checkable item (`menuitemcheckbox`), **"Show
  done and archived projects"**: off by default, remembered on the device (browser storage; storage
  that refuses means off). Off, the notes tree leaves out the folder of every done or archived
  project (by its shown status, R-3.1.67, so a project closed only through an outer one too), with
  everything in it; plain folders always show. On, those folders show, they and what is in them
  dimmed, each closed project's folder labelled "Done" or "Archived" (heard with the folder's name),
  and their folder menu keeps the status actions of R-3.6.61. The wording avoids "hidden", which
  dot-folders are in another sense. This replaces the 2026-11-28 point "the notes tree follows the
  filter" of docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md.
- **Projects page:** keeps its "Active · Done · Archived · All" segmented control; its choice is
  now the page's own, remembered on the device. Each project row gets a **status menu** at its
  end: a small button naming the project's shown status (Active, Paused, Done, Archived) whose menu
  offers the four as radio items. Active and Paused switch at once; Done and Archived go through
  R-3.6.61's confirmation ("Complete them" / "Keep them open" when there are open tasks). Each
  change shows a toast with Undo. A project closed only through an outer project shows no status
  choices; its menu names the outer project, as R-3.6.61's menus do. Keyboard and screen reader
  access as the app's other menus (Tab to the button, Enter or Space, arrow keys, Escape).

## Alternatives turned down

- Keeping the sidebar's menu button: the product owner found it ugly; closed projects are reached
  through the Projects page and the Notes tab instead.
- A Notes menu item worded "Show hidden folders": "hidden" already means dot-folders, which the
  tree never shows.
- Moving the status choice into the sidebar's project rows: the sidebar now lists only active and
  paused projects, so a closed one could not be reopened there; the Projects page lists them all.

## Conventions taken during the build

- The Projects page's filter keeps the storage key the shared choice had (`projectFilter`), so a
  device keeps what it chose; the Notes menu's choice is a new key, `notesShowClosedProjects`.
- The Projects page's row detail now names only the open tasks ("3 open tasks"); the status, which
  it also named before ("Archived · 3 open tasks"), is named by the status menu's button, so a
  screen reader does not hear it twice.
- Everything inside a closed project's folder is dimmed with it (plain sub-folders and notes too);
  only the project folders carry the label.
- Dimmed is the muted text colour, not opacity, so the text keeps its contrast.
- Toasts for the new switches: "“<title>” paused." and, for Paused to Active, "“<title>” is active
  again."; Done to Active and Archived to Active reuse "reopened" and "unarchived".
- With every project closed, the sidebar shows no Projects list and no "No … projects" message
  (that message pointed to the filter it no longer has); the Projects page keeps its message.
- The Notes header's "…" is the app's one popup menu (RowMenu), styled as the "+" beside it.
