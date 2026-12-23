# History, 2026-11-25 to 2026-12-08

The older entries of `.agents/HISTORY.md`, moved here when it passed its budget (2026-12-07).

- **2026-11-25, kickoff.** Product designed with the product owner (purpose, platforms, sharing,
  hosting, projects, locales); detailed design in docs/spec/; stack chosen (Rust core, Tauri 2, React,
  axum); discipline 0.5.0 set up with the gate and CI. Decisions: docs/decisions/2026-11-25-*.md.

- **2026-11-27, MVP+ round (committed as c482b1b by the product owner).** 4 review answers; UX
  feedback (Tasks · Notes tabs, date picker + Date format, one "+" control, project folders in the
  tree, empty folders, capture date order, week_start); the Mimirbase rename; deploy/.env.example
  tracked again; the editor round (toolbar, styling per keystroke, lists, Mermaid), CRLF kept,
  Mermaid CSP errors gone, the 8 editor answers, the Swedish date order. Decisions:
  docs/decisions/2026-11-27-*.md.

- **2026-11-28, Round 2 and projects by marker (uncommitted on main).** Round 2 (AGENTS.md guide v2,
  file names in the tree, Print/PDF, editor fixes, 15 code languages; folder click opens its
  index.md) verified 00:45. Projects by marker (decision 2026-11-28-projects-are-folders-marked-…):
  no projects folder, Mark/Unmark as project, New project asks for a folder; podman ran out of locks
  from 1,692 volumes our test containers leaked since 11-25 (removed with the product owner's OK;
  leak fixed in test-support engine.rs); review runs wf_221e622f-303 + wf_eb84732c-043; verified
  10:20. Morning answers (decision 2026-11-28-morning-answers-…); procedures, project archiving,
  claim modes, task-title links and insights decided.
  Queue 2a (task-title links open, the rest edits, Mod+Enter; viewer skip of the AGENTS.md
  refresh with the role kept in local sync state; review question closed) verified 11:15: review run
  wf_57f84988-c8e (9 fixed), e2e web 77 + desktop 38 (the links journey fixed), AppImage 11:14.
  Search step 1 (Tantivy ranked search, quick open, search page with Save as view, literal find and
  replace; CLI and MCP) built by an agent 11:25–12:00, reviewed in runs wf_5f29b6eb-1e7 and
  wf_399fbf81-94c (27 fixed); its web e2e found a quick-open Enter race (fixed with a test) and gaps
  in the e2e locator; its desktop e2e found the note editor vanishing on desktop (being debugged).
  The "vanishing editor" was the desktop driver's waitForText (editor is in a shadow root); `or` in
  search became a ranked OR (decision 2026-11-28-or-in-search-…); review run wf_0dac8cb2-5fc fixed
  the quick-open Enter fix's own gaps. Search step 1 verified 15:01: e2e web 83 + desktop 41,
  AppImage 15:00.
  Queue 2c (missing-link message, editor web links, key hint, empty `type:`, vault purge after 30
  days with restore; decision 2026-11-28-the-vault-purge-runs-with-gc-…; migration 0005) verified
  16:20: review runs wf_dc8e9de4-f17 + wf_cf8c546c-d42, e2e web 83 + desktop 41, smoke, AppImage.
  Step 3 (statuses `@status`, priority high/medium/low, project archiving with a status filter;
  new vaults write statuses in the creator's language; decisions 2026-11-28-tasks-get-in-between-…,
  -done-and-archived-…, -new-vaults-write-their-statuses-…) built by agents, reviewed (4 runs), its
  e2e found a pre-existing sidebar Projects-list bug (fixed) and two driver/helper gaps; verified
  19:51. Test build 1 handed over for the product owner's commit.

- 2026-11-28 22:12: test build 1b. The product owner's two faults in test build 1 fixed: the status
  menu offered To do and Done against their 2026-11-27 words (decision 2026-11-28-the-status-menu-
  offers-only-…), and the sidebar's Projects filter overflowed (now a menu button). Also: Tasks/Notes
  tabs fit every locale; a ProjectStatus test race; desktop e2e builds its locales (LOCPATH).

