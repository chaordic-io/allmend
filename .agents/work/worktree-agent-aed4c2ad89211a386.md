---
branch: worktree-agent-aed4c2ad89211a386
started: 2026-12-07
who: product owner (sub-agent of the main session)
roadmap: task comments and notes, step 4 (docs/proposals/task-comments-and-notes.md)
owns: [app/src/shell/tasks]
---

# Work on `worktree-agent-aed4c2ad89211a386`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

Step 4 is built and the gate was run; the main session runs the e2e suites
(app/src/test/e2e/taskComments.e2e.ts is new), then merges and goes on with step 5 (review loop,
full verification, decision, commit).

## In progress

- nothing

## Goal of this branch

Proposal step 4, the owner's "an easy way to ... adding comments to a task": the thread in the
task detail panel with an "Add a comment" box, "Comment…" in the task's menu, own comments
editable and deletable, multi-line comments.

## State

- **Done on this branch:** TaskComments (thread, add box, edit/delete own, conflict in place),
  "Comment…" in the row and right-click menu, `[[` suggestions in a textarea (useLinkSuggest made
  generic), `apply(row, ops, handled)`, `agentIn`, `error.notOwnComment`; i18n in 12 locales;
  SPEC R-3.6.162 to R-3.6.164 and 06 "Task views"; vitest TaskComments.test.tsx; e2e
  taskComments.e2e.ts (not run here).
- **Uncommitted:** nothing (WIP commits on this branch).
- **Open questions (this branch only):** none.

## Assumptions to confirm

- The app's own author `app` is shown as "You" (R-3.6.162; assumed 2026-12-07): the local app has
  no person handle (R-3.2.13).
- Delete is at once with Undo, no confirmation, as deleting a task (R-3.6.163; assumed 2026-12-06).
- "Comment…" opens the detail panel focused on the add box, no dialog (R-3.6.164; assumed 2026-12-06).
