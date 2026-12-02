---
title: Lists → tasks — "Make into tasks" for selected list lines, as a command and a tip
status: built                # proposal | accepted | building | built | dropped
date: 2026-12-02
area: [ux, format]
decisions:                   # the docs/decisions/ files this proposal led to
  - 2026-12-02-lists-become-tasks-through-a-command-and-a-tip-beside-the-se.md
---

> Points marked *(convention)* are settled here without asking. The questions in §Q are the
> owner's call; they are built on their recommended answer unless answered. The spec and
> `docs/decisions/` are updated in the build steps, not here.

## Request (verbatim)

The product owner, 2026-12-02:

1. "One more nice-to-have, after visual table editing: it would be nice to right click on
   bullet-point lists or ordered lists, and make them into tasks. Would this be difficult?"
2. On the options offered (a: right-click menu, b: a "⋯" on lists, c: a command): "Actually, maybe
   c), plus, if we highlight a list, have a clickable tip turn up that allows us to do it?"
3. On the tip's behaviour (appears after the selection settles, reachable by keyboard, dismissed
   with Escape and per selection, works on touch): "yes."
4. "I think what we agreed for the "change list to tasks" is similar to what we are building for
   visual editing of tables, right? tip-extension turns up on thing we are editing."

## Summary

- **What it does:** turns the selected list items (bullets or numbered) into open tasks, in place,
  by writing `[ ] ` after each item's marker. `- milk` becomes `- [ ] milk`; `1. call Anna` becomes
  `1. [ ] call Anna` (a numbered item with a checkbox is a task, R-3.1.11). Nested items become
  subtasks of the item above them, as any indented task already is (R-3.2.41).
- **Two ways in** (owner): a command "Make into tasks" in the command list, and a small clickable
  tip that appears next to a selection that contains list items.
- **No right-click** (owner).
- **It reuses visual tables' pieces** *(convention)*: the anchored popover, the menu component, the
  touch rule and the command wiring that visual table editing builds (visual-tables.md "Built").
- **Already there:** the formatting toolbar's Task button and Mod+Shift+9 make the selected lines
  tasks (R-3.6.50, `toggleList` in `app/src/shell/editor/formatting.ts:351`). This feature is about
  finding it where the list is, and doing it carefully for whole lists (§1).
- **Effort:** about 0.5 day, after visual tables.

## Assumptions

1. Only list items become tasks. Blank lines, an item's continuation lines (the wrapped second
   paragraph of an item) and lines that are not list items are left alone. *(§Q2)*
2. Items in a block quote (`> - x`) can't be tasks (R-3.1.11), so they are skipped; when a selection
   has only such items the tip does not show. *(§Q2)*
3. The command acts on the current note's selection. In the note's text Mod+K opens "Link to…"
   (R-3.6.98), so the command is reached through the command field opened another way (Mod+O, the
   sidebar field, Mod+K outside the text) or by typing `>`; the tip is the in-text way. *(§Q1)*

## Purpose fit