- 2026-11-29 00:48: step 3a verified (files in the notes tree, R-3.1.68, R-3.6.62–64, R-3.10.25–27;
  proposal files-in-the-tree.md built). Product owner confirmed all open assumptions (decision
  2026-11-28-the-statuses-and-files-in-the-tree-assumptions-…). NotesTree flake root-caused (act
  scope after the move toast). Web storage read retry; a capture save failure (proptest) fixed.

- 2026-11-29 03:40: test build 2 (no hold, product owner): step 3b tables verified (R-3.1.69,
  R-3.6.65–66; proposal tables.md built). Also: capture escaping made linear (review finding),
  table links/embeds clickable, desktop e2e driver retries stale elements, a flaky mimirbased
  process test fixed.

- 2026-11-29 05:42: step 4.1 verified (people + agents: nested subtasks in lists, Assigned to
  filter, assignee identities; R-3.2.32–33, R-3.3.77, R-3.6.67–68, R-3.10.28; guide v8). Also:
  narrow task rows no longer reserve hidden actions' width (R-3.6.47, assumed).

- 2026-11-29 07:49: step 4.2 verified (blockers: `@blocked-by`, blocked as its own derived state
  `is:blocked`, Blocked by / Blocks UI, get_task with blockers; R-3.1.70, R-3.2.34, R-3.3.78,
  R-3.6.69, R-3.10.29; decision 2026-11-29-blocked-is-a-state-…). Duplicate blocker ids refused;
  MCP fields / CLI --set can't write blocked-by (assumed, review questions open).

