---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "Everything before app sync (agents in the app, notes round, LikeC4, version history, procedures, insights, scorecards) → publishing pass → first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

The session moved to another computer on 2026-11-30 after step 7 (commit a320ad8; the owner pushes from their own machine, the sandbox has no GitHub key). Set up
the machine first (.agents/ENVIRONMENT.md "Setting up on another computer"), run `make check`, then
continue with **agents step 6, the activity core** (docs/proposals/agents-in-the-app.md §6, step 6).

**How to work (product owner, standing; details in .agents/USER.md and WORKING.md):**
- Autonomous: work through the queue below without waiting. Commit at verified points on `main` as
  `Wille Faler <wfaler@chaordic.io>`, no attribution line; push only when the owner says so.
- Verified point = review loop until clean (standing permission) → `make check` → `make app-e2e-web`,
  `make app-e2e-desktop`, `make smoke`, `make bundles` → the AppImage starts on an empty folder
  (`APPIMAGE_EXTRACT_AND_RUN=1 timeout 20 xvfb-run -a target/release/bundle/appimage/Allmend_0.1.0_amd64.AppImage <emptydir>`
  exits 124 and creates `.allmend`, `AGENTS.md`, `Inbox.md`, `views`).
- A blocking product question takes the recommended answer, marked `(assumed <date>, not confirmed)`
  in the spec and reported; tell the owner what was decided for them when they are at the keyboard.
- Status and ETAs: as a table. Correctness over speed. No data loss, ever.
- **The only stop point:** before app sync ("We stop before the sync server, that is your only
  point to stop working, unless I say otherwise"). The release push, the CLA and the release itself
  are the owner's, later.

## Queue to the stop point (estimates from the proposals; each step fully verified and committed)

| # | Step | Est. | Where |
|---|---|---|---|
| 1 | Agents step 6: activity core (events, cache, task-aware Changes wording) | 4 h | proposals/agents-in-the-app.md |
| 2 | Context packs L1 + L2: read log in `allmend mcp`, similar-task suggestions, "Forget what agents read", timeline events (packs are text + links: decision 2026-11-30-a-context-pack-is-text-and-links-…) | 4.5 h | proposals/context-packs.md §6 |
| 3 | Agents step 8: Agents page part 2 (today/week, timeline, 7-day bars, live updates, setup help) | 3.5 h | agents-in-the-app.md |
| 4 | Agents step 9: e2e journeys, screenshots, then TEST BUILD 3c, commit | 4.5 h | |
| 5 | Friendlier linking (its step 1: `[[` suggestions miss tasks without @id, session/mod.rs `suggest`; a same-titled note may link the first one, R-3.1.49) | 9.5 h | proposals/friendlier-linking.md |
| 6 | Notes round: templates, "Today's note", note embeds, outline panel, bookmarks, KaTeX math, tabs + split view (proposal to write first) | 23 h | decision 2026-11-30-first-release-adds-templates-… |
| 7 | LikeC4 diagrams in notes (proposal to write first) | 8 h | |
| 8 | Version history + retention, then TEST BUILD 4 | 15.5 h | proposals/version-history.md |
| 9 | Procedures | 12.5 h | proposals/procedures.md |
| 10 | Insights | 15 h | proposals/insights.md |
| 11 | Agent scorecards, then TEST BUILD 5 | 13.5 h | proposals/agent-scorecards.md |
| 12 | Publishing pass: history scan, LICENSE AGPL-3.0-or-later + headers + crate metadata, licence checks, trademark notice, CONTRIBUTING, README final pitch (decision 2026-11-30-the-pitch-…), release notes, CLI token out of the vault, crate rename decision → prepare 0.1.0 locally, final test build | 7 h | |
| | **STOP** before app sync | ~120 h | |

README: each step updates it for what it built (claims only what exists).

## Open for the owner (none blocking; report at check-in)

- 23 review questions (`discipline review questions`) and 69 assumptions (`discipline assumptions`),
  each with its recommendation. Recent ones: context packs (2026-11-30), the Give dialog's Add check,
  step 7's Q-7.1 warn not block / Q-7.2 check offered not required / Q-7.3 synchronized shares named
  unsupported / no MCP check tool; the lease lock's timings (10 s lease, 1 s renewal).
- Two product decisions made by an agent alone, to confirm (`discipline check` warns): context-packs-are-assembled-… (partly superseded), the-sidebar-s-projects-filter-is-a-menu-button.
- Q app-shell#7: real agent CLIs in CI (recommended: Claude Code + Copilot CLI only, pinned).
- Not tracked elsewhere: touch-screen row actions (recommend selected row only); `[[Note\|text]]` in
  table cells; `create_task` fields and a typed `@blocked-by` unchecked; an in-app fix for duplicate
  ids; claim modes on agent tokens (server); native reads (de "Abhängige Aufgaben", "Stockt",
  "Übernehmen", "in: <parent>", fi blocker headings); a column-0 lazy first description line still
  refuses an Outcome; handoff follow-ups (single-choice, tick-to-answer); app sync's 13; the launch
  plan's 3 (private/launch.md).
- Unverified on real machines: Docker Desktop (macOS, Windows/WSL 2) lock and change behaviour
  (docs/spikes/2026-11-30-sandbox-mounts.md); the Windows terminal line for Claude Code in Give.
- Decided on the owner's behalf earlier (told 2026-11-30): Wayland `--gui`; CLI token out of the
  vault (publishing pass); deb/rpm put `allmend` in /usr/bin; `--as` records presence.

## In progress

nothing

## State

- Last commits: a320ad8 (agents step 7, BYO sandbox), c253608 (agents step 5), 4fcea09,
  8b541ee, ca9c3a9, 1e1542a, 2f94798, d0b86fd. History: .agents/HISTORY.md.
- Review: 173/173 unit-lens pairs current, 0 open findings.
