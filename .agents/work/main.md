---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "People + agents done → test build 3; rename to Allmend → test build 3b; publishing pass; first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

AUTONOMOUS (product owner 2026-11-29): I make the builds and COMMIT at verified points on main as
`Wille Faler <wfaler@chaordic.io>`, no attribution line, never push (WORKING.md "Git"); no holds;
blocking decisions take my recommendation; tell the owner what I decided and committed when they
check in. STOP POINT (owner 2026-11-29): "We stop before the sync server, that is your only point to
stop working, unless I say otherwise." Work on through insights; don't start app sync. Last commit: d0b86fd (test build 3b, the rename, committed by me as the owner 2026-11-29 17:27). Renamed to **Allmend** by decision
2026-11-29-the-product-is-renamed-to-allmend (CLI `allmend`, server `allmend-server`, NO migration
code; plan docs/proposals/rename-to-allmend.md). The rename is built in the tree (uncommitted; see In progress).

Order (product owner 2026-11-29, last word: "Forget about the release push. We can defer that to
later. Likewise CLA. Right now, initial release comes once the work up to sync server is done."):
1. DONE 17:27: rename to Allmend → TEST BUILD 3b → committed d0b86fd.
2. Agents in the app (+ `allmend add --gui`) → test build 3c → commit.
3. LikeC4 → version history (+ retention) → test build → commit.
4. Procedures → insights → test build → commit.
5. Publishing pass (history scan, LICENSE AGPL-3.0-or-later + headers + crate metadata, licence
   checks, trademark notice, CONTRIBUTING, README check, release notes, CLI token out of the vault)
   → prepare 0.1.0 locally. The push, the CLA and the release itself: the owner, later.
README: each step updates it for what it built (claims only what exists); the publishing pass gives
it the final first-release pitch (owner 2026-11-29).
STOP before app sync (owner).

## Open questions for the owner (none blocking)

- `discipline assumptions` and `discipline review questions` (each with its recommendation).
- Not tracked elsewhere: touch-screen row actions (recommend selected row only); `[[Note\|text]]`
  in table cells; `create_task` fields and a typed `@blocked-by` unchecked; an in-app fix for
  duplicate ids; claim modes on agent tokens (server); native reads (de "Abhängige Aufgaben",
  "Stockt", "Übernehmen", "in: <parent>", fi blocker headings); a column-0 lazy first description
  line still refuses an Outcome; handoff follow-ups (single-choice, tick-to-answer); app sync's 13.

## In progress

- Agents in the app steps 0+1 VERIFIED 18:53 (review 173/173; gate 1112 app; e2e web 137, desktop
  67; smoke; bundles: `allmend` in the deb, rpm and AppImage) and committed 2f94798. NOW: one search
  field (agent, brief scratchpad/onesearch-brief.md; built: TreeFilter.tsx, sidebar, 12 catalogues;
  BUILT, gate green, 1132 app; screenshots checked; 2 assumptions: `q` types into the tree filter,
  Enter on a task opens its note line). Review done (4 fixed, 0 open). Gate OK; e2e web: the
  tree-filter journey counted task-list rows too (task lists are trees since 4.1) → scoped to #sidebar.
  NOW: e2e, smoke, bundles again; commit. Queue + ETAs given to the owner 19:18: stop point ~Wed evening.
- Then, in order: ONE SEARCH FIELD (decision 2026-11-29-one-search-field-…; brief
  scratchpad/onesearch-brief.md) → 1b CLI note commands with `--as` (show/write/append/edit/
  rename/move/delete) → 2+3 Connect engine + dialog (incl. "Use in your sandbox") → 4 Agents page 1
  → 5 Give this to an agent → 7 mount spike (BYO sandbox: decision 2026-11-29-sandboxed-agents-mean-
  bring-your-own-…) → 6 activity core → 8 Agents page 2 → 9 e2e/screens → TEST BUILD 3c → commit.
  Every step fully verified (correctness over swiftness).
- REPORT at the owner's next check-in: decided on their behalf: Wayland `--gui`, CLI token out of
  the vault (publishing pass), deb/rpm put `allmend` in /usr/bin (decision 2026-11-29-wayland-…);
  commits: d0b86fd (3b), 2f94798 (agents in the app 0+1). Open, not blocking: the 60 choices; launch plan's 3 Qs (private/); crate
  rename to allmend-* (decide in the publishing pass).
- Proposals WRITTEN: context-packs.md (+5.5 h in agents step 5 → ~8 h; +4.5 h after steps 6/8;
  recommendations taken), agent-scorecards.md (~12 h; after insights; recommendations taken),
  agent-task-protocol.md (~15 h; name + licence are the owner's, with counsel). Recommended to the
  owner: protocol after the first release (asked). Stop point: ~Thu night/Fri morning without the
  protocol, ~Fri evening with it.
- Linking UX: docs/proposals/friendlier-linking.md WRITTEN (accepted, 8 steps ~7.5 h) → right after
  agents in the app, before LikeC4. Its step 1 first: check/fix today's `[[` suggestions (tasks
  without @id left out, session/mod.rs:823; picking a same-titled note may link the first one,
  R-3.1.49 — regression tests). Context packs: no LLM of ours (graph + search +
  history + budget; the agent's model widens it via get_task_context).

## State

- Verified since f96482b: 3a files in the tree (00:48), 3b tables = test build 2 (03:40), 4.1
  subtasks + Assigned to (05:42), 4.2 blockers (07:49), 4.3 claims (11:08). Built and reviewed:
  4.4 Outcome + 4.5 overwrite detection, the projects change (decision 2026-11-29-the-sidebar-lists-
  active-projects-…), the narrow-row lost-click fix, and the review-question builds. Details:
  HISTORY.md and the decisions.
- Proposals written this round: app-sync.md, rename-to-allmend.md. Naming history: the old naming
  decision's "Reconsidered" section.
