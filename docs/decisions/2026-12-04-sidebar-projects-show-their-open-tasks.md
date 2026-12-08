---
title: Sidebar projects show their open tasks
date: 2026-12-04
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux]                   # one or two of the spec's areas, e.g. invoicing
spec: [R-3.6.60]             # the docs/SPEC.md section(s)
tests: [app/src/shell/notes/ProjectStatus.test.tsx]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

The product owner, 2026-12-04: "in the task view, it would be nice to see an indicator of how many
open tasks each project has."

## Decision

Each project row in the sidebar's Tasks tab ends with its open tasks (`ProjectSummary.open_tasks`,
sub-projects included: the number the Projects page and the Mark done dialog already use), as a
muted number, nothing when there are none. A screen reader hears it as the row's description
("3 open tasks"), so the row's name stays the project's title. With a pointer the number sits just
before the row's "…" (decision 2026-12-04-sidebar-project-rows-are-as-high-as-their-names).

The placement, the muted number and nothing at zero are the agent's recommendation, told to the
owner as the default (assumed 2026-12-04, confirmed by the owner 2026-12-08).

The sidebar's project list now reloads on the `notes` topic too, as the Projects page does: a tick
in a project note other than its `index.md` changes the count but is not a change of the projects
(decision 2026-12-04-loads-reload-only-for-the-changes-they-read). Before, the count would have
stayed stale.

## Alternatives turned down

- A coloured pill (as the Agents and Changes badges): those ask for attention; a project's open
  tasks are information, so the number is muted.
- "0" on a project with nothing open: noise in a list that is mostly scanned for titles.
- Counting only the project's own list (without sub-projects): it would disagree with the Projects
  page and the Mark done dialog.
