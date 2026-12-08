---
title: 'A link''s preview card opens its place in a new tab or to the side, as the notes tree does'
date: 2026-12-03
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux/format]            # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.97, R-3.6.107]  # the docs/SPEC.md section(s)
tests: [app/src/shell/editor/NoteEditor.test.tsx, app/src/shell/tasks/TitleChips.test.tsx, app/src/test/e2e/linking.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-03: "In the hover for links to other notes: it currently gives "open" or
"copy link". But in the nav bar, we can also open in a new tab, or to the side (side by side view). I
feel like this should be available for note links in notes as well, do you agree?" The agent agreed;
the product owner: "I agree. Line it up before 0.1.0".

## Decision

The preview card of a link to a place (a note or a heading in it, a task, a PDF or an image) has
"Open in new tab" and "Open to the side" after "Open" (and a task's "Open note") and before "Copy
link", with the notes tree menu's words (`tabs.openInNew`, `tabs.openBeside`) and its behaviour: the
layout's own `openTab` and `openBeside` (R-3.6.107), so "to the side" makes a second pane only where
the window has room, else a new tab. It applies wherever the card shows: a note's editor and task
titles (list rows, the detail panel). A web link's card and the card of a file that opens in the
system's app keep only their "Open".

## Alternatives turned down

- A shortcut hint on the buttons (Mod+click for a new tab): in a note's text and in a task title
  Ctrl/Cmd+click opens the link in the shown tab (R-3.6.19, R-3.6.13), so no click opens one in a new
  tab there, and a hint would claim what the code doesn't do.
- Making the card's buttons focusable for the keyboard: the card never takes focus (WCAG 1.4.13,
  R-3.6.97). The keyboard gets "Open link in new tab" and "Open link to the side" in the one field's
  Actions instead, listed while the cursor is on a link to a place.
- A long-press menu on a link for touch screens: none exists for links today; the card shows when
  the cursor rests on a link (which a tap does), and its buttons get 44 px hit areas.

## Conventions taken during the build

- A task's card opens the note the task is written in, at its line, in the new tab or the other
  pane, as its "Open note" does (assumed 2026-12-03, confirmed by the owner 2026-12-08).
- The one field's link commands and the touch behaviour above are marked assumed in R-3.6.97.
- One opener (`useOpenLinkIn`, app/src/shell/openLink.ts) resolves the link through the core and
  hands the route to the layout's actions; the card calls it itself, so its hosts only close it.
