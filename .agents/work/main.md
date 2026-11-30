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

- Committed 2026-11-29/30: d0b86fd (rename), 2f94798 (agents 0+1), 1e1542a (one search field),
  ca9c3a9 (CLI note/file commands), Connect step (see git log, 00:06). Open for the owner: Q
  app-shell#7 (real agent CLIs in CI: licence/supply chain; recommend Claude Code + Copilot CLI
  only, pinned). NOW: agents step 4, Agents page part 1: BUILT (gate green; R-3.3.88, R-3.6.82–84,
  R-3.10.33; 5 assumptions marked 2026-11-30; screenshots looked at). Also fixed: the note title
  squeezed at 390 px (.note__bar wraps; CSS test + e2e shown to fail without). Review 1: 21 fixed,
  3 units left; Qs vault-core-session#2 (agent names fold case, incl. claim-mode lookup) +
  app-ui-editor#5 (handles on clashing filter labels, collated) BUILT as assumed 2026-11-30 (gate
  green). Review 2: 5 fixed, 173/173 current. Checks: gate + web e2e green; DESKTOP e2e FAILED
  (agentsPage): ROOT CAUSE the watcher (vault/watch.rs check_paths → record_external) emits only
  changes it records itself, so writes by the CLI / `allmend mcp` (their own processes, history
  already recorded) are never re-read by the running app. Agent fixing (watcher reports all, take_in
  filters by hash; tests fail without): built (watch.rs, session/mod.rs, src-tauri core.rs, vault
  tests, decision the-watcher-reports-what-changed-on-disk): DONE, gate green, tests fail without;
  also fixed the watcher's busy loop on its own reads (notify Access events). Review: 5 fixed,
  173/173 current. NOW: full checks (c25 logs in scratchpad); commit.
- Then: 5 Give this to an agent + context packs (no LLM of ours) → 7 mount spike
  (BYO sandbox) → 6 activity core → context packs part 2 → 8 Agents page 2 → 9 e2e/screens → TEST
  BUILD 3c → friendlier linking (its step 1: today's `[[` suggestions miss tasks without @id,
  session/mod.rs:823; a same-titled note may link the first one, R-3.1.49) → LikeC4 → version
  history → procedures → insights → scorecards → publishing pass. Every step fully verified.
  Stop ~Thu evening (queue given 21:44). Protocol: backlog (after real-user testing).
- REPORT at the owner's next check-in: decided on their behalf: Wayland `--gui`, CLI token out of
  the vault (publishing pass), deb/rpm put `allmend` in /usr/bin; `--as` records presence. Open,
  not blocking: the 60 choices; launch plan's 3 Qs (private/); crate rename (publishing pass).

## State

- Verified since f96482b: 3a files in the tree (00:48), 3b tables = test build 2 (03:40), 4.1
  subtasks + Assigned to (05:42), 4.2 blockers (07:49), 4.3 claims (11:08). Built and reviewed:
  4.4 Outcome + 4.5 overwrite detection, the projects change (decision 2026-11-29-the-sidebar-lists-
  active-projects-…), the narrow-row lost-click fix, and the review-question builds. Details:
  HISTORY.md and the decisions.
- Proposals written this round: app-sync.md, rename-to-allmend.md. Naming history: the old naming
  decision's "Reconsidered" section.
