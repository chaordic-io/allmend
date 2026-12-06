---
branch: worktree-agent-a9d64e9a457cac38d
started: 2026-12-06
who: agent (task-comments-and-notes step 3)
roadmap: task comments and notes, docs/proposals/task-comments-and-notes.md step 3
owns: []                     # the directories this branch changes; others don't edit them meanwhile
---

# Work on `worktree-agent-a9d64e9a457cac38d`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

<!-- The next concrete step, precise enough that a fresh session can start on it without asking. -->
- Step 3 built (see State). Next: the main session runs the e2e journey `app/src/test/e2e/taskNotes.e2e.ts` (web and desktop), then merges; step 4 (comments in the app) follows.

## In progress

<!-- The step being worked on now and the files it touches: written before the step starts, set back to
"nothing" when it is done. A session that finds a step here knows the last one stopped in the middle
of it, and checks those files for half-done edits before going on. -->
- nothing

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->
- docs/proposals/task-comments-and-notes.md step 3: "when adding a task, and/or in the context menu: an easy way to attach/create notes that the task links to" (product owner, 2026-12-06; "go" on the recommendations).

## State

- **Done on this branch:** core op `new_note_for_task` (ops/relocate.rs, session/api.rs, session/write.rs; tests session/tests/task_notes.rs); app "Link a note…" and "New note for this task" in the row menu and the detail panel's Context (clickable items), `[[` in capture fields (CaptureField.tsx); SPEC R-3.6.159 to R-3.6.161, 06-ux; i18n in 12 locales; vitest TaskNotes.test.tsx; e2e taskNotes.e2e.ts (not run here); decision 2026-12-06-new-note-for-this-task-is-one-core-op-that-creates-the-note-.
- **Uncommitted:**
- **Open questions (this branch only):**

## Assumptions to confirm

<!-- Each assumption this branch works on where nothing written settles the question: the question, the
options, what was assumed (the most conservative), and where it is marked "(assumed <date>, not
confirmed)" in the spec. Removed when the user answers and a decision records it. -->
- R-3.6.159 to R-3.6.161 (assumed 2026-12-06): menu placement after Give, on every task; picker lists notes only; `[[` in every capture field (quick capture, Add task, Add subtask); `Untitled` for a title with nothing left.