- 2026-11-29 11:08: step 4.3 verified (claims: conditional claim as one compare-and-swap re-checked
  under the lock, modes, instances, release, stale, `next`; server-confirmed through the sync
  client; R-3.3.79, R-3.4.30, R-3.6.70, R-3.10.30, R-3.13.8; decision 2026-11-29-a-claim-is-one-
  compare-and-swap-…). mimirbased tests run on a frozen clock (the purge test's flake).

- 2026-11-29 16:07: TEST BUILD 3 (as Mimirbase), HOLD for the product owner's commit. Since f96482b:
  files in the tree (3a), tables (3b), people + agents (4.1 subtasks + Assigned to, 4.2 blockers,
  4.3 claims, 4.4 Outcome, 4.5 overwrite detection), the projects change, narrow rows. Verified:
  review all units, 0 open; gate; e2e web 137, desktop 67; smoke; AppImage 16:06. Decided today:
  rename to Allmend (next), agents in the app in the first release, AGPL-3.0-or-later.

- 2026-11-29 17:27: TEST BUILD 3b, committed d0b86fd (as the product owner, by the main session):
  the rename to Allmend (decision 2026-11-29-the-product-is-renamed-to-allmend). Verified: review
  173/173, gate (1105 app), e2e web 137 + desktop 67, smoke, AppImage Allmend_0.1.0 (17:25).

- 2026-11-29 18:55: agents in the app steps 0+1 verified and committed: `allmend mcp --as`, presence,
  `allmend add --gui`, the CLI shipped in every bundle and copied per user, static Linux builds;
  targets verified from each agent's docs. Fixed on the way: a search text-folding bug; an orphaned
  test process from a crashed session that had slowed gates for two days.

- 2026-11-29 20:05: one search field (decision 2026-11-29-one-search-field-…) verified and committed:
  review 0 open; gate (1132 app); e2e web 139 + desktop 68; smoke; AppImage 20:03. Proposals written:
  friendlier-linking (accepted), context-packs, agent-scorecards, agent-task-protocol.

- 2026-11-29 20:58: step 1b, CLI note and file commands with --as (R-3.3.84–86, guide v13), verified
  (review 0 open; gate 1134 app; e2e web 139 + desktop 68; smoke; AppImage 20:57) and committed.
  Agent-task protocol deferred until after the release; its prior art reviewed.

- 2026-11-30 00:06: agents in the app steps 2+3 (Connect engine, Settings → Agents; R-3.3.87,
  R-3.6.75–81) verified after three review rounds (symlinks, non-UTF-8 profiles, damaged records,
  unknown rows) and committed: gate 1193 app; e2e web 139 + desktop 69; smoke; AppImage 00:04.

- 2026-11-30 03:19: agents step 4, the Agents page (R-3.3.88, R-3.6.82–84, R-3.10.33), committed
  4fcea09 after 3 review rounds. Its desktop e2e found that the app never re-read files written by
  other Allmend processes (CLI, `allmend mcp`): the watcher reported only changes it recorded itself
  (decision 2026-11-30-the-watcher-reports-what-changed-on-disk); also a watcher busy loop on its
  own reads. Gate 1235 app; e2e web 141 + desktop 70; smoke; AppImage 03:17.

- 2026-11-30 09:45: agents step 5, "Give this to an agent" + context packs, verified after 4 review
  rounds and committed. Owner decisions mid-step: a context pack is TEXT and LINKS (the agent follows
  links; no budget, no secret check; decision 2026-11-30-a-context-pack-is-text-and-links-…); a write
  lock that holds across VM mounts (lock folder with a lease; the step-7 spike reproduced lost edits
  under Docker Desktop-like mounts: old 448/1800 adds lost in the race test, new 0; decision
  2026-11-30-writers-also-take-a-lock-directory-…); Give/Edit context send add/remove so no bullet is
  lost; agents add text bullets (MCP context_add_text, CLI --context-text); `--as` on add/done/edit
  (R-3.3.92); README: the sync server is not in the first release; the pitch "a shared workspace that
  works the way you already do"; the notes round queued. Gate green; e2e web 141 + desktop 71; smoke;
  AppImage 09:41.

- 2026-11-30 12:15: agents step 7, bring your own sandbox, committed after 2 review rounds. The spike
  (docs/spikes/2026-11-30-sandbox-mounts.md) led to the lease lock in step 5. Built: "Use in your
  sandbox" and Check connection (`allmend check`, a handshake through `.allmend/local/probe/`); the app
  also checks for changes on a timer (history-log tail + mtime/size scan; Settings → Agents, Off/1/2/5/
  10/30 s, default 2 s; owner); presence `mount` and a card note; a clearer ownership error. Found and
  fixed: an editor save after an outside edit of a note history never saw was refused on every retry
  (R-3.6.20). Gate green; e2e web 141 + desktop 72; smoke; AppImage 11:30.

- 2026-11-30 (evening): the session moved to a new computer (Ubuntu 26.04 host, Podman 5.7.0). Setup
  trap: a shell started before `mise trust` kept the global `RUSTUP_TOOLCHAIN`, which also skipped
  rust-toolchain.toml's targets (ENVIRONMENT.md). Rust 1.100.0 → 1.100.1 (owner); the server image
  installs it in the 1.100.0 base until an official image exists (decision 2026-11-30-rust-1-100-1-…).
  Gate green (Rust 1870, app 1347, wasm-js 65); smoke.
  Moved from the work file (already reported 2026-11-30): Decided on the owner's behalf earlier (told 2026-11-30): Wayland `--gui`; CLI token out of the
  vault (publishing pass); deb/rpm put `allmend` in /usr/bin; `--as` records presence.

- 2026-11-30 13:45: agents step 6, the activity of a change (R-3.3.95, R-3.3.96, R-3.10.35, R-3.6.89;
  decision 2026-11-30-activity-is-computed-per-change-from-its-two-versions-cached): task events from
  each record's two versions, matched by the merge's own matcher; cached per UTC day; the Changes
  feed's task lines in 12 locales. Review loop: 9 found, 7 fixed (an unreadable version was cached as
  "no events" for good), 2 rejected. Assumed: cold budget 400 ms (parsing alone ~210 ms), "asks" from
  the vault now, 5 lines per change. The disk filled twice (98 GB); the owner extended it to 914 GB.
  Gate green (Rust 1894, app 1373); e2e web 141 + desktop 72; smoke; bundles; AppImage.

- 2026-11-30 15:00: the owner confirmed the open recommendations ("Otherwise, take your
  recommendations": step 6's three assumptions, German "Agenten", the read log on by default;
  decision 2026-11-30-the-owner-confirms-…). Context packs L1 + L2 (R-3.3.97, R-3.6.90, R-3.10.36,
  the `context` activity event; decision 2026-11-30-the-read-log-is-written-by-the-stdio-mcp-…).
  German declines "Agent" (about 30 strings); fr-FR's spaces before : ? ! ; fixed (75 strings); both
  pinned by catalogue tests. Review: 15 found, 13 fixed (the Give dialog lacked the new reason's
  wording; held_task ignored the identity), 1 rejected, 1 question taken as recommended (assumed).
  Gate green (Rust 1918, app 1387); e2e web 141 + desktop 72; smoke; bundles; AppImage.

