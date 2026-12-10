---
title: Start procedure in the writing guide shows only once the note is saved as a procedure
date: 2026-12-10
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.165]            # the docs/SPEC.md section(s)
tests: [app/src/shell/editor/ProcedureHelp.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Building procedure guidance step 4 (docs/proposals/procedure-guidance.md), the agent assumed on
2026-12-09 that the writing guide's "Start procedure…" button shows only while the core lists the
note as a procedure. Asked with the recommendation to keep it; the product owner, 2026-12-10:
"Still open: agree with recommendations."

## Decision

- "Start procedure…" at the end of "Writing a procedure" (R-3.6.165) shows only while the core
  lists the note as a procedure: not for a note whose `type: procedure` line is still unsaved
  text. The guide itself shows as soon as the line is typed.

## Alternatives turned down

- **Show it as soon as the line is typed:** starting would run the saved file, which isn't a
  procedure yet, and fail or run old steps.
