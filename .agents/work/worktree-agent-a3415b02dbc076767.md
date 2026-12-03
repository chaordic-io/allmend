---
branch: worktree-agent-a3415b02dbc076767
started: 2026-12-03
who: agent (sub-agent of the main session)
roadmap: steps 12m (context menus) and 12g (vault menu, docs/proposals/vault-menu.md)
owns: []                     # the directories this branch changes; others don't edit them meanwhile
---

# Work on `worktree-agent-a3415b02dbc076767`

<!-- This branch's continuation point and state. The shared roadmap and open questions are in
.agents/STATUS.md; `discipline work --list` shows every branch's front matter (who, roadmap, owns).
Update the continuation point after every step. When the
branch is merged: move what was done to HISTORY.md, anything still open to STATUS.md, then delete
this file. Budget: 80 lines. -->

## Continuation point (start here)

<!-- The next concrete step, precise enough that a fresh session can start on it without asking. -->
Done: rebased on c5dea6e, renumbered (context menus R-3.6.148, vault menu R-3.6.149), make check
green, touched journeys green on desktop and web-chromium. Next: the main session merges, runs the
full e2e suites, and re-commits as the owner.

## In progress

<!-- The step being worked on now and the files it touches: written before the step starts, set back to
"nothing" when it is done. A session that finds a step here knows the last one stopped in the middle
of it, and checks those files for half-done edits before going on. -->
- nothing

## Goal of this branch

12m: right-click opens our menus, never the web view's (owner, 2026-12-03), SPEC R-3.6.148.
12g: the vault menu with Open recent, Open folder and the question before a plain folder becomes a
vault, SPEC R-3.6.149.

## State

- **Done on this branch:** both steps' spec, decisions, code, translations (12 locales), unit,
  component and shell tests, e2e journeys (not yet run).
- **Uncommitted:** none (one commit on c5dea6e; the main session re-commits as the owner).
- **Open questions (this branch only):** none.

## Assumptions to confirm

- Vault menu Q1 (a) choosing a vault adds it; Q2 (a) always ask before making a vault from a plain
  folder; Q3 (a) before 0.1.0. Marked "(assumed 2026-12-03, not confirmed)" in SPEC R-3.6.149 and
  R-3.6.28.
