---
title: 'Resize handles move once per frame and size work waits for the drag''s end; the sidebar and side panel are resizable'
date: 2026-12-03
kind: technical              # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.107, R-3.6.150, R-3.6.151, R-3.6.152]
tests:
  - app/src/shell/layout/Workspace.test.tsx (the divider: moves drawn once per frame, the box read once, kept once when let go, a lost pointer ends the drag, a double click centres it)
  - app/src/shell/layout/PanelHandles.test.tsx (the sidebar's and the side panel's edges: keys, limits, pointer, double click, kept per device, restored at the start, none on a phone; the stylesheet's limits match)
  - app/src/shell/layout/resizing.test.ts (size work waits for the drag's end and runs once)
  - app/src/shell/insights/InsightsPage.test.tsx (the global graph drawn at a new width once, at the drag's end)
  - app/src/shell/tasks/useVirtualList.test.tsx (rows measured once, at the drag's end)
  - app/src/shell/notes/treeName.test.ts, app/src/shell/notes/NotesTree.test.tsx (long names shortened in the middle, the whole name and path as tooltip, deep levels indented less)
  - app/src/test/e2e/resizing.e2e.ts (the divider dragged across a long note in both panes within the frame budget, desktop and web; the edges dragged, keyed and kept across a reload)
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03: "the divider between sides, with split view: it moves quite
sluggishly. Any way of making it more performant/fluent?" The plan below was agreed with them
(roadmap 12i). Then: "should the navbar perhaps also be resizeable? I'm thinking it might not work
too well with deeply nested folders and long folder/file names", and yes to the note's right-hand
panel too (12j).

## Decision

- **One handle, three uses.** `app/src/shell/layout/ResizeHandle.tsx` is the one resize handle: a
  focusable `separator` (`aria-orientation`, `aria-valuenow`/`-min`/`-max`), the arrows, Home and
  End, a double click back to the default, and the pointer. The split view's divider (R-3.6.107),
  the sidebar's edge (R-3.6.150) and the note's side panel's edge (R-3.6.151) are built on it
  (`PanelHandles.tsx` for the two edges).
- **A drag costs one layout per frame.** The pointer's moves are coalesced to one update per
  animation frame (the last position of the frame); the measured box is read once, at
  pointerdown (no `getBoundingClientRect` per move); the pointer is captured on the handle, so a
  fast drag over a pane or an iframe never loses it, and `pointercancel`/`lostpointercapture` end
  the drag where it got to. During the drag the grid's columns are changed on the element itself:
  no React render and nothing written; the value is committed once, when the pointer is let go.
- **Size work waits for the drag.** While a handle is dragged the root element carries
  `data-resizing` (`app/src/shell/layout/resizing.ts`); no style rule reads it (see "Tried and
  abandoned"). Work that follows an element's size asks
  `whenResized(work)`: during a drag it is queued once and runs once when the drag ends. The global
  graph's canvas (`GraphCanvas.tsx`, whose ResizeObserver set a new width and drew the whole graph
  again on every frame) observes afresh then, and the long task lists (`useVirtualList.ts`)
  measure the rows whose height changed then. The local graph is SVG with a `viewBox`: the browser
  scales it, with no work of ours.
- **Widths are per-device UI state**, as the tab layout is
  (docs/decisions/2026-11-30-the-tab-layout-is-per-device-ui-state-in-local-storage.md): local
  storage keys `sidebarWidth` and `noteSideWidth` (`panelWidths.ts`), whole pixels, read back only
  within the limits, absent meaning the stylesheet's default. They are drawn through CSS variables
  on the root (`--sidebar-width`, `--note-side-width`) that the stylesheet clamps
  (`clamp(min, var, min(max, share·vw))`), so a narrower window keeps each panel within its limits
  without script.
- **Long names in the notes tree** are shortened in their middle (head with an ellipsis, the last
  up to 10 characters kept), spaces at the seam kept apart; the drawing is `aria-hidden` and the
  row is named by the whole name, written once out of sight, since an accessible name puts a space
  between flex items. The tooltip is the name and the path. After three levels a level indents
  6 px instead of 14 px (R-3.6.152).

## Alternatives turned down

- **A ghost line, the columns moved only on release** (as some editors do): no layout during the
  drag at all, but the owner asked for the divider to move fluently, not to stop following; kept as
  the fallback should a heavier page miss the budget.
- **`content-visibility` or freezing the editor's width during the drag**: CodeMirror measures
  its own content when its width changes and only draws the lines in view, so the wrap of a long
  note is already bounded by the viewport; freezing it would show the text overflowing the pane.
- **Changing the CSS variable on the root during the drag**: an inherited custom property on the
  root restyles the whole document each frame; the drag sets the grid's columns on the one element
  and the variable once, at the end.
- **The widths in the layout's stored record**: the layout is about tabs and panes and is not
  restored with one tab (R-3.6.108); the widths apply always, so they are separate keys.
- **A middle ellipsis computed by measuring text** (canvas `measureText` per row): exact, but a
  measurement per row per width change, during exactly the drag this decision makes cheap.

## Tried and abandoned

- **`:root[data-resizing]` rules for the cursor and against text selection** (`cursor: col-resize`
  on every element). The marker's coming and going then restyled the whole document: the frame
  after letting go took 40–44 ms on the desktop app, against 21–33 ms without the rules. The
  captured pointer keeps the handle's cursor, and the handle's pointerdown already prevents
  selection.

## Measurements (2026-12-03, Linux, Xvfb, no GPU; R-3.6.107)

- 1,440 × 900, 270 moves 2 ms apart, the long note in both panes: desktop before 16–17 ms median,
  21–27 ms longest, the moves taking 129–134 frames to arrive; after 16–17 ms median, 21–33 ms
  longest, 76–86 frames. Chromium 16.7 ms median, 16.8 ms longest, before and after.
- 2,560 × 1,400: desktop 28–29 ms median, 56–65 ms longest, before and after. A probe showed it
  is the window's size, not the page: with the panes emptied, the editors or the side panels
  hidden, or the panes contained, any change to the grid still costs 29–30 ms a frame (a 1 px
  opacity change 21 ms). On a GPU-backed machine this floor is not expected; should it be what the
  owner sees, the ghost line (above) is the next step.

## Conventions taken during the build

- The arrow step is 16 px for the edges (5 % for the divider, as before); a double click on the
  divider centres it. The side panel's limits are 200 px to min(600 px, 35 % of the window); its
  default stays 260 px (assumed 2026-12-03, confirmed by the owner 2026-12-08).
- The room for two panes (R-3.6.107: a window at least 1,360 px wide) is still judged by the
  window, whatever the sidebar's width.
- The handles exist only where they act: the sidebar's not on a phone (the drawer), the side
  panel's not where the panel is under the note (below 1,100 px or in a pane of a split view).

## Amendments

- 2026-12-03, review question app-ui#1 (a wide sidebar and a wide side panel together left the
  note's text 130 to 300 px), answered by the product owner's standing instruction to take the
  recommended option: the side panel's widest also leaves the note's text 360 px beside the
  gap, down to the panel's 200 px least, in CSS (`min(600px, 35vw, 100% - 392px)` in `.note`,
  `100%` being the note's width) and in the handle, whose limits are measured from `.note`
  (a ResizeObserver, its changes during a drag taken at the drag's end) rather than the window
  (R-3.6.151, assumed 2026-12-03, confirmed by the owner 2026-12-08). Turned down: keeping each panel limited by the
  window alone (the text could become unreadably narrow), and putting the panel under the note
  when the text would fall below the minimum (a new layout rule; the 1,100 px rule stays the only
  one). Known gap, reported: with the sidebar at its widest, a window from 1,100 to about
  1,183 px leaves the note under 592 px, so even a 200 px panel leaves the text 318 to 360 px.
