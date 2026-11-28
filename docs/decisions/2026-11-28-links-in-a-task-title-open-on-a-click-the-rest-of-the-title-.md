---
title: 'Links in a task title open on a click; the rest of the title edits'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]
tests: [app/src/shell/tasks/TitleLinks.test.tsx, "app/src/test/e2e/vault.e2e.ts (R-3.6.13, R-3.6.14)", app/src/shortcuts/keymap.test.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-28: "if I have a link in the task view, it is blue, as expected. But clicking
it opens the task edit. I'm not sure how to make the UX nice here: we do want to be able to edit
tasks, but also able to click links." The title was one edit button with the links drawn as
coloured text inside it (app/src/shell/tasks/TaskRowView.tsx, TitleText.tsx). Offered three
options; answer: "go ahead, ctrl+click on linux is fine", then, asked which: the recommendation.

## Decision

- A link in a task row's title is a real link: a plain click (and Ctrl/Cmd+click) opens it: a note
  in the editor, a task link `[[@t-…]]` the task's details, a web address in the browser. Pointer,
  underline on hover, tooltip "Open <target>".
- A click anywhere else on the title, the space after the text included, edits the title in place,
  as before; `e` still edits.
- Mod+Enter (Ctrl+Enter on Linux and Windows, Cmd+Enter on macOS) opens the focused task's first
  title link. Checked free in the keymap; Hyprland's defaults bind Super, not Ctrl.
- The title is no longer a button holding links (invalid HTML), but text with separate links.
(SPEC R-3.6.13, R-3.6.14.)

## Alternatives turned down

- A plain click edits and Ctrl/Cmd+click follows the link (editor style): blue text that ignores a
  plain click feels broken, the reported problem.
- A click opens the detail panel and editing needs a double-click or `e`: changes a habit, and a
  double-click is undiscoverable.
