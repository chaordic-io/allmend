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
Then lists → tasks (verified 2026-12-02; owner's answers; macOS Option+Return assumed). Then the publishing pass (verified 2026-12-03; Q1–6, Q12 assumed). Then (2026-12-03) commercial-notes remnants removed, `make setup` + build self-install, empty table rows one line high. Then starts everywhere 12b, then BYO sync 12c (verified 2026-12-03; Dropbox/iCloud/OneDrive/Google Drive from docs only: owner's checklist in spikes/2026-12-03-…). Then 12d link cards (df718fa), then 12e licence line + notices + confirmations and 12h starter templates (one commit, verified 2026-12-03), then 12m context menus + 12g vault menu + 12i/12j resize handles (one commit, verified 2026-12-03), then 12n git-tracked state notice (verified 2026-12-04), then 12k rendering performance (c24fdc3 + phase 3) and 12l colour schemes (one commit, verified 2026-12-04; Lake default by the owner, Q1–7 and the typing budget assumed), then 12f: main's history rewritten without the removed commercial-notes file (2026-12-04, tree unchanged; backup bundle in the git-ignored private folder). then the owner's pre-0.1.0 requests of 2026-12-04 (Lake default, sidebar project rows and open-task counts, Tab under a task, templates out of the graphs, recurrence phrases, right-click menus at the pointer, Add subtask; one commit, verified 2026-12-04 16:36). Then (owner pushed) CI fixes + top-level counts (43bacb7). Then (2026-12-06/07) task comments and notes, the chosen vault everywhere with Close, build-only setup, new things into the chosen vault (one commit, verified 2026-12-07 11:28; HISTORY.md). STOPPED at the stop point: the owner pushes (`git push`), then 0.1.0. Then app sync only when the owner says. Then the ready rule for agents (claim/next/complete only from @start, else @due; one commit, verified 2026-12-07 17:33). Then an agent completes only a task it has claimed (subtasks need their own claim; a parent is refused while another holds an open subtask), the flaky allmend-server process test (handlers before startup, the child's own port), and a second stop signal stops allmend-server at once (one commit, verified 2026-12-07 20:59). Owner's open suggestion (not built): `[[` suggestions rank title matches before text matches (R-3.2.24 is path order).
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
- New, assumed (2026-12-04): all six colour schemes kept (R-3.6.155; Lake the default, owner 2026-12-04); step 12k Q1–7 (decision 2026-12-04-step-12k-owner-questions-taken-as-recommended); typing budget 33/50 (R-3.6.154, review Q app-ui#2). cross-spawn → 7.1 by override from 2026-12-12 (decision 2026-12-04-dompurify-…).
- New, assumed (2026-12-07): completing a parent is refused while anyone else holds an open subtask (review Q vault-core-format#1); a second SIGTERM/SIGINT stops allmend-server at once, exit 130 (review Q vaultd#1, R-3.8.16).
- New, assumed (2026-12-07), claim to complete (owner: "We should require claim for agents."): a subtask needs its own claim (the parent's doesn't cover it); any instance of the agent may complete; force overrides; decision 2026-12-07-an-agent-completes-only-a-task-it-has-claimed.
- New, assumed (2026-12-07), ready rule: people unrestricted; agents' completions refused too (force added to complete); overdue repeats catch up one occurrence at a time; vault zone falls back to the session's (decision 2026-12-07-agents-claim-take-next-and-complete-…).
- New, assumed (2026-12-07), vault menu: the chosen vault applies everywhere and is kept per device; another vault's item switches it; a newly opened vault is chosen; Changes/Agents/Conflicts/Insights span all; quick capture goes to the chosen vault (R-3.6.149; decision 2026-12-07-the-vault-chosen-…). `allmend comment --expected` (review Q vault-cli#1).
- New, assumed (2026-12-06/07), task comments and notes: proposal §Q1–5 (R-3.1.89, R-3.3.123, R-3.10.51); order description, Context:, Log:, Comments:, Outcome:; author is the actor (`app`, `cli`, `agent:<name>`), the app's `app` shown as "You" (R-3.6.162; alternative: a name setting); delete with Undo, no confirmation (R-3.6.163); "Comment…" focuses the panel's box (R-3.6.164); Enter = new line, Ctrl/Cmd+Enter adds; Link a note / New note on every task after Give, picker notes only, `[[` in every capture field (R-3.6.159–161).
- Publishing pass: all Qs answered 2026-12-03 ("your recommendation on all", proposal Q-a) → steps 12e, 12f.
- New, assumed (2026-12-02): lists → tasks 10 build conventions (proposal Built) + macOS Option+Return; visual tables §Q1–9, paste (layout-table HTML pastes as text; text-shown table
  takes plain text), 7 build conventions (proposal Built). PDF search §Q1–7,9 + agent's 2–8 (owner agreed 2–8), capped pages `too-much-text`,
  server MCP description local-only, NCSA for libfuzzer-sys, search bound timed warm; scale benchmarks fail
  under CPU load (1.4x headroom idle: owner's call). Agent models Q1–5 (proposals/agent-models.md), per-token model in server memory,
  client-row names; an undo no longer counts as rework (owner: rec.).

## In progress

- nothing
- Follow-up: test containers of a killed test run are left behind (two from 12-03 removed 12-07 by hand); an automatic reaper must not touch the rig sandboxes' containers on the same engine.
- Watch: Observed once each, not reproduced (16 targeted runs under 16-core load, 3 idle full runs 2520/2520): CaptureDialog.test "speaks the market's language" (vault agent's full run, load 24.6) and NotesTree.test "names the limit as the locale writes it" (loop fixer's related run); both French; suspect one-toast/one-locale timing in full parallel runs; watch for them. Review Q app-ui#3 answered: AppState.target for every new thing.
- Follow-up (security review 12-04, predates): Windows credentials file restricted just after creation; write a temp file with share_mode(0) and rename (decision 2026-11-27-the-cli-credentials-file-… amended).
- Lesson: never symlink node_modules/pkg into worktrees (npm ci through it wiped main's, 12-03 21:56; again 12-06 by an agent whose brief lacked it): say so in every worktree brief.

## State

- History rewritten 2026-12-04 (all hashes changed): last commits = colour schemes + performance phase 3, performance phases 1–2; origin/main still the old c24fdc3 until the owner's force-push. Agent worktrees and their branches removed (all merged; kept in the backup bundle). Review snapshot refs reaching the old file deleted (52; 26 kept).
