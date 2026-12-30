---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "Everything before app sync (agents in the app, notes round, version history, procedures, insights, scorecards) → publishing pass → first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

Earlier history: .agents/HISTORY.md and docs/history.md. 2026-12-21 to 12-23: app-sync (tasks
01–25) and review-answers-2026-12-21 (01–09) built. 2026-12-25 the owner answered the assumptions
(a16addf: 164 confirmed, eleven changes). Those changes were built as app-sync/26–46 and committed
through a397254, with the follow-ups the builders found (41–46). The proposal is back to built. The
review loop is clean (181/181 pairs current), and on 2026-12-26 the gate, e2e web, e2e desktop,
smoke, bundles and the AppImage start were all green. Bugs found on the way, each fixed with a
regression test:
- the operator role lost to a same-second account (28de9c8); Keep theirs on a lost @id (24ed1eb);
- the harness's readiness checks, and three test races (dea7033, 858068a, 6220bcb).
Nothing pushed (the owner pushes).
2026-12-26: deploy/self-host.sh (make self-host PORT=N; --data-dir DIR, compose.data-dir.yml), tested
in the gate, real Podman runs ready; scripts/clean-target.sh (make clean-stale) frees unused build output.
2026-12-26 owner's iPhone/iPad feedback: docs/proposals/open-vaults-and-unknown-projects.md (tasks
01-07: unknown #project asks, every way in to a vault, web New vault, 16px fields, the vault's name,
Invite..., print on iPad) built; gate, e2e web+desktop, smoke, bundles, AppImage green 20:27.
CI green again 12-26 23:17 (run 52017987010, 8399d3c): npm needs <prefix>/lib, Windows ACL file per call.
2026-12-27 web-app-updates (owner: web app finds a new version, bar without close → Restart, Settings version +
Check now; desktop keeps its updater, mobile the stores) built, review 181/181, all green 02:22; 1 assumed (bare @project).
0.2.0 = app sync + web, mobile 0.3.0 (decision 2026-12-26-0-2-0-…); 12-28: 0.2.0 committed (keyring 3 -> OsKeychain for RUSTSEC-2026-0724); 12-30: image stages raced on the registry cache (sharing=locked); then zbus 6.11.1 (RUSTSEC-2026-0740) and GC error filters per case; then CI's 3 macOS jobs -> one `macos` job (runners short); v0.2.0 on that, old draft to delete.
2026-12-26 the owner confirmed A161–A229 as built (decision 2026-12-26-the-owner-confirms-…).
Next only when the owner says: A111–A113 (need real devices), the retro (docs/proposals/retro-2026-12-23.md
§Q1–3), then the roadmap (STATUS.md: mobile is 0.3.0).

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
- The release push, the CLA and the release itself are the owner's.

## Queue (estimates from the proposals; each step fully verified and committed)

| # | Step | Est. | Where |
|---|---|---|---|
| | 0.2.0 = app sync + web app + self-hosting (owner 2026-12-26, decision 2026-12-26-0-2-0-is-app-sync-…); 0.3.0 = Android + iOS/iPadOS | | |

## Other sessions (owner, 2026-12-11)

- A Mac-based Claude session works on the macOS and, soon, iOS ports. This session leaves their
  areas to it (macOS/iOS-specific code and config under app/src-tauri, any iOS project files),
  changes shared files (Makefile, CI, SPEC, units.json) only in small separate edits, and checks
  `discipline work --list` and `git log` for its branch before touching anything platform-specific.

## Open for the owner (none blocking; report at check-in)

- Every assumption up to 2026-12-08 confirmed by the owner ("agree to all assumptions"; decision
  2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08). `discipline assumptions` is
  empty; new assumptions are listed here again.
- A228 and A229 (2026-12-11, R-3.6.166, R-3.10.53) confirmed by the owner 2026-12-26 with A161–A229.
- Answered by the owner 2026-12-11 (app-ui-tasks#3): no task without a title; with only a description the title is marked (decision 2026-12-11-a-task-needs-a-title-saving-with-only-a-description-marks-th).
- 23 review questions (incl. Q app-shell#7: real agent CLIs in CI) (`discipline review questions`),
  each with its recommendation; not assumptions, nothing built on them.
- Not tracked elsewhere: touch-row actions; `[[Note\|text]]` in cells; `create_task` fields, typed
  `@blocked-by`; in-app duplicate-id fix; claim modes on tokens; native reads (de/fi headings); column-0
  lazy description vs Outcome; handoff follow-ups; app sync's 13. Unverified on real machines: Docker Desktop lock (R-3.3.7), Windows Give line. Rig row in Connect's sandbox choices once Rig has `mounts:`/`mcp:`.
- Owner's open suggestion (not built): `[[` suggestions rank title matches before text matches (R-3.2.24 is path order).

## In progress
nothing
## State

- History rewritten 2026-12-04 (all hashes changed): last commits = colour schemes + performance phase 3, performance phases 1–2; origin/main still the old c24fdc3 until the owner's force-push. Agent worktrees and their branches removed (all merged; kept in the backup bundle). Review snapshot refs reaching the old file deleted (52; 26 kept).
