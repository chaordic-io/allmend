---
title: 'Step 12k''s seven questions taken as recommended: shorter card delay, search without a pause, changes shown at once, the local graph drawn at once, recent tabs kept'
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.154, R-3.6.97, R-3.6.125, R-3.6.54, R-3.6.55, R-3.6.109]
tests:
  - app/src/shell/editor/linkCard.test.ts (250 ms)
  - app/src/shell/search/searchAsTyped.test.ts (searched at once while none runs; one at a time)
  - app/src/shell/tasks/optimistic.test.ts (shown at once, taken back on failure, never undone by a racing reload)
  - app/src/shell/tasks/TaskList.test.tsx (a tick before the core answers; a failed tick taken back with its message)
  - app/src/shell/insights/GraphSvg.test.tsx, app/src/shell/insights/LocalGraph.test.tsx (drawn at once; asked only in view)
  - app/src/shell/layout/Workspace.test.tsx (kept tabs: the same editor shown again; the fifth goes)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Step 12k's phase 1 report asked the owner seven questions on what the user sees (delays,
animations, showing writes at once, the local graph, kept tabs). The owner has not answered; the
standing mandate (coordinator, 2026-12-04, phase 3) is to take the recommended answer to each,
mark it assumed in the spec, and make each easy to go back on. Each is listed among the
assumptions (`discipline assumptions`) until the owner confirms or changes it.

## Decision (each assumed 2026-12-04, confirmed by the owner 2026-12-08)

1. **Link card delay 250 ms** (was 400 ms; closing still waits 300 ms). R-3.6.97. To go back:
   `CARD_DELAY_MS` in app/src/shell/editor/linkCard.ts.
2. **Search as you type without a fixed pause** (was 120 ms after the last key) in the one field,
   the search page, the link picker and "Add blocker…": a text is searched at once when no search
   is running; while one runs, the field waits for it and then searches the text as it is then
   (app/src/shell/search/searchAsTyped.ts). A fast search shows its hits with the key that asked;
   a slow one is never asked again for every key. To go back: a timer there, as `useSettled` was.
3. **"Make into tasks" tip stays at 400 ms.** No change.
4. **Animations stay** (fold chevron 120 ms, link card 120 ms, table handles 120 ms, the narrow
   drawer 160 ms, a new agent timeline entry 240 ms). No change.
5. **A tick, a priority, an in-between status, a cancel and a due date show on the row at once**,
   with the next frame, while the write goes to the core (app/src/shell/tasks/optimistic.ts). A
   failed write is taken back from the row and its failure said in the toast every failed write
   gets; the file never changed, so nothing is lost. A reload that lands while the write is out
   never undoes what the row shows; after the write, the row's change is laid over the core's
   rows until a reload shows it, the row leaves the list, or two reloads came without it. A tick
   that may ask for an Outcome (a task others wait on, or with subtasks: R-3.6.71, R-3.6.121)
   shows once it is written, so a second click while the Outcome dialog asks still asks again.
   Every other write (a title, a move, a delete, a project) shows once it is done, as before. To
   go back: `patchOf` answers null for every op. A recurring task's tick shows once written (its
   next instance takes the line, R-3.1.47); a timed task's reschedule shows the new day and keeps
   its time (R-3.6.14); a write is kept on its task by its `@id` where it has one (review
   app-ui-tasks#1–#3).
6. **The local graph is drawn at once where its layout settles**, with no frames on the way
   (`GraphSvg`'s `atOnce`; the Insights page's graph keeps its settling), and is asked for only
   while its section is in view; a change while it is out of view is asked for when it comes
   back. R-3.6.125. To go back: drop `atOnce` from LocalGraph.
7. **A pane keeps the editors of its last 4 tabs drawn** (the shown one and three before it),
   hidden, so switching back shows a tab at once with its cursor, scroll and undo history; the
   fifth shown longest ago goes, and its unsaved text is saved as before (R-3.6.109). A kept tab
   is never the active pane (its find key and commands, its table commands too, stay off), never
   printed, and has its own heading id; its loads wait until it is shown again (review app-ui#5:
   hidden lists reloading on every change competed with the tick's budget); it remembers its
   cursor's line as it is hidden (R-3.6.108) and its scroll for when it is shown again. Memory: with four long notes kept, the desktop web process's resident memory grew
   by up to about 90 MB (954 MB with one long note, 1,040 MB with four kept; another run measured
   947 MB and 886 MB, its collector having run between; perf.e2e.ts measures it on every
   `make perf`).
   To go back: `keptTabs.count = 1` in app/src/shell/layout/Workspace.tsx.

Confirmed by the product owner on 2026-12-08 ("agree to all assumptions"; decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08).

## Alternatives turned down

- **Waiting for the owner:** the over-budget writes and switches stay perceptibly slow meanwhile;
  each choice here is one constant or one function to undo.
- **Showing every write at once (titles, moves, deletes):** what such a row becomes (its line, its
  place in the list) is the core's to say; a wrong guess would show a row where it isn't.
- **An undo-style "Couldn't save, retry" message of its own for a failed optimistic write:**
  a new message in twelve languages for what the existing error toast already says.
- **More kept tabs (8):** unmeasured beyond four (each kept page's memory); four covers
  going back and forth between a few notes.
