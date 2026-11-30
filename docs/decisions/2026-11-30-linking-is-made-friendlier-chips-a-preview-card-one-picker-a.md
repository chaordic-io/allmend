---
title: 'Linking is made friendlier: chips, a preview card, one picker, a slash menu, Copy link and drag, the markdown unchanged'
date: 2026-11-30
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.10.38, R-3.6.96, R-3.6.97, R-3.6.98, R-3.6.99, R-3.6.100, R-3.6.19, R-3.6.21, R-3.6.50, R-3.6.52]
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-29: "I feel like the linking in the app, both notes and todos, is a bit
clunky, especially for non markdown experts. Is there any way of making it a bit nicer?" Then, on
docs/proposals/friendlier-linking.md: "Linking proposal: as recommended." Its queue place: right
after agents in the app (test build 3c), before LikeC4.

## Decision

The markdown does not change (`[[Note]]`, `[[Note|text]]`, `[[Note#Heading]]`, `[[@t-…]]`,
`[text](https://…)`, R-3.1.23, R-3.1.24); only how the app shows and inserts links, so agents, the
CLI, MCP and the guide are unaffected. Every §Q answer as recommended:

1. A plain click in a chip places the cursor and unfolds it; Ctrl/Cmd+click, the card's "Open" and
   Mod+Enter open.
2. The syntax unfolds only for the link the cursor is inside or beside.
3. A chip without text shows the note's title (`Title › Heading`), the task's title, or the target as
   written when it is missing.
4. A task chip's checkbox shows the state only.
5. Mod+K and the Link button open the picker; a web address typed there makes a web link.
6. "/" opens the menu at a line's start or after a space, never in code, frontmatter, links, URLs or
   mid-word; anything that doesn't match leaves the "/" as typed.
7. The "/" items: Link, Link to a task, Task, Heading 1–3, Bulleted and Numbered list, Quote, Code
   block, Diagram, Table, Date, each an existing action.
8. /date on a task line sets its due date through the date picker; elsewhere it writes `YYYY-MM-DD`.
9. "Create note “…”" creates the note in the folder of the note being edited (from a task title,
   the task's note's folder).
10. The picker lists open tasks first, then done and cancelled; a task without an id gets one when
    picked (one line-local write, in history).
11. In a table cell the picker writes `[[Target]]` without text and says why.
12. Chips print as their text; a task link with a checkbox glyph; web links keep their address.
13. In a task title `[[` suggests and Mod+K opens the picker.
14. Web links are chips with a globe icon; the card shows the address, nothing is fetched.
15. "Copy link" copies plain `[[…]]` / `[[@id]]` text.
16. A note or task dragged onto a note's text is linked there; nothing moves.
17. Queue place: after agents in the app, before LikeC4.

## Alternatives turned down

- A plain click opening a chip (§Q1 (b)): a click must still edit the text around it.
- The whole cursor line unfolding (§Q2 (b)): a line of several links would jump.
- A clickable task-chip checkbox (§Q4 (b)): completing a task from another note is a surprise write.
- A new link shortcut (§Q5 (b)), a "/" anywhere (§Q6 (c)), links-only "/" items (§Q7 (b)).
- The vault root or asking each time for new notes (§Q9 (b), (c)); id-only tasks in the picker
  (§Q10 (b)); changing the table-cell format first (§Q11 (b)); a rich HTML copy (§Q15 (b)).
