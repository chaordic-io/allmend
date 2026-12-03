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
Then lists → tasks (verified 2026-12-02; owner's answers; macOS Option+Return assumed). Then the publishing pass (verified 2026-12-03; Q1–6, Q12 assumed). Then (2026-12-03) business-model remnants removed, `make setup` + build self-install, empty table rows one line high. Then starts everywhere 12b (verified 2026-12-03; macOS/Windows CI steps unverified until pushed; step 6 waits). Next: 12c BYO sync. Then commercial notes removed from tracked files (owner 2026-12-03; not committed yet). STOPPED at the stop point: before app sync.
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
| 11 | Agent scorecards, then TEST BUILD 5 | 13.5 h | proposals/agent-scorecards.md |
| 11b | PDF contents in search (owner 2026-12-01: pre-sync scope) | ~3 days dev | proposals/pdf-search.md |
| 11c | Visual table editing (owner: "the right shape. Pre-release."; proposal written, accepted) | ~4 days dev | proposals/visual-tables.md |
| 11d | Lists → tasks (owner 2026-12-02: command + tip, no right-click; reuse visual tables pieces; §Q1–4 (a) owner 2026-12-02 + nested lists → subtasks at every depth; after 11c) | ~0.5 day | proposals/list-to-tasks.md |
| 12 | Publishing pass: history scan, LICENSE AGPL-3.0-or-later + headers + crate metadata, licence checks, trademark notice, CONTRIBUTING, README final pitch (decision 2026-11-30-the-pitch-…), release notes, CLI token out of the vault, crate rename decision → prepare 0.1.0 locally, final test build | 7 h | |
| 12b | Starts everywhere (owner 2026-12-03: §Q-a: ad-hoc signing only, no Apple/Microsoft signing for now; Ubuntu 22.04/Debian 12; AppImage then AUR) | ~1.5 days | proposals/starts-everywhere.md |
| 12c | Bring your own sync, made safe (owner 2026-12-03: in 0.1.0; §Q1–3 open, recs) | ~1.5 days | proposals/bring-your-own-sync.md |
| | **STOP**: then 0.2.0 = Android + iOS/iPadOS + app sync (decision 2026-12-03-release-plan-…) | | |

## Open for the owner (none blocking; report at check-in)

- 23 review questions (incl. Q app-shell#7: real agent CLIs in CI) (`discipline review questions`) and 69 assumptions (`discipline assumptions`),
  each with its recommendation (recent: context packs, step 7's Q-7.1–7.3, the lease timings); agent-made product decisions to confirm: `discipline check`.
- New, assumed (2026-11-30): an editor task card has "Open note" only (R-3.6.97); a `|` in a web address written into a table cell becomes `%7C`
  (review question delta1#2, R-3.10.38); step 8's timeline place/limit, bar design, help page.
- Not tracked elsewhere: touch-row actions; `[[Note\|text]]` in cells; `create_task` fields, typed
  `@blocked-by`; in-app duplicate-id fix; claim modes on tokens; native reads (de/fi headings); column-0
  lazy description vs Outcome; handoff follow-ups; app sync's 13. Rig row in Connect's sandbox choices once Rig has `mounts:`/`mcp:`.
- New, assumed (2026-12-01): a closed editor's kept text is saved first (R-3.6.109); Cmd+W keeps the window open when notes can't be saved (R-3.6.107); the subtask rule core-wide, Done, limits, chips (R-3.2.41, its decision); toolbar
  outline 1–4 and split-pane Cmd+W (decision 2026-12-01-the-outline-is-in-the-formatting-toolbar-…).
- Publishing pass (proposals/publishing-pass.md): assumed Q1 holder Wille Faler, Q2 SPDX-only, Q3 TRADEMARKS.md,
  Q4 names kept + publish=false, Q5 CLA linked later, Q6 repo URL, Q12 old vault token deleted never imported
  (R-3.3.61). Asked: Q7 publish .agents/.claude/review, Q8 delete 6 local refs/review/trees snapshots + gc: the owner backed up the
  ignored local folder (12-03), so only their yes is needed (it was found emptied 12-02 14:18, cause unknown; restored), Q9 AGPL line in Settings/About, Q10 GPL deps,
  Q11 third-party notices in bundles (~3 h, before release).
- New, assumed (2026-12-02): lists → tasks 10 build conventions (proposal Built) + macOS Option+Return; visual tables §Q1–9, paste (layout-table HTML pastes as text; text-shown table
  takes plain text), 7 build conventions (proposal Built). PDF search §Q1–7,9 + agent's 2–8 (owner agreed 2–8), capped pages `too-much-text`,
  server MCP description local-only, NCSA for libfuzzer-sys, search bound timed warm; scale benchmarks fail
  under CPU load (1.4x headroom idle: owner's call). Agent models Q1–5 (proposals/agent-models.md), per-token model in server memory,
  client-row names; an undo no longer counts as rework (owner: rec.).
- Unverified on real machines: Docker Desktop lock/change (spikes 2026-11-30; R-3.3.7's lock folder); Windows Give line.

## In progress

nothing

## State

- Last commits: publishing pass (2026-12-03), d9601e0 lists → tasks, e9ce7e1 visual table editing, 397af21 PDF contents in search, model in agent identity (2026-12-02), 3114c0f TEST BUILD 5 (agent scorecards), b0a6afe (UX batch), 6ed0071 (insights), f1c0cc4 (people-and-agents list), 685297e (procedures).
- Review: 173/173 unit-lens pairs current, 0 open findings (after step 6).
