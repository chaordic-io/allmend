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

- Sub-agent 2026-11-30 STEP 7 BUILT in the tree (brief scratchpad/aia-7-brief.md + 3 owner additions), make check GREEN (scratchpad/aia7/check5.log); not committed: Check connection (vault-core vault/probe.rs, `allmend check`, dialog step + help, R-3.3.93/R-3.6.88), timer check for changes = history tail + metadata scan, setting Off/1/2/5/10/30 s default 2 (app/src-tauri/src/changes.rs, R-3.6.87), presence `mount` + card note (R-3.3.83/R-3.6.82), uid error (R-3.3.94), save from an unrecorded version merges (R-3.6.20, session base_of), docs/spikes/2026-11-30-sandbox-mounts.md, decisions 2026-11-30-the-app-also-checks-…, 2026-11-30-check-connection-…; e2e sandboxCheck.e2e.ts written NOT run; no MCP check tool (not cheap).
- Sub-agent 2026-11-30 DONE (make check green; not committed): (1) app-ui#2 BUILT as recommended, ASSUMED in R-3.6.85: Add checks the text via `session::context_text_check` (`core_context_text`, wasm `contextText`, `CoreApi.contextText`); refused/empty texts not listed, reason under the field (4 new give.noteRefused.* keys, 12 locales). (2) `allmend add|done|edit --as agent:<name> [--instance]` (R-3.3.92; decision follow-up in 2026-11-29-the-cli-gets-note-and-file-commands…); guide v15 text + hash updated, GUIDE_CLI, README, 03. Not --as (upkeep, actor cli): project status --complete-open, lint --fix, undo, attach, folder new, project new/mark/unmark, init.
- Sub-agent 2026-11-30: BUILT (clippy + tests green, not make check), agents add context text: MCP `update_task.context_add_text`, CLI `edit --context-text`, one rule `format::context_text` (leading `- ` dropped; text starting with a link/task/quote refused, also for the app's `add_text`); guide v15 text + hash; SPEC R-3.1.72/R-3.3.89/R-3.3.90/R-3.10.34, 01, 03; decision note. Files: crates/vault-core/src/{format/{context,mod}.rs,ops/context.rs,session/{api.rs,tests/context.rs},vault/guide.rs}, crates/vault-mcp/src/{args,service,guide}.rs, tests/mcp.rs, crates/vault-cli/src/{cli,commands}.rs, tests/cli.rs. Not committed.
- Sub-agent 2026-11-30: the owner's context-pack decision BUILT in the tree (decision 2026-11-30-a-context-pack-is-text-and-links-the-agent-follows-the-links; guide v15; `set_context.add_text`; `include` kept; vault-cli#5 via `ops::context_change`). Not run: give.e2e.ts (expectations updated), smoke, bundles. Not committed.
- Sub-agent 2026-11-30: the 8 review questions of step 5's run 1 built as recommended, ASSUMED
  (spec marked, decision 2026-11-30-context-packs-… "Review answers (assumed)"): rules' share held
  back at every budget (#5/#6); a task named by id or `path:line`, a path never names its tasks
  (#7); the ready prompt carries `allow_secrets` and the CLI fallback `--exclude`/`--allow-secret`
  (app-ui-core#2/#3); Windows gets `Set-Location -LiteralPath '<folder>'; claude`, prompt pasted
  (app-ui#3, delta1#2; NOT checked on Windows); `[[text]]` of an unlinked bullet is a new link
  (delta2#1). Also assumed: CLI omitted lists show the `--exclude` name; names in the prompt are
  JSON strings, CLI names POSIX single-quoted. make check green (agent). Not answered in discipline yet;
  give.e2e.ts, smoke, bundles not run. Give dropping unlinked/unresolved bullets of
  the list: FIXED by a sub-agent 2026-11-30 (`set_context { task, add, remove, assign? }`, kept
  bullets keep their lines; decision 2026-11-30-give-and-edit-context-send-what-to-add-and-remove;
  files: crates/vault-core/src/{ops/context.rs,format/context.rs,session/api.rs,session/write.rs,
  session/tests/context.rs}, app/src/core/types.ts, app/src/shell/give/{ContextSection,GiveDialog}.tsx,
  GiveDialog.test.tsx (real-core cases), SPEC R-3.1.72/R-3.10.34/R-3.6.85, 01 format).
- Committed 2026-11-29/30: d0b86fd (rename), 2f94798 (agents 0+1), 1e1542a (one search field),
  ca9c3a9 (CLI note/file), 8b541ee (Connect), 4fcea09 (Agents page + watcher fix). Open for the
  owner: Q app-shell#7 (real agent CLIs in CI; recommend Claude Code + Copilot CLI only, pinned).
  README (owner 2026-11-30): the sync server moved out of "What's in the first release" into "Also in
  the repository, not part of the first release"; decision 2026-11-30-the-first-release-presents-the-local-app-….
  NOW: agents step 5, "Give this to an agent" + context packs: BUILT in the tree, gate green (agent),
  screenshots checked; review loop run 1 done (23 fixed, 8 questions); 8 answers BUILT as assumed
  and answered in discipline (Q24–31); Give-drops-bullets FIXED (set_context is now add/remove;
  decision 2026-11-30-give-and-edit-context-send-what-to-add-and-remove); review loop run 2 RUNNING. OWNER DECISION 2026-11-30 (~07:00, final): a context pack is TEXT
  and LINKS: the task as text, Context: text bullets verbatim, link bullets and found items as links
  with reasons (no content, no budget, no secret check); the agent follows links itself (brief
  scratchpad/aia5-full-picks-brief.md; run 2 fixer is editing app/src/shell/give etc.) — run 2 DONE (15 fixed; Q24 moot, Q25 built in this change); text-and-links change
  BUILT (agent; gate green but fmt/clippy on the lock's unfinished lease/ module; guide v15); TODO
  before commit: MCP + CLI can add a TEXT bullet too (owner: "we can add text, or links"; today only
  the app via set_context.add_text); step 7 spike DONE (scratchpad/spike7/findings.md: Linux native OK; Docker Desktop
  likely locks don't cross → 1/80 lost add in simulation; build: Check connection probe, history-tail
  fallback, uid error, mount type in presence, help page; Q-7.1 warn / Q-7.2 not required / Q-7.3
  name sync shares unsupported, taking recs; OWNER 2026-11-30: "Build the lock that works across vm mounts. We don't
  want data loss." → lock BUILT (old: 448/1800 adds lost + 18 double claims in the race test; new: 0 over 50 rounds;
  experiment F rerun clean; +~5% per capture; Windows reasoned not run; lease 10 s/renew 1 s assumed) (decision 2026-11-30-writers-also-take-a-lock-directory-with-a-lease-…,
  tests/vaultio/lock_perf.rs); text-bullets BUILT (MCP context_add_text, CLI --context-text; follow-up: `allmend edit` has no --as,
  CLI writes record `cli`); review run 3 DONE (15 fixed, Q24 answered); Q24 (Add validates via core, R-3.6.85 assumed) +
  `--as` on add/done/edit (R-3.3.92) BUILT, make check green; review run 4 CLEAN (5 fixed, 0 Qs; 173/173 current);
  STEP 5 COMMITTED 2026-11-30 ~09:45 (chain green: e2e web 141 + desktop 71, smoke, AppImage 09:41);
  NOW: step 7 (BYO sandbox build) BUILT (gate green on 5th run; fixed a stuck editor save after an
  outside edit of a note history never saw; screenshots checked; review run 1 DONE 30 fixed 0 Qs; run 2 CLEAN; chain: gate, smoke, bundles,
  AppImage 11:30 green; sandboxCheck.e2e.ts had two test mistakes (not desktop-only; read the select's
  value not its label), FIXED, passes alone; both e2e suites RERUNNING; handover prep
  DONE in USER.md, WORKING.md (push only when the owner says), ENVIRONMENT.md (new-computer setup);
  the work file is rewritten after step 7's commit) (sub-agent, brief scratchpad/aia-7-brief.md: Check
  connection probe + `allmend check`, history-tail fallback, presence mount, uid error, help page,
  spike findings → docs/spikes/; OWNER: the fallback interval is a setting, Off/1/2/5/10/30 s, default 2 s; it also scans mtime+size so direct edits by any process are caught), then review → chain → commit → the pause-and-push handover (step-7 agent editing vault-core
  vault/{mod.rs,fs/mod.rs,fs/native.rs}, Cargo.toml, app/src-tauri, app/src/shell, locales, docs);
  PITCH DONE (owner yes 2026-11-30): README tagline + "What it is", SPEC §0 Positioning, decision
  2026-11-30-the-pitch-a-shared-workspace-that-works-the-way-you-already-.md; publishing pass follows it; then run 4 (vault-cli left) → chain → commit (MCP + CLI --context-text; vault-mcp, vault-cli,
  session/tests/context.rs) (files so far: vault/fs/lease/{mod.rs,tests.rs,tests/race.rs},
  vault/fs/native.rs) (brief scratchpad/lock-brief.md; owns
  crates/vault-core/src/vault/ only; target/lock-agent); the
  BYO-sandbox UI build waits for the locales to be free); next: more runs until clean (vault-mcp, vault-cli + changed) → full chain incl. give.e2e.ts → commit → TELL THE OWNER the AppImage path (they asked
  2026-11-30 to inspect the build once the context change is in; don't pause other work for it).
  Step 5 sub-agent (2026-11-30): 5a–5c DONE in the tree (spec R-3.1.72, R-3.3.89–91, R-3.10.34,
  R-3.6.85–86; decision 2026-11-30-context-packs-…; vault-core format/context.rs, ops/context.rs,
  session/context.rs; vault-mcp get_task_context, update_task.context, work-on-task; CLI
  `allmend context`, `edit --context/--uncontext`; guide v14; tauri/wasm bridges) and 5d (app:
  shell/give/, StarterTasks, 12 locales, README) built in the tree, uncommitted. Not run yet:
  give.e2e.ts (desktop journey), review loop, smoke/bundles. Left: proposal §5 recall eval and
  100,000-note benchmark; L1/L2 later.
- OWNER 2026-11-30 09:3x: "after step 7, we pause, write instructions to the next session, commit and
  push. I'd like to move the session to another computer at that point." → after step 7's commit:
  handover (this file's continuation point self-contained, STATUS, the step-7 spike findings and the
  briefs worth keeping moved from scratchpad into the repo), commit, `git push origin main`, then STOP
  and tell the owner. Note for the move: private/ (launch drafts) is git-ignored and does not travel.
- Then: 7 mount spike
  (BYO sandbox) → 6 activity core → context packs part 2 → 8 Agents page 2 → 9 e2e/screens → TEST
  BUILD 3c → friendlier linking (its step 1: today's `[[` suggestions miss tasks without @id,
  session/mod.rs:823; a same-titled note may link the first one, R-3.1.49) → NOTES ROUND (owner
  2026-11-30, ~23 h: templates, daily-note button, note embeds, outline panel, bookmarks, KaTeX math,
  tabs + split view; decision 2026-11-30-first-release-adds-templates-…; no Evernote import) → LikeC4 → version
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
