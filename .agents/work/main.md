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
Then lists → tasks (verified 2026-12-02; owner's answers; macOS Option+Return assumed). Then the publishing pass (verified 2026-12-03; Q1–6, Q12 assumed). Then (2026-12-03) commercial-notes remnants removed, `make setup` + build self-install, empty table rows one line high. Then starts everywhere 12b, then BYO sync 12c (verified 2026-12-03; Dropbox/iCloud/OneDrive/Google Drive from docs only: owner's checklist in spikes/2026-12-03-…). Then 12d link cards (df718fa), then 12e licence line + notices + confirmations and 12h starter templates (one commit, verified 2026-12-03), then 12m context menus + 12g vault menu + 12i/12j resize handles (one commit, verified 2026-12-03), then 12n git-tracked state notice (verified 2026-12-04), then 12k rendering performance (c24fdc3 + phase 3) and 12l colour schemes (one commit, verified 2026-12-04; Lake default by the owner, Q1–7 and the typing budget assumed), then 12f: main's history rewritten without the removed commercial-notes file (2026-12-04, tree unchanged; backup bundle in the git-ignored private folder). then the owner's pre-0.1.0 requests of 2026-12-04 (Lake default, sidebar project rows and open-task counts, Tab under a task, templates out of the graphs, recurrence phrases, right-click menus at the pointer, Add subtask; one commit, verified 2026-12-04 16:36). Then (owner pushed) CI fixes + top-level counts (43bacb7). Then (2026-12-06/07) task comments and notes, the chosen vault everywhere with Close, build-only setup, new things into the chosen vault (one commit, verified 2026-12-07 11:28; HISTORY.md). STOPPED at the stop point: the owner pushes (`git push`), then 0.1.0. Then app sync only when the owner says. Then the ready rule for agents (claim/next/complete only from @start, else @due; one commit, verified 2026-12-07 17:33). Then an agent completes only a task it has claimed (subtasks need their own claim; a parent is refused while another holds an open subtask), the flaky allmend-server process test (handlers before startup, the child's own port), and a second stop signal stops allmend-server at once (one commit, verified 2026-12-07 20:59). Then (2026-12-08) the owner confirmed every assumption (980ed4f), then the CI fixes: the gate frees the runner's disk, and the Windows credentials read-back takes SDDL's `LA`/`LG` for this computer's own Administrator/Guest (one commit, verified 2026-12-08 11:12; cli-windows confirmed only by CI, no Windows build here). Then (owner's CI log 12:30) cli-windows: every allmend run of the debug build overflowed Windows' 1 MiB main stack; the CLI now runs on an 8 MiB thread (decision 2026-12-08-the-cli-runs-on-a-thread-…; regression test under ulimit -s 1024); one commit aef38ab, verified 2026-12-08 13:28 (Windows confirmed only by CI); then CI's gate reached make scale: budgets reported on CI (ALLMEND_SCALE_BUDGETS=report), enforced here (one commit, verified 2026-12-08 15:04). Then (owner "recommendations") the description box holds only the prose, `[[` suggestions put title matches first and leave out the current note, two load flakes fixed (one commit, verified 2026-12-08 18:21). Then README screenshots (owner "Yes"): docs/images/*.webp, a light/dark hero, a poster linking to allmend.app (live once the site is deployed), "A look around" (one commit, verified 2026-12-08 19:10). Then (owner: "We should support this, likewise, drag and drop reorg in the notes tree… minimal surface") MCP `move_path` + `delete_path` (R-3.3.124–126, CLI `note delete --redirect`, `folder move|delete`), failed folder deletes undo themselves, views/attachments folders refused, folders draggable in the tree (one commit, verified 2026-12-08 23:03; assumptions confirmed by the owner 2026-12-09; open: moving another folder onto `views`, links to tasks in a deleted note). Then (2026-12-09) the owner confirmed the 13 assumptions of 12-08, a server test that a folder move and a redirected delete reach sync clients, and two desktop-driver fixes (reads ask again on WebKitGTK's "Could not parse script result"; a click scrolls into view and checks the element is at its in-view centre, shadow roots included) (one commit, verified 2026-12-09 09:43).
Then (owner 2026-12-11) auto-update for 0.1.1 (R-3.6.168; one commit, verified 2026-12-12 00:29; HISTORY.md), on top of 3cb6fe6 (the Mac session's mac-bundles + release-publish; v0.1.0 draft theirs). Then docs/update-signing-key.md (owner's key setup steps, 2026-12-12). Not pushed. Owner 2026-12-12: created the environment `release` with both TAURI_SIGNING_* secrets (so the generated key is taken as accepted); not verifiable from here (gh not logged in, ssh host key missing). Owner confirmed the env admits only `v*` tags and no repository-level copies remain: general#a1 settled (decision 2026-12-12-the-release-environment-holds-the-update-key-…). Owner published 0.1.0; 0.1.1 prepared (version, notes; verified 2026-12-12 16:55, committed, not pushed). Then CI timing budgets only reported on CI for the TS timing tests too (owner 2026-12-12; verified, committed, not pushed). Owner pushed and tagged v0.1.1 (2026-12-12 20:18; release run 49021406070 green 20:46: sign job signed with the release env key, latest.json step passed, draft made; owner checks the draft has latest.json + 3 .sig, then publishes); Then 0.1.2: task descriptions on request + attachments (verified 2026-12-12 22:27; committed, not pushed; HISTORY.md). Then (2026-12-13, still 0.1.2, owner: unify attach with link-a-note, Todoist-like cards, consistent in CLI/MCP): files and notes attached in the task's Context: list, one Attach menu, Attached cards, MCP add_attachment task + get_task attached, CLI attach --task (verified 2026-12-13 11:29; committed, not pushed). Unexplained once: WebKit "Target crashed" in resizing.e2e.ts in the 10:44 web run; 3/3 alone and the full rerun 11:10 green; watch for it. Open assumptions general#a2 and the review's two (attach.notesFailed toast; × shown without hover). Next: owner pushes, tags v0.1.2 (first real auto-update from 0.1.1); open assumption general#a2. the first real check of the sign job and latest.json is that run. Review 181/181 current; stay on Discipline 0.5.0 (owner).
Next only when the owner says: owner's Qs below, then app sync (proposals/app-sync.md); owner 12-03: 0.1.0 = desktop + BYO-sync safety, 0.2.0 = mobile + app sync (decision 2026-12-03-release-plan-…). LikeC4 dropped (owner 2026-12-01: Mermaid's C4
diagrams instead; decision). Cmd+W built (macOS unverified: menu, labels); embeds ≤ 50 notes; §Q of
notes-round.md assumed. Follow-ups: callouts raw in previews; split-pane "Source" wraps.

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

