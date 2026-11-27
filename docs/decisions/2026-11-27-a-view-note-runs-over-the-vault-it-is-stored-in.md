---
title: A view note runs over the vault it is stored in
date: 2026-11-27
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: ["3.6"]                     # the docs/SPEC.md section(s)
tests: ["app/src/shell/views/Views.test.tsx: runs a view over the vault it is stored in, as a project page (06 'Task views')"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Review question 34 (app-ui-tasks): "A view note runs over every open vault, not over the vault it
lives in." With two vaults, each vault's own `views/By project.md` listed the tasks of both. The
product owner answered "Take the recommendation" on 2026-11-27: run a view over the vault it is
stored in, as project pages are.

## Decision

The view page runs its note's query over the vault the note is read from (the route's vault, or the
first open vault when the route names none). "All vaults" stays the scope of the built-in Inbox,
Today and Upcoming.

## Alternatives turned down

- Run every view over all open vaults (the earlier behaviour).
- Run over all vaults but list each identically named view only once: a view would still show other
  vaults' tasks, and which vault's query wins would be arbitrary.
