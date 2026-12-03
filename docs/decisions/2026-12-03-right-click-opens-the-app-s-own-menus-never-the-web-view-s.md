---
title: 'Right-click opens the app''s own menus, never the web view''s'
date: 2026-12-03
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - app/src/shell/ui/contextMenu.test.tsx
  - app/src/shell/notes/ProjectStatus.test.tsx
  - app/src/shell/notes/recent.test.ts
  - app/src/shell/notes/reveal.test.ts
  - app/src/shell/editor/tableEditor.test.tsx
  - app/src/test/e2e/shell.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03 (step 12m): "right-clicking on anything in the nav on the task view,
or recent in the notes view gets "open link, open link in new window, download linked file, copy
url". I don't think any of these choices make _any_ sense here, since they do very little." On the
design offered (our own menus where they make sense, nothing elsewhere): "Yes, as long as we do not
remove context actions where we have intentionally added them."

## Decision

SPEC R-3.6.148.

- The web view's own context menu never shows, in the desktop app and the web build alike, except
  in text being edited: a text field, a text area and the note editor's text. A rule on the
  document (`app/src/shell/ui/contextMenu.tsx`) prevents every right-click that no handler of the
  app's own took, outside text being edited.
- In text being edited the native menu stays. The brief asked for our own short menu there (Cut,
  Copy, Paste, Select all, and spelling suggestions only if the platform's API offers them); no web
  or Tauri API gives the page spelling suggestions, and a page's own Paste needs the clipboard-read
  permission (WebKit and Chromium ask the user each time, or refuse), so our menu would have lost
  both. The brief's fallback applies: the native menu stays in editable text.
- Right-click, the menu key and Shift+F10 open the app's menus: a sidebar place (Inbox, Today,
  Upcoming, Views, Projects, Agents, Changes, Insights, Settings, Recently deleted) → Open, Open in
  new tab, Open to the side (the layout's own actions, R-3.6.107); a sidebar project → the same,
  then its "…" actions (R-3.6.61); a recent note → Open, Open in new tab, Open to the side, Copy
  link, Show in notes tree, Remove from Recent; a notes-tree row → its menu as before; a task row →
  its "…" menu (the menu key in a task list opens the selected row's). Elsewhere (empty space,
  headings) nothing opens.
- Every context action added before stays as it was, each pinned by a test (the inventory below).

## Alternatives turned down

- Our own Cut/Copy/Paste/Select all menu in text being edited: no spelling suggestions (no API),
  and Paste would prompt for clipboard permission or fail; the native menu does both.
- Leaving the native menu where nothing of ours applies: it is what the owner reported ("they do
  very little").
- A right-click menu for bookmarks, procedures and "Today's note": not asked for; they keep their
  "…" (bookmarks, procedures) and their click. They can follow the same pattern later.

## Conventions taken during the build

- The inventory of context actions the app had, each with a test that it still opens its own menu
  with the rule installed: the notes tree's row menu by right-click and by Shift+F10 / the menu key
  (NotesTree.tsx); a sidebar project's right-click (SidebarSections.tsx, R-3.6.61, its own actions
  now after the place's three); the touch long press (ui/touch.ts `onLongPress`, which also holds
  back the browser's menu while a touch is held); the table grid's long press on a cell, which opens
  its row's menu (editor/tableGrid.ts). TableSizePicker and MakeTasksTip have no context-menu or
  long-press handler; they are popovers whose own buttons act.
- A sidebar project's "…" button still opens its own actions only; right-click and the menu key
  add the place's three before them, after a line.
- "Show in notes tree" opens the folders the note is in and focuses its row (a folder's `index.md`:
  the folder's row); the request waits two seconds for a tree that is about to mount.