- 2026-11-30 16:15: agents step 8, the Agents page part 2 (R-3.10.37, R-3.6.91–95):
  `Session::agent_activity`, the today band, each card's today/this week, 7-day bars with summary
  and table, the timeline (the feed's entries plus reads), polite live notices, and the Recommended
  setup page `#/help/agents`. Review: 24 found, 24 fixed (edited counted renames twice and
  attachments; week.asked double-counted; read groups of two vaults collided; standalone phrases
  for "Today:" in fr/es/it/sv/da/nb), 1 rejected. Assumed: timeline place/limit, bar design, help
  page place/content. Gate green (Rust 1926, app 1410, wasm-js 66); e2e web 141 + desktop 72; smoke;
  bundles; AppImage; screenshots at three widths, both themes.

- 2026-11-30 16:45: TEST BUILD 3c, agents in the app complete (steps 0–9). Step 9: e2e journeys
  through the real core and CLI (agentsActivity.e2e.ts: an agent's `allmend done` worded in the
  feed, counted and drawn, on the timeline; a read on the timeline; the read log's switch and
  Forget; the help page). The first verification failed on `make dup` (the new journey repeated
  the Agents page journey's opening; now `inboxTaskForAgent`). Gate green (Rust 1926, app 1410);
  e2e web 143 + desktop 75; smoke; bundles (target/release/bundle: AppImage, deb, rpm); AppImage.
  To try: connect an agent, let it work, watch Agents (band, bars, timeline) and Changes (task
  lines); Settings → Agents → "What agents read"; "Why a sandbox?". macOS/Windows desktop e2e run
  in CI after the owner's push.

## 2026-12-04: rendering performance, colour schemes, history rewrite (steps 12k, 12l, 12f)
- 12k: timing harness and large-vault perf suite (`make perf`), memoised task rows, reloads by topic,
  incremental editor decorations, instant ticks with rollback, kept tabs, search as typed; budgets in
  R-3.6.154 (owner Q1–7 assumed, decision 2026-12-04-step-12k-owner-questions-taken-as-recommended).
- 12l: six colour schemes as token data (R-3.6.155), refreshed sidebar (R-3.6.156); Meadow default assumed.
- 12f: main's history rewritten without the removed commercial-notes file; tree unchanged; the owner
  force-pushes. Agent worktrees removed; backup bundle kept in the git-ignored private folder.

## 2026-12-04: the owner's pre-0.1.0 requests
- Lake the default colour scheme; sidebar project rows as high as their names, with each project's
  open tasks; Tab under a task indents two spaces; templates out of the link graph and its stats;
  recurrence phrases (daily…quarterly, first/last day, "starting" as a repeat's first due date;
  proposals/recurrence-phrases.md); right-click menus at the pointer (R-3.6.157); Add subtask
  (R-3.6.158), its field never dropping typed text. Lease tests' hooked lease 1 s (flake root cause).
- (same day, later) Every repeat gets a first due date from today unless one is given; a list's
  day wins, a typed time joins it in local time, a time already past on Today moves to the rule's
  next day (R-3.7.5, R-3.7.8; decision 2026-12-04-every-repeat-gets-a-first-due-date-unless-one-is-given).
- (same day, evening) CI fixes after the owner's push: modules that differed only in letter case
  renamed and `make case-check` added (macOS/Windows builds); rustfmt/clippy installed on CI;
  `make wasm` runs the WebAssembly build itself (npm used cmd.exe on Windows); the Windows
  credentials file restricted by SID and read back. A project's open-task count counts top-level
  work only; New project asks only for a name.

## 2026-12-06/07: task comments and notes, the chosen vault, build-only setup

- Task comments: a `Comments:` list under the task (author, local time; multi-line), add/edit/
  delete own through the app's thread, MCP `add_comment`/`edit_comment`/`delete_comment`, CLI
  `allmend comment [--edit|--delete N] [--expected]`; `Log:` read as comments; guide v23 (R-3.1.89,
  R-3.3.123, R-3.10.51, R-3.6.162–164). Task notes: Link a note…, New note for this task, `[[` in
  capture fields (R-3.6.159–161). Proposal docs/proposals/task-comments-and-notes.md (§Q assumed).
- The vault chosen in the vault menu applies to every view, Notes included, kept per device; new
  things go to it (`AppState.target`); Close per vault (R-3.6.149; decision 2026-12-07-the-vault-chosen-…).
- `make bundles` and other build targets install only what building needs (decision
  2026-12-03-the-build-installs-… amended). serde_json 1.0.157 (RUSTSEC-2026-0649/0650).
- Verified 2026-12-07 11:28: 3 review loops clean; check; e2e web 211, desktop 118; smoke;
  bundles; bundle-smoke; AppImage 124. Two French vitest flakes seen once each, not reproduced
  (work file).
- (same day, evening) Agents claim, take next and complete a task only once it is ready: from its
  `@start`, else its `@due`, a date from local midnight, a time from its instant (owner); people
  unrestricted; refusal `claim_refused` `not_ready` with `ready_at`, CLI exit 7, `force` overrides;
  guide v24 (R-3.3.79; decision 2026-12-07-agents-claim-take-next-and-complete-…). Verified 17:33:
  review loop clean; check; e2e web 211, desktop 118; smoke; bundles; bundle-smoke; AppImage 124.
- (same day, night) An agent completes only a task it has claimed (owner): `not_claimed` with the
  holder, CLI exit 7, `force` overrides; a subtask needs its own claim, and a parent is refused
  while anyone else holds an open subtask; guide v25 (R-3.3.79; decision
  2026-12-07-an-agent-completes-only-a-task-it-has-claimed). allmend-server installs its signal
  handlers before startup and a second signal stops it at once (R-3.8.16); the flaky process test's
  root cause (port handed over, lazy handlers) fixed. Verified 20:59: review loops clean; check;
  e2e web 211, desktop 118; smoke; bundles; bundle-smoke; AppImage 124.

## 2026-12-08: every assumption confirmed by the owner

The owner: "agree to all assumptions." The 184 `(assumed …, not confirmed)` markers in docs/SPEC.md,
docs/spec/ and docs/proposals/ now read `confirmed 2026-12-08`; decisions say `assumed <date>, confirmed
by the owner 2026-12-08`; the six agent-alone product decisions are `decided-by: together`. Decision
2026-12-08-the-owner-confirms-every-assumption-made-up-to-2026-12-08. Docs only; verified 10:24
(review loop clean, make check, e2e web 211 and desktop 118, smoke, bundles, bundle-smoke, AppImage).

## 2026-12-08: CI fixes

The owner's CI report: the gate ran out of disk building the coverage target (the workflow now frees
the runner's unused SDKs and Docker images, about 30 GB, printing `df` before and after); cli-windows
refused the runner's own credentials file because `icacls /save` writes the computer's Administrator
as `LA` (the read-back now takes `LA`/`LG` only for this computer's own account; R-3.3.61, decision
2026-11-27-the-cli-credentials-file-… amended). Verified 11:12; the Windows path is confirmed by CI only.

## 2026-12-08: the CLI runs on an 8 MiB thread (cli-windows)

With the credentials check fixed, cli-windows showed every `allmend` run of the debug build
overflowing Windows' 1 MiB main-thread stack (clap's derived parser took 942 KiB in one frame;
release about 110 KiB). The CLI now runs on its own 8 MiB thread named `main`; regression test
under `ulimit -s 1024`; the tests' environment is one helper (`pinned`). Decision
2026-12-08-the-cli-runs-on-a-thread-with-an-8-mib-stack-on-every-os. Verified 13:28.

## 2026-12-08: CI reports the scale budgets; the reference machine enforces them

CI's gate reached `make scale` and failed 6 of 7 benchmarks on time only (GitHub's runner 1.2-2x
slower). Owner chose: every scale benchmark checks its times through `test_support::bench::within`;
CI sets `ALLMEND_SCALE_BUDGETS=report` (results still asserted, over-budget times printed, shown
with `--show-output`); `make check` here enforces them; the naming test refuses bare time asserts.
SPEC section 6; decision 2026-12-08-ci-reports-the-scale-benchmarks-times-the-budgets-are-enforc.
Verified 15:04.

