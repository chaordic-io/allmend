---
title: Sidebar project rows are as high as their names
date: 2026-12-04
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.61]             # the docs/SPEC.md section(s)
tests: [app/src/shell/notes/ProjectStatus.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04, after adding three projects: "in the task view, there is far too
much space between the project names vertically."

## Decision

With a pointer (`hover: hover`), a sidebar project's "…" sits inside the row's end (32 × 28 px,
shown on hover and focus) instead of beside it at the 44 px touch size, so each row is as high as
its name (30 px instead of 44 px). Bookmarks already did this; the two share one set of rules in
styles.css. On touch screens the "…" stays beside the row, shown, at 44 px.

## Alternatives turned down

- Shrinking the button everywhere: touch screens keep the 44 px hit area (the touch rule).
- Hiding the "…" entirely until hover with `display: none`: it must stay reachable by keyboard
  (R-3.6.61's focus rule).
