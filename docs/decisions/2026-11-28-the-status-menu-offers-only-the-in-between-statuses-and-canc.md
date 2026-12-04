---
title: The status menu offers only the in-between statuses and Cancelled
date: 2026-11-28
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.57, R-3.1.66, R-3.2.25]
tests: [app/src/shell/tasks/statusPicks.test.ts, app/src/shell/tasks/StatusMenu.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-11-27, when statuses were designed: "I think To do and done are implicit,
if there are no other statuses, it's the "in the middle" ones, and "cancelled" that are exceptions
not already expressed through either absence of status and tick, or precense of a tick."

The build (test build 1, 2026-11-28) still listed To do and Done in the status menu and the
capture's status button, because the chat summary the earlier decision
(2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md) was written from had put
them there. The product owner, 2026-11-28: "The statuses have "todo" and "done". I explicitly said
we should NOT have those, as they are implicit in ticked or not ticked."

## Decision

- The status menu lists the vault's statuses, then Cancelled. Never To do or Done: those are the
  checkbox (unticked, ticked). This corrects the earlier decision's "lists To do, the vault's
  statuses, Done and Cancelled".
- Choosing the checked option again clears it, as the priority keys do: a status goes back to none;
  a cancelled task reopens (confirmed by the product owner, 2026-11-28).
- Capture's and "Add task" rows' status button: the vault's statuses only, none chosen by default,
  the button reading "Status".
- `group: status` heads open tasks without a status "No status"; in lists that show closed tasks,
  done and cancelled ones keep the headings "Done" and "Cancelled" for the checkbox's ends
  (confirmed by the product owner, 2026-11-28).
- The list filter "To do · Done · All" (R-3.6.45) is not a status and stays.
- The file format is unchanged: only `@status(<name>)` is ever written.

## Alternatives turned down

- A "Clear status" or "None" item in the menu: a pseudo-status in the list; toggling the checked
  one mirrors the priority keys and keeps the menu to real statuses.