## 2026-12-08: description box holds the prose; `[[` ranks titles first

- Owner: "recommendations". The task details' description box shows and edits only the prose;
  `set_description` keeps the Comments/Log/Context lists, the Outcome and a run's Inputs byte for
  byte (format/prose.rs; R-3.1.61; decision …-description-box-holds-only-the-prose). Fixes a refused
  edit and comments deleted by clearing the box.
- `[[` suggestions: titles starting with the typed words first, then titles containing them, then
  body matches; the note being edited is left out (index/suggest.rs; R-3.2.24, assumed order;
  decision link-suggestions-put-title-matches-first-…).
- Load flakes: the PDF one-shot status test gives its file a future time; the lease two-breakers
  test uses a 2 s lease. Review loop: CRLF prose edits keep their endings, plus two test gaps.

## 2026-12-08: README screenshots

- Owner: "Yes". The README's placeholder became the Today view (light or dark with the reader's
  theme) and a poster linking to allmend.app; "A look around" shows four more stills of a made-up
  demo vault. Seven WebP files in docs/images/, 330 KB in all.

## 2026-12-08: Reorganising notes

- Owner: "We should support this, likewise, drag and drop reorg in the notes tree… minimal
  surface". MCP `move_path` (move or rename a note, file or folder; links rewritten) and
  `delete_path` (`recursive` for a non-empty folder; `redirect_to` points links at the kept note, the
  merge), R-3.3.124–126; CLI `note delete --redirect`, `folder move`, `folder delete`. A folder delete
  that fails part-way undoes itself (tree too); the views and attachments folders are refused.
  Folders can be dragged in the notes tree (R-3.6.42). Decision 2026-12-08-agents-reorganise-a-vault-…;
  proposal docs/proposals/reorganising-notes.md. Assumptions marked in the spec.

