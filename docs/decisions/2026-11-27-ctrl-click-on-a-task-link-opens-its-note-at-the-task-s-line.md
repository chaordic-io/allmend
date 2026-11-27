---
title: 'Ctrl-click on a task link opens its note at the task''s line'
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                     # the docs/SPEC.md section(s)
tests: ["app/src/shell/editor/NoteEditor.test.tsx: R-3.6.19: opens the note a linked task is written in at the task's line on Ctrl-click, R-3.6.19: opens a linked task's note at its top when that note can't be read"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 32: "Ctrl-click on a task link now opens the task's note, which R-3.6.19 does not
cover." A `[[@id]]` link opened the note the task is written in at its top, ignoring the task index
the core returns. The product owner answered "Take the recommendation" on 2026-11-27: open the note at
the task's line, as the detail panel's "where it is written" does, and record it in R-3.6.19.

## Decision

Ctrl/Cmd-click on a task link opens the note the task is written in, at the task's line. The core
resolves the link to the note and the task's index there; the app reads that note through the core and
takes the task's line from its parse. When that note can't be read, it opens at its top, where the
editor reports the error.

## Alternatives turned down

- Open the task's note at the top (the earlier behaviour).
- Open the task's detail panel: Ctrl-click in the editor navigates, as for note links.
- Do nothing on a task link.
