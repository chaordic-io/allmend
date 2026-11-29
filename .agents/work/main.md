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
README: every step's brief updates README.md for what that step built (claims only what exists;
the step's review checks it); the publishing pass gives the pitch and the feature list their final
first-release form (owner 2026-11-29: "update the README appropriately, to include the pitch and
featureset up to the sync server").
STOP before app sync (owner).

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
- App sync's 13 questions (in the proposal) and the CLI token in `.allmend/local/credentials`
  (its Q12: recommend fixing soon).

## In progress

- Agents in the app steps 0+1 VERIFIED 18:53 (review 173/173; gate 1112 app; e2e web 137, desktop
  67; smoke; bundles: `allmend` in the deb, rpm and AppImage) and committed (see HISTORY). NOW: one
  search field.
- Then, in order: ONE SEARCH FIELD (decision 2026-11-29-one-search-field-…; brief
  scratchpad/onesearch-brief.md) → 1b CLI note commands with `--as` (show/write/append/edit/
  rename/move/delete) → 2+3 Connect engine + dialog (incl. "Use in your sandbox") → 4 Agents page 1
  → 5 Give this to an agent → 7 mount spike (BYO sandbox: decision 2026-11-29-sandboxed-agents-mean-
  bring-your-own-…) → 6 activity core → 8 Agents page 2 → 9 e2e/screens → TEST BUILD 3c → commit.
  Every step fully verified (correctness over swiftness).
- REPORT at the owner's next check-in: decided on their behalf: Wayland `--gui`, CLI token out of
  the vault (publishing pass), deb/rpm put `allmend` in /usr/bin (decision 2026-11-29-wayland-…);
  commits: d0b86fd (3b), agents-in-the-app steps 0+1 (see git log). Open, not blocking: the 60 choices; launch plan's 3 Qs (private/); crate
  rename to allmend-* (decide in the publishing pass).
- README: each step updates it for what it built; the publishing pass gives it the final pitch.

## State

- Verified since f96482b: 3a files in the tree (00:48), 3b tables = test build 2 (03:40), 4.1
  subtasks + Assigned to (05:42), 4.2 blockers (07:49), 4.3 claims (11:08). Built and reviewed:
  4.4 Outcome + 4.5 overwrite detection, the projects change (decision 2026-11-29-the-sidebar-lists-
  active-projects-…), the narrow-row lost-click fix, and the review-question builds. Details:
  HISTORY.md and the decisions.
- Proposals written this round: app-sync.md, rename-to-allmend.md. Naming history: the old naming
  decision's "Reconsidered" section.
