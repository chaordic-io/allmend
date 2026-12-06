---
branch: worktree-agent-a3061091e52a75ed7
started: 2026-12-06
who: agent (task comments, steps 1-2)
roadmap: task comments and notes (docs/proposals/task-comments-and-notes.md)
owns: [crates/vault-core/src/format, crates/vault-core/src/ops, crates/vault-mcp, crates/vault-cli]
---

# Work on `worktree-agent-a3061091e52a75ed7`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

<!-- The next concrete step, precise enough that a fresh session can start on it without asking. -->
Steps 1-2 built and the gate passed (make check, scale re-run alone after a load-induced timing miss). Next: the main session merges; steps 3-5 (app UI) are another agent's.

## In progress

<!-- The step being worked on now and the files it touches: written before the step starts, set back to
"nothing" when it is done. A session that finds a step here knows the last one stopped in the middle
of it, and checks those files for half-done edits before going on. -->
- nothing

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->
Steps 1-2 of docs/proposals/task-comments-and-notes.md (Rust: format, core, session, MCP, CLI, guide, WASM/Tauri/TS core types). The app UI is another agent's.

## State

- **Done on this branch:** R-3.1.89 comments (format/comments.rs), Outcome blank line under a bullet (R-3.1.71), Context above Comments (R-3.1.72), ops add/edit/delete_comment, session ops + TaskDetail.comments (R-3.10.51), MCP add/edit/delete_comment + get_task.comments, CLI `comment` + show (R-3.3.123), guide v23, TS core types/errors, decision 2026-12-06-task-comments-are-a-comments-list-under-the-task-written-by-.
- **Uncommitted:** see git status.
- **Open questions (this branch only):** the app writes comments as `app` (no person handle on the device yet, R-3.10.28): should the person's comments carry their handle?

## Assumptions to confirm

<!-- Each assumption this branch works on where nothing written settles the question: the question, the
options, what was assumed (the most conservative), and where it is marked "(assumed <date>, not
confirmed)" in the spec. Removed when the user answers and a decision records it. -->
- All §Q answers of docs/proposals/task-comments-and-notes.md (the recommendations; owner said "go"): R-3.1.89, R-3.3.123, R-3.10.51, R-3.1.71/72 additions, marked assumed 2026-12-06.