SPEC §0: tasks and notes in the same files. Notes taken in a meeting are often a bullet list of
things to do; turning them into tasks where they were written, without retyping, is the core
promise (a note's tasks are real tasks, found in Today and the views). Nothing touches a non-goal.

## 1. Current state

- `toggleList(state, model, "task")` (`app/src/shell/editor/formatting.ts:351`) makes every selected
  line a task: it replaces each list item's marker with `- [ ] ` (a numbered item loses its number)
  and puts a marker in front of every other non-blank line, so an item's continuation line becomes a
  task of its own. When every line already is a task, it removes the markers. Right for the toolbar's
  "make these lines tasks", wrong for "turn this list into tasks".
- R-3.1.11 (`docs/SPEC.md:186`): a numbered item with a checkbox is a task; quoted items are not.
- R-3.2.41: an indented task under a task is its subtask, everywhere in the core.
- The parse model gives each line's list item (`model.item(n)`: kind, marker and content offsets).
- The command list: `app/src/shell/commands.ts`, shown in the one field (R-3.6.54,
  `app/src/shell/search/SearchOrCommand.tsx`).
- Visual tables (being built) adds a generic anchored popover, a menu and a touch rule
  (visual-tables.md §3, "Built").

## 2. Requirements and sources

- Minimal writes (CLAUDE.md): only the changed lines are rewritten, each by inserting `[ ] `; the
  rest of the line, its marker and its indentation stay.
- The editor's undo: one "Make into tasks" is one undo step.
- Accessibility: the tip is reachable by keyboard and announced (WAI-ARIA APG, non-modal dialog /
  tooltip patterns) **(verify)**.

## 3. Design

### 3.1 The edit (`makeIntoTasks`)

A pure function next to `toggleList`: for each selected line whose parse item is a bullet or
numbered item (not already a task, not quoted), insert `[ ] ` at the item's content start. Nothing
else changes. One transaction, one undo step. The selection stays on the same text (the toolbar's
rule, R-3.6.50 "After every action…"). Tasks get their `@id` the way any typed task does (on save,
by the core) *(convention)*.

Nested lists (owner, §Q-a): a selected item takes its nested items with it, at every depth, even
when the selection ends on the parent's line, so a whole outline becomes a task tree in one go; each
nested item becomes a subtask of the item above it (R-3.2.41), mixed bullets and numbers included.
Items already tasks keep their state; their non-task children are converted. A selection that is
partly inside an item counts that item *(convention)*. A selection with no
convertible item: the command is shown disabled with the reason "Select a list first" (localised).

### 3.2 The tip

- Shows when the selection covers at least one convertible list item and has been still for about
  400 ms (no typing, no pointer drag in progress) *(convention for the delay)*.
- One button, "Make into tasks (N)", anchored at the selection's end line, built on visual tables'
  anchored popover. Never covers the selection's text *(convention)*.
- Keyboard: when the tip shows, it is announced politely ("Make into tasks available, Alt+Enter")
  and Alt+Enter runs it *(§Q3)*; Tab from the editor does not move into it (Tab indents in lists).
- Escape dismisses it for that selection; it comes back only for a different selection. Typing or
  moving the cursor hides it.
- Touch: shows after a selection handle drag ends; a tap runs it (visual tables' touch rule).
- Never shows in read-only notes, in code blocks or tables.

### 3.3 The command

"Make into tasks" in the command list, in the "Note" group, enabled when the open note has a
selection with convertible items, acting on that selection.

### 3.4 Localisation

About 5 keys in 12 locales (the button with its count, the announcement, the command name, the
disabled reason).

## 4. Options considered

- **Right-click menu** (the owner's first idea): turned down by the owner; not discoverable on touch
  and against the app's no-custom-context-menu pattern.
- **A "⋯" on each list** (like visual tables' row menus): offered; kept as a later option. Lists are
  everywhere in notes, and a permanent control on each would add clutter.
- **Change `toggleList`'s task mode instead:** would change the toolbar's documented behaviour (a
  numbered item loses its number there by design, "Task" means "make these lines tasks"). Kept
  separate *(convention)*.

## 5. Tests and verification

- Property tests (fast-check): for any document and selection, `makeIntoTasks` only inserts
  `[ ] ` at item content starts; removing those insertions gives back the original text; every
  changed line parses as a task (through the real core's parse); lines outside the selection are
  unchanged.
- Unit: bullets with `-`, `*`, `+`; numbered with `.` and `)`; nested items (3 levels, mixed bullets and
  numbers, selection on the parent only) become subtasks at every depth (core
  query); continuation lines and blank lines untouched; quoted items skipped; already-tasks skipped;
  one undo step.
- Tip: appears after the delay, Escape per selection, Alt+Enter, hidden while typing, not in code
  blocks, tables or read-only notes; touch; axe check.
- e2e (web and desktop): select a three-item list with one nested item, the tip appears, click it,
  the tasks appear in the Inbox/Today views with the nested one as a subtask; the command from the
  field does the same.

## 6. Build steps

| # | Step | Estimate |
|---|---|---|
| 1 | `makeIntoTasks` with property and unit tests; spec (a new R-3.6 rule next to R-3.6.50) | 1 h |
| 2 | The tip on visual tables' popover, keyboard, Escape, touch, announcements; the command | 1.5 h |
| 3 | 12 locales; decision (the tip pattern, reused); e2e journey; screenshots | 1 h |

## Q. Questions for the user

1. **How is the command reached while writing?** In the note's text Mod+K opens "Link to…".
   (a) *(recommended)* Keep that; the command is in the command list (Mod+O, the sidebar field, `>`),
   and the tip is the in-text way. (b) Also give "Make into tasks" its own shortcut
   (Mod+Shift+T, if free). (c) Make Mod+K open the command list everywhere, moving link to another
   shortcut (a wider change).
2. **Which lines change?** (a) *(recommended)* Only list items (bullets and numbered), keeping
   their markers and numbers; quoted items, continuation lines and other lines stay. (b) Every
   selected non-blank line becomes a task (as the toolbar's Task button does today).
3. **Keyboard shortcut for the tip.** (a) *(recommended)* Alt+Enter while the tip shows. (b) No
   shortcut; the command list only.
4. **Numbered lists.** (a) *(recommended)* Keep the numbers: `1. [ ] x` (a valid task, R-3.1.11).
   (b) Turn them into `- [ ] x`.

## Q-a. Answers

- No right-click; "Make into tasks" as a command plus a clickable tip when list lines are selected
  (owner, 2026-12-02, messages 2–3 above). The tip's behaviour as in §3.2 (owner: "yes.").
- Reuse visual tables' contextual pieces (owner, message 4).
- §Q1–4: (a) each: "Agree to all. Would only add for 2) we need to deal with nested lists as well and
  generate nested (sub) task lists." (product owner, 2026-12-02). So nested items are converted too
  and become subtasks at every depth (§3.1).
- On macOS the tip's announcement names the key Option+Return, Apple's name, matching the `⌥↩` the
  tip shows, not Option+Enter; elsewhere Alt+Enter (review question app-ui-core#1, decided on its
  recommendation; assumed 2026-12-02, not confirmed; see "Built").


## Built

<!-- Conventions taken during the build, so they can be revisited. -->

Steps 1–3 built on 2026-12-02 (SPEC R-3.6.136; docs/spec/06-ux.md "Lists → tasks"; decision
2026-12-02-lists-become-tasks-through-a-command-and-a-tip-beside-the-se). The journeys
(app/src/test/e2e/listToTasks.e2e.ts) pass on web-chromium; their runs on WebKit and the desktop,
and the screen-reader, touch and axe passes, are the main session's.

**Reused from visual tables, not forked** *(convention)*:

- The tip is `AnchoredPopover` (app/src/shell/ui/AnchoredPopover.tsx), which gained
  `autoFocus={false}`: a tip beside the text leaves the focus in the text (Tab still indents there,
  §3.2). Tables' popovers and menus keep taking the focus (the default).
- The command is published through app/src/shell/contextCommands.ts, under an owner of its own per
  editor (`<editor>-tasks`), so it never replaces the editor's table commands.
- The one field's commands gained an unavailable state with a reason (`Command.disabled`,
  `aria-disabled` on the option; choosing it does nothing and keeps the field open), for "Select a
  list first".
- The announcements go through the note editor's polite live region, as the table ops' do.
- The touch rule's media query (touch.ts `TOUCH_MEDIA`) gives the tip's button a 44 px hit area
  and hides its shortcut there; a tap is a click.

**Conventions taken where the proposal was silent:**

- The tip shows for a selection, not a bare cursor (it would come up whenever the cursor rests in a
  list); the command also acts on the cursor's item, as the toolbar acts on the cursor's line.
- An item is taken in when one of its own non-blank lines (its lines outside the items nested in
  it) is selected: a parent's continuation paragraph after its nested list takes it in, a blank
  line between nested lists does not.
- Empty items, and items whose first line is a heading, a code block, a quote, a rule or a table,
  are left as they are: a checkbox there would change what that block is. Items that start on
  another item's line (`- - x`) are skipped too: they can't be tasks (R-3.1.11).
- The checkbox goes where the item's text starts, so the spaces after the marker stay; after more
  than four spaces (CommonMark reads the text as code) it goes after the first space.
- "Make into tasks" is its own undo step even right after typing (`isolateHistory`).
- The tip sits below the selection's last line, or above its first where only there it fits; it
  hides when the text loses the focus or a pointer is pressed in the text, waits while a pointer is
  held down (a drag, a touch screen's selection handle), and follows the page as it scrolls.
- "Never in code blocks or tables": neither end of the selection may be in one.
- The command is in the one field's Actions group (there is no "Note" group); "Made 3 tasks" is
  announced after it runs. The announcement names the key as Option+Return on macOS, as Apple
  does and matching the tip's `⌥↩` (review question app-ui-core#1, decided on its recommendation;
  assumed 2026-12-02, not confirmed), and Alt+Enter elsewhere (its words in each language: catalogue
  keys `shortcut.enter`, `shortcut.option`, `shortcut.return`; the macOS names are those of Apple's
  "Mac keyboard shortcuts" page (support.apple.com/<locale>/102650) in each language).
- The core's hierarchy is checked through its parse of the note (`ParsedNote.tasks`' parent and
  subtasks, the model the index is built from) in the unit tests, and through the Inbox's tree in
  the journey.