- nothing (2026-12-13: 0.1.3 with the update offer fix committed, verified 16:17–16:54; local tag v0.1.3 moved to it; owner pushes main and force-pushes the tag, deletes the old 0.1.3 draft. Proposed, waiting on the owner: faster checks (parallel web e2e, cargo-nextest, make -j with timing checks serial, bundles beside e2e; Bazel turned down)
- Owner 2026-12-09 ideas: (1) new-vault templates choice: built and committed 2026-12-10; (2) vault over SSH: owner "A is a no op… C … rolled into and unified with the sync work" -> docs/proposals/app-sync.md §3.19 + §Q23 (SSH as a second SyncTransport, `allmend sync-serve --stdio`). Owner then: "let's forget about SSH. http/https is probably good enough?" -> SSH section reverted. Owner asks (pending answer): self-signed cert accepted with a warning as an exception (proposal §4.5 TOFU pinning vs §Q4); headless CLI sync (`allmend sync`, built); which file types a vault shows/syncs (config: default all, exclude e.g. .java/.rs, or only images, PDFs, markdown).
- Next after the perf commit (owner 2026-12-09: "the main thing here is being able to setup: cli to match a sync folder and setup a remote or local sync server for it. Being able to accept self-hosted/signed certs (with a warning). Being able to filter files that are synced/watched/visible to allmend."): proposal docs/proposals/headless-sync.md being written (agent); owner: "This obviously comes not before, but at the same time/considered in the sync server work." -> designed and built together with app sync, after the stop point is lifted; proposal written: docs/proposals/headless-sync.md (companion of app-sync.md; setup via `allmend login` + pick or create a vault, owner's suggestion; §Q1–12, ~31 h in 9 steps, slotted into app-sync §6); written while the perf chain ran, so it is NOT in the perf commit: commit it with the next verified change.
- Follow-ups (2026-12-08): the lease beat thread syncs every holder's record in turn (lease tests fail under extreme fsync load; product safe: writes refused and retried); index ten_thousand_notes time assert outside `scale_`; web MemoryStorage reopen misses a file written directly (agent note, unconfirmed).
- Follow-up: test containers of a killed test run are left behind (two from 12-03 removed 12-07 by hand); an automatic reaper must not touch the rig sandboxes' containers on the same engine.
- Watch: Observed once each, not reproduced (16 targeted runs under 16-core load, 3 idle full runs 2520/2520): CaptureDialog.test "speaks the market's language" (vault agent's full run, load 24.6) and NotesTree.test "names the limit as the locale writes it" (loop fixer's related run); both French; suspect one-toast/one-locale timing in full parallel runs; watch for them. Review Q app-ui#3 answered: AppState.target for every new thing.
- Follow-up (security review 12-04, predates): Windows credentials file restricted just after creation; write a temp file with share_mode(0) and rename (decision 2026-11-27-the-cli-credentials-file-… amended).
- Lesson: never symlink node_modules/pkg into worktrees (npm ci through it wiped main's, 12-03 21:56; again 12-06 by an agent whose brief lacked it): say so in every worktree brief.

## State

- History rewritten 2026-12-04 (all hashes changed): last commits = colour schemes + performance phase 3, performance phases 1–2; origin/main still the old c24fdc3 until the owner's force-push. Agent worktrees and their branches removed (all merged; kept in the backup bundle). Review snapshot refs reaching the old file deleted (52; 26 kept).