## 2026-12-09: Assumptions confirmed; desktop driver fixes

- Owner: "I think your decisions are fine": the 13 markers of 2026-12-08 read "confirmed 2026-12-09".
- allmend-server MCP test: a folder move and a redirected delete reach the store's manifest and blobs.
- Desktop e2e driver (app/src/test/e2e/drivers.ts): read-only scripts ask again on WebKitGTK's
  "Could not parse script result"; a click scrolls the element into view and clicks only when the
  point at its in-view centre is it (in its own shadow root) or its label. Two one-off failures
  in the gate chains (procedures, colour scheme) were these.
- **2026-12-10 (follow-ups):** a section link whose heading is gone draws as a missing link and still
  opens the note (R-3.6.96, `link.chip.missingHeading` in 12 catalogues); a note's "Linked from" leaves
  out its own links to itself and its headings and lists a line once (R-3.6.166; MCP `backlinks`
  unchanged); the owner confirmed the run preview's assumptions (f)–(i). Decisions
  2026-12-10-a-section-link-…, 2026-12-10-the-owner-confirms-the-run-preview-…. Verified 21:28.
- **2026-12-11 (one batch):** task descriptions where tasks are added and edited in place, and the
  first line under each row (R-3.6.167, proposal task-description-field, decision 2026-12-11-tasks-
  get-a-description-field-…; capture `description` R-3.10.8; the panel's box drops blank lines);
  CI: the Windows CLI names the vault's local files with `\` throughout, the gate installs every
  rust-toolchain.toml target (portability); Kiritimati's skipped day in the ready property test.
  Small fixes are batched into verified points from now on (owner). Verified 10:39.
- **2026-12-11 (second batch):** a task needs a title: saving with only a description marks the title
  and keeps the box (R-3.6.158, R-3.6.167, decision 2026-12-11-a-task-needs-a-title-…); "Linked from"
  shows each line as text (R-3.6.166, assumed); a procedure block that would take an indented line
  below it is refused (R-3.10.53, assumed); serde 1.0.230 (1.0.229 yanked, CI gate) and `make deny`
  fetches the index first. Verified 13:29.
