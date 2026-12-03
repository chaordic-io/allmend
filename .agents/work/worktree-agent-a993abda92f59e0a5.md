---
branch: worktree-agent-a993abda92f59e0a5
started: 2026-12-03
who: agent (sub-agent of the main session) # the person (and their sessions) working on this branch
roadmap: starter templates (docs/proposals/starter-templates.md) # the roadmap item from STATUS.md, with its proposal
owns: []                     # the directories this branch changes; others don't edit them meanwhile
---

# Work on `worktree-agent-a993abda92f59e0a5`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

<!-- The next concrete step, precise enough that a fresh session can start on it without asking. -->
Steps 1-4 built (spec, 96 texts, core, CLI, shells, app, i18n, tests, e2e journey green on web-chromium). Gate green; committed on this branch. Next (main session): re-commit, run both e2e suites (every journey's fixture vault now gets the starters; notesRound, linking, shell and starterTemplates were run on web-chromium), review loop.

## In progress

<!-- The step being worked on now and the files it touches: written before the step starts, set back to
"nothing" when it is done. A session that finds a step here knows the last one stopped in the middle
of it, and checks those files for half-done edits before going on. -->
- nothing

## Goal of this branch

<!-- The roadmap item(s) from STATUS.md this branch delivers, with the proposal and the user's words. -->
Starter templates (docs/proposals/starter-templates.md): "we have no note templates … a few good ones
we could add by default?" … "I think we add research and 1:1 to the list as well." (owner, 2026-12-03)

## State

- **Done on this branch:** starter templates built (proposal §Built).
- **Uncommitted:**
- **Open questions (this branch only):**

## Assumptions to confirm

<!-- Each assumption this branch works on where nothing written settles the question: the question, the
options, what was assumed (the most conservative), and where it is marked "(assumed <date>, not
confirmed)" in the spec. Removed when the user answers and a decision records it. -->
- Timing before 0.1.0 (proposal §Q1 (a), assumed 2026-12-03, marked in the proposal and decision).
