---
title: 'The update offer stays until one of its buttons is chosen'
date: 2026-12-13
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.168]            # the docs/SPEC.md section(s)
tests: [app/src/shell/updates/Updates.test.tsx] # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from:                        # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

The product owner, 2026-12-13: 0.1.1, started after 0.1.2 was published, showed no update offer,
while "Check now" offered 0.1.2 at once. The code of the two checks is the same; the offer that
opens on its own 10 seconds after the start closed, as "Later", on Escape or a click on its
backdrop, so a click meant for the app could dismiss it unseen. Owner: "Why would the offer flash?
It should show until accepted or dismissed", then "yes. Let's move 0.1.3 to this."

## Decision

The update dialog (R-3.6.168) closes only through its buttons: "Install and restart" (or "Open
download page"), "Later" and "Skip this version". Escape and a click beside it do nothing. Every
other dialog keeps closing on Escape and its backdrop.

## Alternatives turned down

- A non-modal notice ("Allmend 0.1.3 is available", Show) instead of the dialog at the start:
  more to build; the owner asked only that the offer stay until answered.
- Keeping Escape as "Later": Escape is also the key pressed to leave whatever was being typed when
  the dialog took the focus.

## Conventions taken during the build

- `Dialog`'s `onClose` became optional: without it neither Escape nor the backdrop closes it.
- The cause of the missed offer on 0.1.1 is not proven (a skipped version or a failed check would
  also explain it); Settings → Updates' "Last checked" (same release) shows whether a check ran.
