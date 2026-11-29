---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "People + agents done → test build 3; rename to Allmend → test build 3b; publishing pass; first release"
owns: []
---

# Work on `main`

## Continuation point (start here)

Product owner commits on main; I never commit, and suggested commit messages carry no attribution
(USER.md). Last commit: f96482b (test build 1b). Renamed to **Allmend** by decision
2026-11-29-the-product-is-renamed-to-allmend (CLI `allmend`, server `allmend-server`, NO migration
code; plan docs/proposals/rename-to-allmend.md). Until the rename step runs, the code says Mimirbase.

Order (product owner 2026-11-29: "I could have a test build now, and then again after"):
1. DONE 16:07: **test build 3 (as Mimirbase) + HOLD**: what-to-try (3a, 3b, people + agents, projects change),
   commit message, the questions below.
2. On their word: **rename to Allmend** (one change; `make name-check`; take the proposal's
   recommendations except no old-folder guard and no old-env check) → review loop → checks →
   **test build 3b + HOLD** (notes: `mv .mimirbase .allmend`, `~/.config/mimirbase` → `allmend`,
   app preferences reset once, re-add MCP configs).
3. AGENTS IN THE APP (docs/proposals/agents-in-the-app.md; owner: in the first release) → test
   build 3c + HOLD.
4. Publishing pass (history scan for secrets/personal data, LICENSE AGPL-3.0 + headers, licence
   checks, trademark notice, CLA, README claims, release notes; clearance of the name is done by the
   owner) → **first release** (0.1.0; release.yml; the owner pushes the tag).
5. Then (decision 2026-11-29-procedures-move-below-version-history-…): LikeC4 → version history
   (+ retention) → test build + HOLD → procedures → insights → app sync (docs/proposals/app-sync.md,
   13 questions open) → notifications, calendar (proposal under the owner's review), mobile,
   sharing → approvals and the gateway.

## Questions for test build 3

- Every spec marker: `discipline assumptions` (about 40, all built conservatively or as
  recommended; each with its recommendation in the test build summary).
- Open review questions: `discipline review questions`.
- Not tracked elsewhere: touch screens show row actions under every row (R-3.6.47; recommend the
  selected row only); row actions not in the Tab order (by design); `[[Note\|text]]` in table cells
  (should it be a link?); `create_task` fields and a typed `@blocked-by` are unchecked; the app's
  duplicate-id refusal points to the CLI (recommend an in-app fix); the server ignores config.toml
  claim modes (token field = follow-up); native reads: de "Abhängige Aufgaben", "Stockt",
  "Übernehmen", the "in: <parent>" wording, fi blocker headings; a column-0 lazy first description
  line under a closed fence/rule still refuses an Outcome; decision handoff follow-ups offered
  (single-choice mode, tick-to-answer).
- App sync's 13 questions (in the proposal) and the CLI token in `.mimirbase/local/credentials`
  (its Q12: recommend fixing soon).

## In progress

- Launch drafts (60-s demo script, Show HN, channel order, 3 questions) in private/launch.md —
  git-ignored (/private/ in .gitignore; owner: "gitignore the launch so we don't put it in the repo").

- Agents in the app ACCEPTED (decision 2026-11-29-agents-in-the-app-ship-in-the-first-release-…):
  full scope ~33.5 h, every recommended answer, targets Claude Code, Copilot CLI, Codex CLI, Gemini
  CLI (+ Run sandboxed), Claude Desktop, Cursor, VS Code, OpenClaw, Hermes, Goose; Copy setup for
  others; cloud agents after app sync. Built after the rename (test build 3c).
- HOLD since 16:07 2026-11-29: TEST BUILD 3 (AppImage 16:06) handed over; nothing running; waiting
  for the owner's commit and answers (44 assumptions, 16 review questions, Wayland --gui (a)/(b),
  launch Qs). On their word: the rename to Allmend.
- README.md written (2026-11-29; as Allmend) and HELD OUT OF THE TREE until the rename (review
  finding: its Allmend names/LICENSE aren't true yet): copies at ~/allmend-README.draft.md and
  scratchpad/held/README.md; the rename step restores it to /workspace/README.md (commit with 3b; claims checked to code; I
  fixed two lines: statuses = checkbox + in-between statuses; the decision handoff = tick, then
  complete). Found: (1) the web build doesn't sync (my brief said it did; README is right);
  (2) GAP: spec 06-ux.md:384, quick_capture.rs:5 and platform/api.ts:18 point Wayland users to
  `mimirbase add --gui`, which doesn't exist — fix before release (build it or correct the
  spec + comments; ask the owner); (3) LICENSE/CLA/CONTRIBUTING missing (publishing pass);
  Licence: AGPL-3.0-or-later (owner 2026-11-29, recorded in the AGPL decision; README updated; its Licence section marks LICENSE and the crate
  licence metadata as pending until the publishing pass, review delta1#1).

## State

- Verified since f96482b: 3a files in the tree (00:48), 3b tables = test build 2 (03:40), 4.1
  subtasks + Assigned to (05:42), 4.2 blockers (07:49), 4.3 claims (11:08). Built and reviewed:
  4.4 Outcome + 4.5 overwrite detection, the projects change (decision 2026-11-29-the-sidebar-lists-
  active-projects-…), the narrow-row lost-click fix, and the review-question builds. Details:
  HISTORY.md and the decisions.
- Proposals written this round: app-sync.md, rename-to-allmend.md. Naming history: the old naming
  decision's "Reconsidered" section.
