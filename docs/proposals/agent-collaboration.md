---
title: People and agents working together — assignment, claims, blockers and decisions, direct edits
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [ux, mcp]
decisions: [2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h]
---

> Settled with the product owner in conversation on 2026-11-27 ("I think I'd take your suggestions. We
> should write-up the entire agent/human collaboration decisions here and line it up."). Points marked
> *(convention)* are settled here; anything new that comes up while building goes back to the product
> owner. The spec and `docs/decisions/` are updated in the build steps.

## Request (verbatim, in order)

- "this is actually shaping up to potentially work as both a knowledge-base/memory for personal agents, as
  well as a task-list: you could conceivably setup tasks for agents as todos that it works on, with the
  backing notes. Could it be useful in this regard?"
- "Isn't claim_task simply "assigned to" + the status (todo, in progress, blocked)? Same "assigned to", if we
  have identity to the assignments, whether it is a person or an agent is inconsequential, as long as it
  links to one. Finally, views: agreed, we should e able to filter by who is assigned"
- "I agree on the conditional/atomic claim for agents, which is just grabbing the task and setting the
  status. Presumably, this means status or assign should be either individually or jointly atomic (if one
  or both are changed) regardless of whether agent or user."
- "For offline and sync: I think if we have no sync server, we only need to make it reliable for local, but
  if sync server is set, we need to also ensure we sync over sync … Agent started task A, but got blocked,
  made a task for me to unblock/make a decision. How can I not only finish the task, but also direct the
  agent to my decision, or whatever data was the outcome of the unblocking?"
- "So I guess, "Other:" I could link to a note."
- "if we can get the UX to reflect nested tasks, perhaps just by grouping, indenting and putting in smaller
  text? … And I guess the original blocked task would reference something like @status(blocked:by(id123))?"
- "One gap still: we have the atomicity for things done via the inbox, but what if I we edit direct in a
  markdown file? Do we need to lock the file or something? How do we solve it? Also, surely agents will do
  this?"

## Summary of what was decided

1. **Assignees are identities; person or agent makes no difference.** `@assign(sam)`, `@assign(agent:claude)`.
   Locally free names; in a shared vault they link to members and agent tokens (avatars, agents marked).
   `@assign` stays a set.
2. **"Assigned to" filter** on every task list (beside To do · Done · All): everyone assigned in the vault,
   "Me", "Unassigned"; saved views such as `assign:agent:claude -status:blocked`.
3. **Every write is atomic** for everyone (one compare-and-swap per file through the core), whether it
   changes the status, the assignees or both. **A claim is additionally conditional:** "assign me and set
   In progress, only if the task is unassigned (or only mine) and still to do", else refused with who has
   it. Needed because a retried write re-applies its op to the current text (R-3.3.6), which would overwrite
   another claim. Done, cancelled and blocked tasks can't be claimed (unless the claim says so).
   - **Claim modes and instances** (2026-11-28, docs/decisions/2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h.md):
     per agent `assigned` (default: only tasks assigned to it) or `unassigned` (also any open task
     nobody has), set on the agent token (owners) or per agent in `config.toml`; a claim needs the
     task not In progress, so of several instances of one agent only the first wins (instance ids in
     history, not the file); no expiry: explicit release, and a claimed task unchanged for 2 h is
     shown as stale.
   - No server: reliable locally (same folder). **Server configured: a claim succeeds only once the server
     has committed it** (write + immediate push; the server already refuses an out-of-date base); offline,
     a claim is refused ("can't claim while offline").
   - People's edits stay last-write-wins, with a notice when what they changed moved underneath them
     ("Sam took this task a moment ago", Undo); a "Take this" action uses the conditional claim.
   - MCP `claim_task`, CLI `mimirbase claim <task>` and `mimirbase next --for <assignee>` (the next task to
     do, optionally claiming it).
4. **Blockers: `@blocked-by(id)`**, its own token (several allowed, merged as a set), not part of the status.
   **A task with an open blocker counts as Blocked automatically** (chip, `status:blocked`, lists); when every
   blocker is done it isn't blocked any more — no file rewrite, nothing to merge or undo. A hand-set
   `@status(blocked)` without `@blocked-by` stays until changed. The UI shows "Blocked by …" and "Blocks …".
5. **The decision handoff.** An agent that needs a person's decision sets its task Blocked by a new task
   assigned to the person, with the question and context in the description and the options as a checklist
   of subtasks (including "Other: …", which can link a note). The person ticks an option and/or writes an
   answer; completing a task that blocks others asks for an optional **Outcome** (pre-filled with the ticked
   option, `[[` link suggestions), written under the task as `Outcome: …`. `get_task` returns a task's
   blockers with their outcomes, ticked options and the linked notes (paths; text when short), so the agent
   reads the decision in one call. Backlinks show which task a decision note answered.
6. **Nested subtasks in task lists**: shown under their parent, indented, slightly smaller, with a guide line;
   the parent shows progress (2/3) and a chevron to collapse (state per list per device; long lists start
   collapsed); a subtask that matches a list without its parent shows alone with a breadcrumb ("in: …");
   ticking the parent leaves subtasks as they are; "Complete all subtasks" in its "…" menu.
7. **Review mode** (06-ux): changes from a chosen agent token stay "unreviewed" until acknowledged;
   unreviewed counts in the sidebar.
8. **Triggers**: an agent can wait for events (a task assigned to it, a blocker resolved) through the server's
   event stream; `mimirbase next --wait` *(convention)*. Repeating tasks can start recurring agent jobs.
9. **A log convention** in the agent guide: where agents write work logs and results (a `Log` section under
   the task's description, or a linked note), so memory stays tidy.

## Direct edits to the markdown files

- **No locks**: other programs (editors, agents, scripts, sync tools) don't honour them, and OS locks differ
  per platform and in synced folders. Instead, no write is ever lost:
  1. everything through the core (app, CLI, MCP) is atomic (lock file + compare-and-swap, R-3.3.5, R-3.3.7)
     and re-applies its op on the current text, so a direct edit in between is never overwritten by the core;
  2. the watcher records every outside write with before/after content (`external`, or the agent with
     `mimirbase watch --as agent:<name>`), so anything overwritten is in history and can be restored;
  3. the open note in the app merges outside changes with unsaved text (R-3.6.20);
  4. sync merges task-aware.
- **Agents**: the guide says to edit content directly if they like, but to change state (claim, status,
  assign, complete) through the CLI or MCP, which can be conditional. (Claude Code's Edit tool already
  refuses to write a file changed since it read it; other agents may not.)
- **New: overwrite detection.** When an outside write removes text that a change of the last few minutes
  added, the Changes feed flags it ("<writer>'s write replaced a change by <author> from 14:02 — Restore?");
  Restore merges, keeping both.

## The agent guide

AGENTS.md's managed block (guide version 2, 2026-11-27, at the product owner's request: "can you add to the
AGENTS.md template so we document the people and agents together?") has a "Working with people" section
describing what is built today: assignees as `@assign(name)` / `@assign(agent:<name>)`, listing an agent's
tasks (`mimirbase ls "assign:agent:claude is:open"`), attribution (`mimirbase watch --as agent:<name>`),
changing state through the CLI/MCP and content directly, not taking over others' tasks, asking a person with
a task + options as subtasks + a `[[@t-…]]` link, and keeping working notes with the work. **Each build step
below adds its part to the guide (and raises the guide version) in the change that builds it** — never
before, so the guide only claims what exists (CLAUDE.md "claims match the code").

## Build order and steps

After statuses and priority (which this builds on):

| # | Step | Estimate |
|---|---|---|
| 1 | Nested subtasks in lists; "Assigned to" filter; assignee identities (local) | ~2 h |
| 2 | `@blocked-by` with derived Blocked; "Blocked by / Blocks" in the UI; `get_task` with blockers | ~1.5 h |
| 3 | Conditional claim (local, and server-confirmed when a server is set), claim modes, instances, release and stale; `mimirbase claim/next/release`; MCP | ~2.5 h |
| 4 | The decision handoff: Outcome on completion, `[[` in the outcome, resolved links in `get_task`; guide | ~1.5 h |
| 5 | Overwrite detection in the Changes feed; the agent guide's state-vs-content rule and log convention | ~1 h |
| 6 | Review mode; triggers (`next --wait`, event stream) — with app sync | later |

## Q-a. Answers

All of the above is the product owner's agreement in conversation, 2026-11-27 (quotes in the request).

## Built
