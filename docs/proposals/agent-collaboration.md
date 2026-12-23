---
title: People and agents working together — assignment, claims, blockers and decisions, direct edits
status: accepted             # proposal | accepted | building | built | dropped
date: 2026-11-27
area: [ux, mcp]
decisions: [2026-11-28-agents-claim-in-one-of-two-modes-and-only-one-instance-can-h, 2026-11-29-a-claim-is-one-compare-and-swap-re-checked-under-the-lock-an]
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
   - MCP `claim_task`, CLI `allmend claim <task>` and `allmend next --for <assignee>` (the next task to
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
   event stream; `allmend next --wait` *(convention)*. Repeating tasks can start recurring agent jobs.
9. **A log convention** in the agent guide: where agents write work logs and results (a `Log` section under
   the task's description, or a linked note), so memory stays tidy.

## Direct edits to the markdown files

- **No locks**: other programs (editors, agents, scripts, sync tools) don't honour them, and OS locks differ
  per platform and in synced folders. Instead, no write is ever lost:
  1. everything through the core (app, CLI, MCP) is atomic (lock file + compare-and-swap, R-3.3.5, R-3.3.7)
     and re-applies its op on the current text, so a direct edit in between is never overwritten by the core;
  2. the watcher records every outside write with before/after content (`external`, or the agent with
     `allmend watch --as agent:<name>`), so anything overwritten is in history and can be restored;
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
tasks (`allmend ls "assign:agent:claude is:open"`), attribution (`allmend watch --as agent:<name>`),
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
| 3 | Conditional claim (local, and server-confirmed when a server is set), claim modes, instances, release and stale; `allmend claim/next/release`; MCP | ~2.5 h |
| 4 | The decision handoff: Outcome on completion, `[[` in the outcome, resolved links in `get_task`; guide | ~1.5 h |
| 5 | Overwrite detection in the Changes feed; the agent guide's state-vs-content rule and log convention | ~1 h |
| 6 | Review mode; triggers (`next --wait`, event stream) — with app sync | later |

**App sync is built** (2026-12-23, docs/proposals/app-sync.md "Built"), so step 6 can be planned:
an agent's changes reach the app on every device as the agent's (a device vouches for its local
agents, R-3.9.14; remote MCP sessions are agents already), the app's "Take this" is confirmed by the
server (R-3.4.30, R-3.6.70), and the vault's event stream (`GET /vaults/{id}/events`, R-3.9.7)
is what `next --wait` would listen on. Not built by app sync: `next --wait`, review mode and the
"Unreviewed" badge.

## Q-a. Answers

All of the above is the product owner's agreement in conversation, 2026-11-27 (quotes in the request).

## Built

### Step 1 (2026-11-29): nested subtasks in lists, "Assigned to", assignee identities

- **Core:** query hits and rows carry each task's `parent`, `depth`, `progress` (closed direct
  subtasks of how many) and, on hits, its `subtasks` and `assignees`; the index keeps each note's
  task tree (SPEC R-3.2.32, R-3.2.33). `query_tasks(query, status?, assign?)` takes the "Assigned
  to" choice as an `assign:` term; the op `complete_subtasks` completes every open subtask in one
  change (R-3.10.28). Bridges: `core_query_tasks` `assign`, the web binding's third argument.
- **MCP and CLI:** `query_tasks` hits name the tree and assignees; `allmend ls` shows
  `assign:` terms, `subtasks 1/3` and `in: <parent>` (R-3.3.57, R-3.3.77). No CLI `ls --tree`
  (follow-up if wanted).
- **App:** every task list nests subtasks under their parents (indent, guide line, smaller text,
  "2/3", chevron, folds remembered per list per device, long lists start folded), a breadcrumb for
  a subtask shown alone, "Complete all subtasks" in the "…" menu, Left/Right, an ARIA tree, drag
  that never drops a parent into its own subtree, nested print (R-3.6.67); "Assigned to" beside
  To do · Done · All, agents marked (R-3.6.68). Search's hits stay ranked, not nested.
- **Guide:** version 7, "Working with people" adds agents in saved views and the app's filter and
  the task tree in `ls` and `query_tasks`.
- **Decision:** docs/decisions/2026-11-29-task-lists-are-an-aria-tree-and-the-index-keeps-each-note-s-.md.
- **Assumed (2026-11-29, not confirmed):** progress counts closed (done and cancelled) direct
  subtasks; a list of more than 200 rows starts folded; no "Me" while the device has no handle;
  "Assigned to" shows only once someone in the vault is assigned (or a choice is on); a task
  added while the list is narrowed to an assignee is not assigned to them.

### Step 2 (2026-11-29): `@blocked-by`, derived blocked, "Blocked by / Blocks", `get_task` with blockers

- **Format and core:** `@blocked-by(<task id>)` is a known, repeatable token after `@assign`
  (R-3.1.16, R-3.1.18, R-3.1.70), a set in the merge (R-3.4.7); its values count as taken ids
  (R-3.1.42). Lint warns `unknown-blocker` and `blocker-cycle` (R-3.1.54, R-3.1.55; cycles found
  with an iterative Tarjan). The index keeps each task's blocker ids and the reverse edges;
  blocked is worked out at query time, one lookup per edge (R-3.2.34), cache layout 7.
  Ops `add_blocker` (gives the blocker an `@id` on demand) and `remove_blocker`
  (R-3.10.29); rows carry `blocked` and `blocked_by`, the detail `blocks`.
- **Blocked is its own state, not a status** (the summary's item 4 said "`status:blocked`"; since
  statuses became renameable vault config, R-3.1.65, that can't mean a status name any more):
  `is:blocked` / `-is:blocked` in the query language, never written, never `status_name`;
  `status:` terms stay as R-3.2.30 says (R-3.2.4, R-3.2.34). Earlier examples
  (`assign:agent:claude -status:blocked`) now read `-is:blocked`.
- **MCP and CLI:** `update_task` `add_blocked_by` / `remove_blocked_by`; `get_task` `blocked`,
  `blocked_by` (id, state open/done/cancelled/missing, title, place) and `blocks`; hits carry
  `blocked` and `blocked_by`; `allmend edit --blocked-by / --unblock`, `show` lists "blocked by"
  and "blocks", `ls` marks `is:blocked` (R-3.3.45, R-3.3.57, R-3.3.78).
- **App:** the row's "Blocked by …" chip beside the status chip; the detail panel's "Blocked by"
  (states, links, remove, missing ones), "Add blocker…" (a task search, combobox) and "Blocks"
  (R-3.6.69); catalogues in all 12 locales.
- **Guide:** version 9, "Working with people" adds blockers (and the decision request marks the
  asking task blocked by the question); nothing of claims, Outcome or overwrite detection.
- **Decision:** docs/decisions/2026-11-29-blocked-is-a-state-worked-out-from-blocked-by-never-a-status.md.
- **Assumed (2026-11-29, not confirmed):** blocked is its own state found with `is:blocked`, not
  the vault's "Blocked" status; a cancelled blocker blocks no more than a done one; a missing
  blocker (unknown id, deleted, another vault's) blocks nothing, lint warns, the app shows it
  missing; a cycle blocks its open tasks, lint warns, the ops still write one.

### Step 3 (2026-11-29): the conditional claim, modes, instances, release, stale, next

- **Core:** `ops::decide_claim` / `decide_release` (pure) and `claim_task` / `release_task` (the
  line's edit); `Session::claim` / `release` decide under the vault's write lock on the note's
  current text (`Vault::write_claim`), again on every retry, so one claim wins of any number in
  one folder; history's records carry a claim note with the instance (R-3.3.9, R-3.3.79);
  `Session::hold` (who holds a task, stale from history), `next_task` (Today's order). Config:
  `claim_status`, `claim_stale_minutes`, `[agents.<name>] claim` (R-3.3.4). Rows carry `hold`,
  apply results `held_before`; ops `claim_task`, `release_claim` (R-3.10.30).
- **Sync:** `SyncClient::confirmed`: pull, claim, push that file at once; a server refusal puts the
  claim back, pulls and decides again; offline it is refused (R-3.4.30).
- **MCP and CLI:** `claim_task`, `release_task`; `allmend claim`, `release`, `next --for
  [--claim]`, `--instance`, `allmend mcp --instance`; exit 7 for a refusal (R-3.3.53,
  R-3.3.79); remote MCP sessions are instances, and the server reads no mode from the file
  (R-3.13.8; a mode on the agent token is a follow-up).
- **App:** the "Taken by" and "Stale" chips, "Take this" and "Release claim", the "moved
  underneath" notice with Undo (R-3.6.70); local until app sync.
- **Guide:** version 10, "Working with people" adds claiming, `next --claim`, modes, instances
  and releasing.
- **Decision:** docs/decisions/2026-11-29-a-claim-is-one-compare-and-swap-re-checked-under-the-lock-an.md.
- **Assumed (2026-11-29, not confirmed):** the claim status is the vault's first status unless
  `claim_status` names another, and with `statuses = []` a claim only assigns; `claim_stale_minutes`
  (120) sets the stale time; a done, cancelled or blocked task, or one with any other status
  (a hand-set "Blocked" too), needs `force`, which never takes a held task or widens a mode; a
  person releases any claim, an agent only its own; a release with a server is confirmed and
  refused offline; the app's "Take this" assigns nobody (no handle locally).
- **Follow-ups:** a claim mode on agent tokens (owners, server side); app sync (then the app's
  claims are server-confirmed); `next --wait` (step 6).

### Steps 4 and 5 (2026-11-29): the decision handoff (Outcome) and overwrite detection

- **Format and core (step 4):** a task's Outcome is a description line `Outcome: <text>`
  (R-3.1.71, 01 "Structure"): found among the description lines (first one, outside code, the
  English marker, case-sensitive), written as one line after the description above the first
  subtask, an existing one replaced; checked to read back (property test: round trip, other
  tasks unchanged, minimal edit). `complete` takes `outcome`, written in the same change
  (R-3.10.31). Rows carry `blocking`; `TaskDetail` carries `outcome` and `answers` (each
  resolving blocker's Outcome, ticked options and linked notes, a note's text up to 4 KiB).
  Backlinks already named the task whose Outcome links a note (a test pins it).
- **MCP and CLI (step 4):** `complete_task` `outcome`; `get_task` gives each blocker's
  `outcome`, `ticked`, `notes`, and the task's own `outcome`; `allmend done --outcome`,
  `show` prints the answer under each `blocked by:` (R-3.3.80).
- **App (step 4):** the "What was decided?" dialog on completing a task an open task waits on
  (row, `x`, query blocks, the editor's checkbox): pre-filled with the ticked options or the
  existing Outcome, `[[` note suggestions (combobox), Cancel, Skip, Complete; the detail panel's
  "Blocked by" shows each blocker's Outcome, choice and notes (R-3.6.71).
- **Core (step 5):** overwrite detection over history (R-3.3.81): an `external` or agent write
  that removed lines another author's change of the last `overwrite_minutes` (10) added, put
  down by line multisets (linear; a 50 000-line test) and confirmed by the merge (a write that
  kept the change in another form is none); never the writer's own text, `system`'s or a
  create. `restore(change)` merges the replaced edit back onto the current text, keeping both
  (R-3.10.32); `ChangeEntry.overwrote` `{changes, restored}`. Bridges: `core_restore`, the web
  binding's `restore`.
- **App (step 5):** the Changes entry's band "Claude (agent)'s write replaced a change by This
  app from 14:02." with Restore, then "Restored" (R-3.6.72).
- **Guide:** version 11, "Working with people": the handoff (options ending in `Other: …`, the
  Outcome, reading the answer in `show`/`get_task`, `done --outcome`), the state-vs-content rule,
  re-reading before a whole-file write (the flag), and the work log convention (`Log:` with one
  bullet per entry, or a linked note).
- **Decision:** docs/decisions/2026-11-29-overwrite-detection-compares-line-multisets-of-versions-hist.md.
- **Assumed (2026-11-29, not confirmed):** the Outcome is a description line, one line; one
  Outcome per task (completing again replaces it, completing without one keeps it); no dialog in
  MCP/CLI (an `outcome` field); Skip completes without one, Cancel/Escape completes nothing; the
  dialog asks only when an open task waits; the field starts with the existing Outcome, else the
  ticked options joined by "; "; a linked note's text is given up to 4 KiB; "few minutes" is 10
  (`overwrite_minutes`, 0 = off).
