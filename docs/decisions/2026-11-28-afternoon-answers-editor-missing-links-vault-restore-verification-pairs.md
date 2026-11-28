---
title: 'Afternoon answers: missing links in the editor, vault restore, verification pairs'
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, server]           # one or two of the spec's areas, e.g. invoicing
spec: ["3.6", "3.8"]
tests: []
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Four points asked with recommendations on 2026-11-28 afternoon; answer: "your recommendations."

## Decision

- Ctrl/Cmd-click on a link the core can't resolve in the note editor says "“<target>” isn't in
  this vault", as a task title's link does (R-3.6.19; review question app-ui#1; to build).
- A restored vault gets its members and files back; its open invites stay revoked and its agent
  tokens no longer reach it, so no credential issued before the deletion works again (R-3.8.12).
- A "Recently deleted" list of vaults (endpoint and UI) comes later, with the sharing work.
- People + agents is verified as: step 1, step 2, step 3 each on its own; steps 4 and 5 together.

## Alternatives turned down

- The editor offering to create the missing note, or staying silent.
- Restoring invites and agent tokens with the vault: old credentials would work again.
- The deleted-vaults list now: no client shows server vaults yet.
- Verifying every step on its own (an hour more), or 1+2 together (a problem in 1 found late).
