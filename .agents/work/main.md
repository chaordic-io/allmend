---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "Everything before app sync (agents in the app, notes round, version history, procedures, insights, scorecards) → publishing pass → first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

Earlier history: .agents/HISTORY.md and docs/history.md. 2026-12-21 to 12-23 (owner: "Build out the
entire sync/web proposal, as intended, to the end running our discipline process."): app-sync
(tasks 01–25) and review-answers-2026-12-21 (01–09) built and committed through 81761bb, proposals
set to built; gate, e2e web 263 / desktop 136 and smoke green 2026-12-23. Nothing pushed (the owner
pushes). Retro written: docs/proposals/retro-2026-12-23.md (status proposal; §Q1–3 are the owner's).
Next only when the owner says: answer the assumptions in docs/assumptions/ (A145 and the Connect /
co-author ones first), accept or change the retro, then the roadmap (STATUS.md: mobile, 0.2.0).

**How to work (product owner, standing; details in .agents/USER.md and WORKING.md):**
- Autonomous: work through the queue below without waiting. Commit at verified points on `main` as
  `Wille Faler <wfaler@chaordic.io>`, no attribution line; push only when the owner says so.
- Batch (owner 2026-12-11): small fixes wait for the next verified point with the work in hand.
- Verified point = review loop until clean (standing permission) → `make check` → `make app-e2e-web`,
  `make app-e2e-desktop`, `make smoke`, `make bundles` → the AppImage starts on an empty folder
  (`XDG_CONFIG_HOME=$(mktemp -d) APPIMAGE_EXTRACT_AND_RUN=1 timeout 20 xvfb-run -a target/release/bundle/appimage/Allmend_*_amd64.AppImage $(mktemp -d)`
  exits 124 and creates `.allmend`, `AGENTS.md`, `Inbox.md`, `views`).
- A blocking product question takes the recommended answer, marked `(assumed <date>, not confirmed)`
  in the spec and reported; tell the owner what was decided for them when they are at the keyboard.
- Status and ETAs: as a table, clock times from `date`. Correctness over speed. No data loss, ever.
- **The only stop point:** before app sync ("We stop before the sync server, that is your only
  point to stop working, unless I say otherwise"). The release push, the CLA and the release itself
  are the owner's, later.

## Queue to the stop point (estimates from the proposals; each step fully verified and committed)

| # | Step | Est. | Where |
|---|---|---|---|
| | **STOP**: then 0.2.0 = Android + iOS/iPadOS + app sync (decision 2026-12-03-release-plan-…) | | |

## Other sessions (owner, 2026-12-11)

- A Mac-based Claude session works on the macOS and, soon, iOS ports. This session leaves their
  areas to it (macOS/iOS-specific code and config under app/src-tauri, any iOS project files),
  changes shared files (Makefile, CI, SPEC, units.json) only in small separate edits, and checks
  `discipline work --list` and `git log` for its branch before touching anything platform-specific.

## Open for the owner (none blocking; report at check-in)

- Every assumption up to 2026-12-08 confirmed by the owner ("agree to all assumptions"; decision
  2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08). `discipline assumptions` is
  empty; new assumptions are listed here again.
- Assumption to confirm (2026-12-11, R-3.6.166): "Linked from" and a task's "mentioned in" show each excerpt as the link card shows a line (links as their text, no `[[…]]`). Options: (a) as built (recommended); (b) the line as written.
- Assumption to confirm (2026-12-11, R-3.10.53): a Decision or Section that would make an indented line after it part of its last step (e.g. undo a setext heading) is refused, nothing written; found by the property test. Options: (a) refuse (recommended; nothing re-indents a line); (b) put the block elsewhere (after that paragraph).
- Answered by the owner 2026-12-11 (app-ui-tasks#3): no task without a title; with only a description the title is marked (decision 2026-12-11-a-task-needs-a-title-saving-with-only-a-description-marks-th).
- 23 review questions (incl. Q app-shell#7: real agent CLIs in CI) (`discipline review questions`),
  each with its recommendation; not assumptions, nothing built on them.
- Not tracked elsewhere: touch-row actions; `[[Note\|text]]` in cells; `create_task` fields, typed
  `@blocked-by`; in-app duplicate-id fix; claim modes on tokens; native reads (de/fi headings); column-0
  lazy description vs Outcome; handoff follow-ups; app sync's 13. Unverified on real machines: Docker Desktop lock (R-3.3.7), Windows Give line. Rig row in Connect's sandbox choices once Rig has `mounts:`/`mcp:`.
- Owner's open suggestion (not built): `[[` suggestions rank title matches before text matches (R-3.2.24 is path order).

## In progress
The owner's 2026-12-25 changes are all built and committed (through 22a5f44). The review loop is clean: run 1 wf_6c88f23b-72f (9 fixed, 2 rejected), run 2 wf_0c32a3e4-e71 (5 fixed: R-3.6.24 wording, agent credit following a rename in sync/attribution.rs and client.rs, the binary copy's credit test, one shared helper), 181/181 pairs current. The fixes are uncommitted. Running: make check (scratchpad gate33.log). Next: commit the review fixes, the slow suites (app-e2e-web, app-e2e-desktop, smoke, bundles, AppImage start), the proposal back to built. Then merge the duplicate assumptions (A175 = A161, A178–180 = A181–183), give the bare markers items, and report.

## State

- History rewritten 2026-12-04 (all hashes changed): last commits = colour schemes + performance phase 3, performance phases 1–2; origin/main still the old c24fdc3 until the owner's force-push. Agent worktrees and their branches removed (all merged; kept in the backup bundle). Review snapshot refs reaching the old file deleted (52; 26 kept).
