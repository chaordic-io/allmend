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
Step 1 of the proposal: format/comments.rs (parse + add/edit/delete edits), then ops, session, MCP, CLI, guide, TS/WASM.

## In progress

<!-- The step being worked on now and the files it touches: written before the step starts, set back to
"nothing" when it is done. A session that finds a step here knows the last one stopped in the middle
of it, and checks those files for half-done edits before going on. -->
- Step 1: crates/vault-core/src/format/comments.rs (new), format/mod.rs, ops/, session/, docs/SPEC.md, docs/spec/01-vault-format.md

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->
Steps 1-2 of docs/proposals/task-comments-and-notes.md (Rust: format, core, session, MCP, CLI, guide, WASM/Tauri/TS core types). The app UI is another agent's.

## State

- **Done on this branch:**
- **Uncommitted:**
- **Open questions (this branch only):**

## Assumptions to confirm

<!-- Each assumption this branch works on where nothing written settles the question: the question, the
options, what was assumed (the most conservative), and where it is marked "(assumed <date>, not
confirmed)" in the spec. Removed when the user answers and a decision records it. -->
