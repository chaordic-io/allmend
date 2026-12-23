---
title: 'The desktop app joins live co-editing, as the proposal says (A115 closed by task app-sync/23)'
date: 2026-12-23
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync]                     # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.176]                     # the docs/SPEC.md section(s)
tests: []                    # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/assumptions/app-sync.md#a115
---
## Trigger

Assumption app-sync#a115 asked whether the desktop app takes part in live co-editing. Task
app-sync/15 could not build the shell's side (app/src-tauri was outside its paths) and built "Not
yet" as a stopgap. The accepted proposal (docs/proposals/app-sync.md §3.15) already has the desktop
joining; task app-sync/23 was planned to build it, and has.

## Decision

The desktop app joins presence and live sessions like the web app (R-3.6.176), its Tauri shell
carrying the live stream and the relay. Not a new product choice: it carries out the accepted
proposal, so A115 is settled as built by task 23.

## Alternatives turned down

- Keep "not yet": leaves the proposal unbuilt for desktop users, the product's main app.
