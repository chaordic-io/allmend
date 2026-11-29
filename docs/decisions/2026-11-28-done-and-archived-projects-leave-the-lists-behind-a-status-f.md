---
title: 'Done and archived projects leave the lists behind a status filter'
date: 2026-11-28
kind: product                # product | technical
decided-by: together         # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [ux, format]           # one or two of the spec's areas, e.g. invoicing
spec: [R-3.1.67, R-3.2.31, R-3.3.58, R-3.6.60, R-3.6.61, R-3.10.24]
tests: [crates/vault-core/src/session/tests/statuses.rs, crates/vault-core/src/ops/project.rs, crates/vault-core/src/query/tests.rs, crates/vault-cli/tests/cli.rs, app/src/shell/notes/projectFilter.test.ts, app/src/shell/notes/ProjectStatus.test.tsx, "app/src/test/e2e/vault.e2e.ts (archiving a project)"]
superseded-by:               # set later: the file of the decision that replaced it
---

## Trigger

Product owner, 2026-11-28, asking to archive short-lived projects ("plan a birthday", "plan a trip")
without deleting them; the full request and answers are in docs/proposals/project-archiving.md.

## Decision

- Archiving is the project's `status:` in its `index.md` (`done` or `archived`), one minimal write;
  no Archived folder.
- Done and archived projects leave the Projects list and page, the project pickers, the notes
  tree's project folders, and their open tasks leave Today, Upcoming, the Inbox and saved views.
  They stay reachable by their page, a query naming them, search and an exact name in capture.
- A status filter "Active · Done · Archived · All" above the Projects list, remembered per device,
  brings them back; the notes tree follows it.
- Marking a project done or archived is always confirmed; with open tasks the confirmation says how
  many will be hidden and offers "Complete them" or "Keep them open".
- Built in the statuses + priority round.

## Alternatives turned down

- Moving the project to an "Archived" folder: brings back a special folder, and a move changes
  paths, links and generated keys.
- Only `archived` hides, `done` stays visible: the product owner wants both out of view.
- Two toggles, or one "Show done and archived" switch: one filter, like the task lists' status choice.
- Archiving without asking, or keeping open tasks visible in Today and Upcoming.

## Confirmed with the build

Product owner, "as recommended" (2026-11-28): an unknown project `status:` counts as active (lint
warns); a project inside a closed one counts as closed; "Archive project" is offered on a done
project; CLI `mimirbase project status` asks no confirmation; the notes tree hides only the project
folders the filter leaves out; "Complete them" on a project with a recurring task completes it, and
its next instance stays open, hidden with the project, until the project is active again.

## Later

- 2026-11-29: the notes tree no longer follows the Projects filter; it leaves closed projects'
  folders out unless the Notes menu's "Show done and archived projects" is on, and the sidebar has
  no filter (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md).
