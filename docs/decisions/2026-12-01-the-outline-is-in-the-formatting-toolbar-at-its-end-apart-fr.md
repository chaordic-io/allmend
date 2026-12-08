---
title: 'The outline is in the formatting toolbar, at its end, apart from the styles'
date: 2026-12-01
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, notes]
spec: [R-3.6.50, R-3.6.101, R-3.6.3]
tests:
  - app/src/shell/editor/Outline.test.tsx
  - app/src/shell/editor/FormatToolbar.test.tsx
  - app/src/test/e2e/notesRound.e2e.ts
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-01: "Another thing on UX: currently: Outline is only available at top
and bottom of screen. Can it be added to the toolbar (where headings etc are), such that it follows
as we scroll, and makes section navigation easy regardless of where we are?" and, on where in the
toolbar: "At the end is fine, so it is clearly separated (right adjusted) in the toolbar, from the
actual styling ones."

The outline (R-3.6.101) was in the note's side panel, which scrolls away with the note, and, below
1,100 px and in a split pane, behind the note bar's "Outline" button at the note's top. The
formatting toolbar (R-3.6.50) is sticky: it stays at the top of the view as the note scrolls.

## Decision

The formatting toolbar ends with an "Outline" button, pushed to the toolbar's right end and set
apart from the styling buttons by a line. It opens the same outline list as the side panel (the
same component and the same headings from the core's parse, the current section marked) as a
popover under the toolbar, so it is at hand wherever the note is scrolled. Picking a heading puts
the cursor on it and scrolls it to the top; Escape closes the popover. It is one more button in the
toolbar's roving focus.

## Alternatives turned down

- A second outline list next to the toolbar's styles (the owner chose the end, apart from them).
- Leaving the outline in the side panel and the note bar only: what the owner asked to change.

## Conventions taken during the build

Each marked "assumed 2026-12-01, confirmed by the owner 2026-12-08" in the spec:

- A note without headings shows the button enabled; its popover says "No headings" (as the side
  panel does), rather than a disabled button with a tooltip.
- In the normal view the note bar no longer has its own "Outline" button (the toolbar's replaces
  it, so two buttons of one name don't stand a few pixels apart below 1,100 px); in source mode,
  which has no toolbar, the note bar's button stays where it was.
- No new shortcut (none free fits the shortcut table); the one field has "Go to heading…" while a
  note is open, which opens the popover; Escape then returns to the text.
- The side panel beside the note (a window at least 1,100 px wide, one pane) stays in view as the
  note scrolls, scrolling on its own when taller than the window.
