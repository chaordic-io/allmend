---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "Everything before app sync (agents in the app, notes round, version history, procedures, insights, scorecards) → publishing pass → first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

Moved to another computer on 2026-11-30 after step 7 (a320ad8); machine set up (ENVIRONMENT.md
"Setting up on another computer", incl. the RUSTUP_TOOLCHAIN trap) and Rust moved to 1.100.1 (owner).
Committed through agent scorecards = TEST BUILD 5 (verified 2026-12-01; §Q1–6 and review Qs assumed).
Then model in agent identity (verified 2026-12-02; Q1–5 + 2 review Qs assumed), then PDF search (verified
2026-12-02; always on per owner), then visual table editing (verified 2026-12-02; §Q1–9 + 2 paste Qs assumed).
Then lists → tasks (verified 2026-12-02; owner's answers; macOS Option+Return assumed). Then the publishing pass (verified 2026-12-03; Q1–6, Q12 assumed). Then (2026-12-03) business-model remnants removed, `make setup` + build self-install, empty table rows one line high. Then starts everywhere 12b, then BYO sync 12c (verified 2026-12-03; Dropbox/iCloud/OneDrive/Google Drive from docs only: owner's checklist in spikes/2026-12-03-…). Then 12d link cards (df718fa), then 12e licence line + notices + confirmations and 12h starter templates (one commit, verified 2026-12-03), then 12m context menus + 12g vault menu + 12i/12j resize handles (one commit, verified 2026-12-03), then 12n git-tracked state notice (verified 2026-12-04). Then commercial notes removed from tracked files (owner 2026-12-03; not committed yet). STOPPED at the stop point: before app sync.
Next only when the owner says: owner's Qs below, then app sync (proposals/app-sync.md); owner 12-03: 0.1.0 = desktop + BYO-sync safety, 0.2.0 = mobile + app sync (decision 2026-12-03-release-plan-…). LikeC4 dropped (owner 2026-12-01: Mermaid's C4
diagrams instead; decision). Cmd+W built (macOS unverified: menu, labels); embeds ≤ 50 notes; §Q of
notes-round.md assumed. Follow-ups: callouts raw in previews; split-pane "Source" wraps.

**How to work (product owner, standing; details in .agents/USER.md and WORKING.md):**
- Autonomous: work through the queue below without waiting. Commit at verified points on `main` as
  `Wille Faler <wfaler@chaordic.io>`, no attribution line; push only when the owner says so.
