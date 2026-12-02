---
title: Lists become tasks through a command and a tip beside the selection
date: 2026-12-02
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                # the docs/SPEC.md section(s)
tests:
  - app/src/shell/editor/makeIntoTasks.test.ts
  - app/src/shell/editor/tasksTip.test.ts
  - app/src/shell/editor/listTasksEditor.test.tsx
  - app/src/shell/ShellRenders.test.tsx
  - app/src/shell/ui/AnchoredPopover.test.tsx
  - app/src/test/e2e/listToTasks.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-02: "it would be nice to right click on bullet-point lists or ordered
lists, and make them into tasks. Would this be difficult?"; on the options offered (a right-click
menu, a "⋯" on lists, a command): "Actually, maybe c), plus, if we highlight a list, have a
clickable tip turn up that allows us to do it?"; on the tip's behaviour: "yes."; and "I think what
we agreed for the "change list to tasks" is similar to what we are building for visual editing of
tables, right? tip-extension turns up on thing we are editing." On the proposal's questions
(docs/proposals/list-to-tasks.md §Q): "Agree to all. Would only add for 2) we need to deal with
nested lists as well and generate nested (sub) task lists."

## Decision

SPEC R-3.6.136. "Make into tasks" puts `[ ] ` where each selected list item's text starts (bullets
and numbered items; numbers kept, §Q4 (a)); only list items change (§Q2 (a)); the items nested
under a selected item become tasks too, at every depth, each a subtask of the one above it
(R-3.2.41). It is reached two ways:

- a command in the one field (R-3.6.54), Mod+K in the text staying "Link to…" (§Q1 (a)); listed
  while a note is open, and unavailable with "Select a list first" while the selection takes in no
  item that would become a task (the one field's commands gained an unavailable state with a reason);
- a tip beside a settled selection, on the anchored popover visual tables built (the pattern is
  reused, not forked: `AnchoredPopover` gained `autoFocus={false}` so a tip leaves the focus in the
  text), announced politely, run by click, tap or Alt+Enter (§Q3 (a)), dismissed by Escape for that
  selection.

The toolbar's Task button (R-3.6.50) is unchanged.

## Alternatives turned down

- A right-click menu (the owner's first idea): turned down by the owner; not discoverable on touch
  screens, and the app has no custom context menus.
- A "⋯" on every list, as on table rows: lists are everywhere in notes, and a permanent control on
  each adds clutter; kept as a later option.
- Changing the toolbar's Task button to do this: it means "make these lines tasks" (a numbered item
  loses its number, every line becomes a task); kept as it is.
- Its own shortcut (Mod+Shift+T, §Q1 (b)) or Mod+K opening the command list everywhere (§Q1 (c)):
  not taken (§Q1 (a)).

## Conventions taken during the build

- The tip shows for a selection, not a bare cursor; the command also acts on the cursor's item, as
  the toolbar acts on the cursor's line.
- An item is taken in when one of its own non-blank lines is selected (a blank line between its
  nested lists does not take in the parent).
- Empty items, and items whose first line is a heading, a code block, a quote, a rule or a table,
  are left as they are (making them tasks would change what that block is).
- After more than four spaces past the marker (the text is then code), the checkbox goes after the
  first space, so the line is still a task.
- The command is in the one field's Actions group (it has no "Note" group).
- "Made 3 tasks" is announced after it runs.
