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
Then lists → tasks (verified 2026-12-02; owner's answers; macOS Option+Return assumed). Then the publishing pass (verified 2026-12-03; Q1–6, Q12 assumed). Then (2026-12-03) business-model remnants removed, `make setup` + build self-install, empty table rows one line high. Then starts everywhere 12b, then BYO sync 12c (verified 2026-12-03; Dropbox/iCloud/OneDrive/Google Drive from docs only: owner's checklist in spikes/2026-12-03-…). Next: 12d merge, then the 12 queue. Then commercial notes removed from tracked files (owner 2026-12-03; not committed yet). STOPPED at the stop point: before app sync.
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
| 12d | Link hover card: Open in new tab / Open to the side (owner 2026-12-03: "Line it up before 0.1.0"; same labels/rules as the tree menu, R-3.6.107 tabs) | ~1.5 h | spec + app |
| 12e | Owner 2026-12-03 "your recommendation on all": publishing Q9 licence line, Q11 third-party notices; confirm assumed Q1–6, Q12, BYO §Q1–3, review Qs 24–30 (remove markers, decisions) | ~5 h | proposals/publishing-pass.md Q-a |
| 12f | Q8 + history: rewrite history without business-model.md, delete 6 refs/review/trees snapshots, reflog expire, gc; owner force-pushes main | ~1 h | proposals/publishing-pass.md Q-a |
| 12g | Vault menu: Open recent, Open folder… (make a vault, asking first), from the sidebar's vault name (owner 2026-12-03; §Q1–3 asked, recs if no answer) | ~3 h | proposals/vault-menu.md |
| 12h | Starter templates (owner 2026-12-03: 8 incl. 1:1 + Research; before 0.1.0 assumed) | ~0.5 day | proposals/starter-templates.md |
| 12m | Context menus (owner 2026-12-03: native WebKit link menu "makes no sense"): no native menu except in edited text (own Cut/Copy/Paste/Select all + spelling); right-click = our menus: places Open/new tab/side, projects + their actions, Recent + Copy link/Show in tree/Remove, tree and task rows their menus; same on web; menu key/Shift+F10; owner: KEEP every context action we added on purpose (inventory all existing contextmenu handlers first, test each still opens its own menu) | ~2–3 h | after 12d merge |
| 12i | Split divider fluent (owner 2026-12-03 "moves quite sluggishly"): rAF-coalesced moves, rect cached at pointerdown, pointer capture, size observers (local graph) deferred while resizing; frame-time test before/after | ~1.5 h | app/src/shell/layout/Workspace.tsx |
| 12j | Resizable sidebar (owner 2026-12-03): handle on its edge (shared with 12i's divider), 200–480 px/40%, per device, double-click reset, keyboard; middle ellipsis + full-name tooltip, lighter deep indent; right note panel too? (asked) | ~1.5 h | app/src/shell/layout, styles |
| 12l | Colour schemes (owner 2026-12-03 "agree to all"): refreshed default (distinct sidebar surface, hierarchy, accent bar; Meadow green default), schemes Meadow/Lake/Slate/Heather/Clay/High contrast × light/dark/system as token data, contrast tests per scheme, fixed colours distinct; real-app screenshots for the owner to pick BEFORE finishing | ~1 day | before 12k |
| 12k | Rendering performance pass, COMPREHENSIVE (owner 2026-12-03: "do the comprehensive version"): every place and interactive component measured (release build, desktop + web, large vault), every interaction over budget fixed, budgets enforced in the slow suites; first known: task-row highlight (no React.memo: selection re-renders every row), view/filter switches; absorbs 12i/12j fluency; also root-cause the load-flaky LocalGraph findByRole + TaskSection 5 s timeout tests (seen 12-03 at load ~20) and TaskList "carries its link too" act warning (failed gate 12-03 16:35; settle added by pattern, not reproduced in 40 runs); user-visible delay changes asked first | ~2–2.5 days | after 12h |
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

- Worktrees: 12e DONE on worktree-agent-accd6ab8605af6814 (d7e975f, gate passed 3rd run; 2 scale benches failed under load ~10–18: root-cause in 12k); 12h DONE on worktree-agent-a993abda92f59e0a5 (0d51b02; based on 2296cfa: its R-3.1.86, R-3.3.115, R-3.6.141, R-3.10.50 clash with 12c — renumber on merge; e2e only partly run; jscpd ignore added for starter/*). Merge order: 12d commit → 12e → 12h. Then 12m + 12g after 12d's commit; then 12i/12j, 12l (screenshots to owner first), 12k.

## State

- Last commits: publishing pass (2026-12-03), d9601e0 lists → tasks, e9ce7e1 visual table editing, 397af21 PDF contents in search, model in agent identity (2026-12-02), 3114c0f TEST BUILD 5 (agent scorecards), b0a6afe (UX batch), 6ed0071 (insights), f1c0cc4 (people-and-agents list), 685297e (procedures).
- Review: 173/173 unit-lens pairs current, 0 open findings (after step 6).