- Verified point = review loop until clean (standing permission) → `make check` → `make app-e2e-web`,
  `make app-e2e-desktop`, `make smoke`, `make bundles` → the AppImage starts on an empty folder
  (`XDG_CONFIG_HOME=$(mktemp -d) APPIMAGE_EXTRACT_AND_RUN=1 timeout 20 xvfb-run -a target/release/bundle/appimage/Allmend_0.1.0_amd64.AppImage $(mktemp -d)`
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
| 12c | Bring your own sync, made safe (owner 2026-12-03: in 0.1.0; §Q1–3 open, recs) | ~1.5 days | proposals/bring-your-own-sync.md |
| 12f | Q8 + history: rewrite history without business-model.md, delete 6 refs/review/trees snapshots, reflog expire, gc; owner force-pushes main | ~1 h | proposals/publishing-pass.md Q-a |
| 12l | Colour schemes (owner 2026-12-03 "agree to all"): refreshed default (distinct sidebar surface, hierarchy, accent bar; Meadow green default), schemes Meadow/Lake/Slate/Heather/Clay/High contrast × light/dark/system as token data, contrast tests per scheme, fixed colours distinct; real-app screenshots for the owner to pick BEFORE finishing | ~1 day | before 12k |
| 12k | Rendering performance pass, COMPREHENSIVE (owner 2026-12-03: "do the comprehensive version"): every place and interactive component measured (release build, desktop + web, large vault), every interaction over budget fixed, budgets enforced in the slow suites; first known: task-row highlight (no React.memo: selection re-renders every row), view/filter switches; absorbs 12i/12j fluency; also root-cause the load-flaky LocalGraph findByRole + TaskSection 5 s timeout tests (seen 12-03 at load ~20) and LocalGraph.timing "300 nodes within 200 ms" (1.9 s in a parallel run) and TaskList "carries its link too" act warning (failed gate 12-03 16:35; settle added by pattern, not reproduced in 40 runs); user-visible delay changes asked first | ~2–2.5 days | after 12h |
| | **STOP**: then 0.2.0 = Android + iOS/iPadOS + app sync (decision 2026-12-03-release-plan-…) | | |

## Open for the owner (none blocking; report at check-in)

- 23 review questions (incl. Q app-shell#7: real agent CLIs in CI) (`discipline review questions`) and 69 assumptions (`discipline assumptions`),
  each with its recommendation (recent: context packs, step 7's Q-7.1–7.3, the lease timings); agent-made product decisions to confirm: `discipline check`.
- New, assumed (2026-11-30): an editor task card has "Open note" only (R-3.6.97); a `|` in a web address written into a table cell becomes `%7C`
  (review question delta1#2, R-3.10.38); step 8's timeline place/limit, bar design, help page.
- Not tracked elsewhere: touch-row actions; `[[Note\|text]]` in cells; `create_task` fields, typed
  `@blocked-by`; in-app duplicate-id fix; claim modes on tokens; native reads (de/fi headings); column-0
  lazy description vs Outcome; handoff follow-ups; app sync's 13. Unverified on real machines: Docker Desktop lock (R-3.3.7), Windows Give line. Rig row in Connect's sandbox choices once Rig has `mounts:`/`mcp:`.
- New, assumed (2026-12-01): a closed editor's kept text is saved first (R-3.6.109); Cmd+W keeps the window open when notes can't be saved (R-3.6.107); the subtask rule core-wide, Done, limits, chips (R-3.2.41, its decision); toolbar
  outline 1–4 and split-pane Cmd+W (decision 2026-12-01-the-outline-is-in-the-formatting-toolbar-…).
- Publishing pass: all Qs answered 2026-12-03 ("your recommendation on all", proposal Q-a) → steps 12e, 12f.
- New, assumed (2026-12-02): lists → tasks 10 build conventions (proposal Built) + macOS Option+Return; visual tables §Q1–9, paste (layout-table HTML pastes as text; text-shown table
  takes plain text), 7 build conventions (proposal Built). PDF search §Q1–7,9 + agent's 2–8 (owner agreed 2–8), capped pages `too-much-text`,
  server MCP description local-only, NCSA for libfuzzer-sys, search bound timed warm; scale benchmarks fail
  under CPU load (1.4x headroom idle: owner's call). Agent models Q1–5 (proposals/agent-models.md), per-token model in server memory,
  client-row names; an undo no longer counts as rework (owner: rec.).

## In progress

- 12l colour schemes: agent in a worktree (base 7bbb58d); phase 1 done: screenshots at https://claude.ai/artifact/QmWDNHuyRhP5UNcBi9itbW; WAITING for the owner to pick the default (Meadow recommended) and drop any; then phase 2.
- Lesson: never symlink node_modules/pkg into worktrees (npm ci through it wiped main's, 12-03 21:56).
- 12k phases 1+2 COMMITTED 12-04 06:20 (verified: check, web 201, desktop 112, smoke, bundles, bundle-smoke, AppImage). Still over budget: big-list view/filter switches, ticks (Q5), desktop detail panel 100 ms, typing bursts → phase 3 after owner Qs 1–7. cross-spawn 7.1 override from 12-12 (decision 12-04).
- Then final review/verify/commit; then 12f.

## State

- Last commits: df718fa link cards, 35a0964 BYO sync, 2296cfa starts everywhere, 182c81c make setup + cleanup, 1d6ff1b publishing pass; origin/main = 6a1cb0d.
