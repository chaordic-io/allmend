---
title: New project asks only for a name
date: 2026-12-04
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.43]             # the docs/SPEC.md section(s)
tests: [app/src/shell/notes/NotesTree.test.tsx, app/src/test/e2e/vault.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "In tasks view, new project, the drop down for where to place the
project is not separated enough from the name input field. In fact, I'm not sure we should have
the dropdown there at all. the mark as project on notes folders is probably enough for non top
level projects."

## Decision

"New project" (the sidebar's "+" and the Projects page's button) asks for a name only and makes
the project at the vault's top level, as the dialog's default did. A project deeper in the vault
is made with "Mark as project" on a folder in the notes tree (R-3.10.22). The question a capture's
`#NewName` asks ("New project “<name>” in:", R-3.7.15) keeps its folder choice: nothing else in
capture offers one. The unused `project.folder` label left the catalogues.

## Alternatives turned down

- Keeping the dropdown with more room above it: the owner doubted it was needed at all, and the
  default (the top level) was what it was left at.
