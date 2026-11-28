---
title: Done and archived projects leave the lists, and a status filter brings them back
status: built                # proposal | accepted | building | built | dropped
date: 2026-11-28
area: [ux, format]
decisions: [2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f]
---

> Points marked *(convention)* are settled here without asking. The spec and `docs/decisions/` are
> updated in the build step.

## Request (verbatim)

"we should be able to archive projects, without deleting them, so they disappear out of view of the
Task views Projects, and perhaps also move to an "Archived" folder in notes, or disappear out of the
view, if we instead set it as a status on the index. We should be able to "show archived" toggle to
see them again. I see this as useful for short term presents, like "plan a birthday", "plan a trip"
etc." Then: "Ok, in that case, done and archived should be possible to get in and out of view."
(product owner, 2026-11-28)

## Summary

- **A status, not a folder:** a project's `status:` in its `index.md` (already `active | paused |
  done | archived`, docs/spec/01-vault-format.md:178). No Archived folder: no special folders
  (docs/decisions/2026-11-28-projects-are-folders-marked-in-their-index-md-with-no-specia.md), and a
  move would change paths, links and generated keys.
- **Actions:** "Mark project done" and "Archive project" (and "Reopen" / "Unarchive") in a project's
  menus: the sidebar, the project page, its folder's menu in the notes tree; CLI
  `mimirbase project status <project> active|paused|done|archived` *(convention)*. One minimal write
  of the `status:` line, undoable.
- **Always confirmed:** marking a project done or archived asks first ("Archive “Plan a birthday”?").
  When it has open tasks the same dialog says "3 open tasks will be hidden" and offers "Complete them"
  or "Keep them open". Reopening or unarchiving needs no confirmation *(convention)*.
- **Out of view while done or archived:** the sidebar's Projects list and the Projects page, the
  project pickers (`#`/`>` autocomplete, Move to project), the notes tree's project folders, and the
  project's open tasks in Today, Upcoming, the Inbox and saved views.
- **Still reachable:** its own page (link, search); a query naming it (`project:birthday`); search,
  labelled with the status; typing its exact name in capture resolves it, with a status chip.
- **The status filter:** above the Projects list, "Active · Done · Archived · All", as the task lists'
  To do · Done · All, remembered per device; the notes tree follows it. Paused projects count as active
  *(convention)*.
- **Effort:** about 2 hours, in the statuses + priority round (queue item 3).

## Q-a. Answers

Product owner, 2026-11-28: status, not a folder ("if we instead set it as a status on the index");
done and archived both leave the lists and come back ("done and archived should be possible to get
in and out of view"); one status filter (recommended); "Ask to confirm before archiving anything,
including "open tasks will be hidden notification". The whole archival needs confirmation."; built
with statuses (recommended).

## Built

Built 2026-11-28 in the statuses + priority round: SPEC R-3.1.67 (the status, `set_project_status`,
"Complete them"), R-3.2.31 (open tasks leave every list unless the query names the project),
R-3.3.58 (`mimirbase project status`), R-3.6.60 (the filter, the notes tree, pickers, labels),
R-3.6.61 (menus and confirmations), R-3.10.24 (the shapes). Sub-projects inside a done or archived
project count as closed with it, and "Archive project" is offered on a done project too
(both assumed 2026-11-28, not confirmed).
