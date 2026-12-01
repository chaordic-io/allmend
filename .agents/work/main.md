---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "Everything before app sync (agents in the app, notes round, LikeC4, version history, procedures, insights, scorecards) → publishing pass → first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

Moved to another computer on 2026-11-30 after step 7 (a320ad8); machine set up (ENVIRONMENT.md
"Setting up on another computer", incl. the RUSTUP_TOOLCHAIN trap) and Rust moved to 1.100.1 (owner).
Test build 3c, friendlier linking, the notes round and version history (TEST BUILD 4) committed
(verified 2026-12-01). Next: **procedures** (queue row 9, proposals/procedures.md). LikeC4 parked for the owner (its §Q1: 82 npm
packages, one maintainer, 2 BlueOak-1.0.0 licences outside the allow-list; proposals/likec4.md). Owner: macOS Cmd+W (Tauri menu); embeds ≤ 50 notes; §Q of
notes-round.md all assumed. Follow-ups: callouts show raw in previews/embeds; split-pane "Source" wraps.

**How to work (product owner, standing; details in .agents/USER.md and WORKING.md):**
- Autonomous: work through the queue below without waiting. Commit at verified points on `main` as
  `Wille Faler <wfaler@chaordic.io>`, no attribution line; push only when the owner says so.
- Verified point = review loop until clean (standing permission) → `make check` → `make app-e2e-web`,
  `make app-e2e-desktop`, `make smoke`, `make bundles` → the AppImage starts on an empty folder
  (`XDG_CONFIG_HOME=$(mktemp -d) APPIMAGE_EXTRACT_AND_RUN=1 timeout 20 xvfb-run -a target/release/bundle/appimage/Allmend_0.1.0_amd64.AppImage $(mktemp -d)`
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
| 7 | LikeC4 diagrams in notes (proposal to write first) | 8 h | |
| 9 | Procedures | 12.5 h | proposals/procedures.md |
| 10 | Insights | 15 h | proposals/insights.md |
| 11 | Agent scorecards, then TEST BUILD 5 | 13.5 h | proposals/agent-scorecards.md |
| 12 | Publishing pass: history scan, LICENSE AGPL-3.0-or-later + headers + crate metadata, licence checks, trademark notice, CONTRIBUTING, README final pitch (decision 2026-11-30-the-pitch-…), release notes, CLI token out of the vault, crate rename decision → prepare 0.1.0 locally, final test build | 7 h | |
| | **STOP** before app sync | ~120 h | |

README: each step updates it for what it built (claims only what exists).

## Open for the owner (none blocking; report at check-in)

- 23 review questions (incl. Q app-shell#7: real agent CLIs in CI) (`discipline review questions`) and 69 assumptions (`discipline assumptions`),
  each with its recommendation (recent: context packs, step 7's Q-7.1–7.3, the lease timings).
- Two product decisions made by an agent alone, to confirm (`discipline check` warns): context-packs-are-assembled-… (partly superseded), the-sidebar-s-projects-filter-is-a-menu-button.
- New, assumed (2026-11-30): the read log switched off stops only new entries; earlier reads stay
  until pruned or Forget (review question vault-core-session#9, R-3.6.90).
- New, assumed (2026-11-30): an editor task card has "Open note" only (R-3.6.97); a `|` in a web address written into a table cell becomes `%7C`
  (review question delta1#2, R-3.10.38); step 8's timeline place/limit, bar design, help page.
- Not tracked elsewhere: touch-screen row actions (recommend selected row only); `[[Note\|text]]` in
  table cells; `create_task` fields and a typed `@blocked-by` unchecked; an in-app fix for duplicate
  ids; claim modes on agent tokens (server); native reads (de "Abhängige Aufgaben", "Stockt",
  "Übernehmen", "in: <parent>", fi blocker headings); a column-0 lazy first description line still
  refuses an Outcome; handoff follow-ups (single-choice, tick-to-answer); app sync's 13; the launch
  plan's 3 (private/launch.md).
- Unverified on real machines: Docker Desktop (macOS, Windows/WSL 2) lock and change behaviour
  (docs/spikes/2026-11-30-sandbox-mounts.md); the Windows terminal line for Claude Code in Give.

## In progress

nothing

## State

- Last commits: version history (TEST BUILD 4), da3354d (notes round), 14b646e (friendlier linking).
- Review: 173/173 unit-lens pairs current, 0 open findings (after step 6).
