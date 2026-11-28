---
title: Click a highlighted phrase in capture to keep it as text
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product-owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.18, R-3.7.4]    # the docs/SPEC.md section(s)
tests: [app CaptureDialog.test.tsx (keeps a highlighted phrase, click elsewhere, Keep as text, Ctrl+Shift+Backspace), app TaskEditing.test.tsx (Add task row), e2e vault.e2e.ts "R-3.6.18: clicking a highlighted date", capture::tests::absolute_dates] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-27, asked for Todoist's "click the highlighted date to keep the text":
in quick capture and every "Add task" row a recognised phrase is highlighted in the text, and
clicking it should undo the recognition, as clicking its chip already did.

## Decision

- In the capture field (quick capture and every "Add task" row, `CaptureField.tsx`), a click on a
  highlighted phrase keeps its words as text, exactly as clicking its chip does: its byte span is
  sent as ignored (R-3.6.18). The caret lands where the click was. A click counts when the mouse
  moved at most 4 px between press and release and nothing is selected, so dragging over a phrase
  selects as usual, and a click elsewhere only moves the caret.
- The highlights are drawn behind the transparent input, so the click goes to the input and is
  hit-tested against the highlight boxes behind it (their client rects). The input still takes
  every key and selection.
- Over a highlighted phrase the pointer turns into a hand and the field's tooltip says "Keep as
  text" (`capture.keepAsText`, in all 12 catalogues).
- From the keyboard: Mod+Shift+Backspace (Cmd on macOS, Ctrl elsewhere) with the caret in or right
  after a highlighted phrase (only spaces between) keeps it as text and deletes nothing. Elsewhere
  the key does what the platform does. The chips stay reachable with Tab as before.
- So that the example the product owner gave is recognised, the English grammars take "of" between
  a day and its month ("21st of November", R-3.7.4).

## Alternatives turned down

- Mod+Backspace (the brief's example): it is the platform's own "delete a word" (Ctrl+Backspace on
  Windows and Linux) and "delete to the line's start" (Cmd+Backspace on macOS), so a user deleting a
  date would have kept it instead. Alt+Backspace is "delete a word" on macOS. Escape closes the
  dialog.
- Map the click's caret position to a phrase: a click just after a phrase (to keep typing) puts
  the caret at its end, the same position as a click on its last letter, so it cannot tell them
  apart.
- Make the highlights clickable elements above the input: the input would lose clicks, caret
  placement and selection over them.

## Conventions taken during the build

- A phrase already ignored is not sent twice when clicked again before the core's new preview
  arrives.
