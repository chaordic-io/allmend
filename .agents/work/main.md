---
branch: main
started: 2026-11-25
who: product owner, with Claude Code
roadmap: "MVP committed (62f80ec); MVP+ round on main: editor round, review, verified Mimirbase AppImage; then LikeC4, version history"
owns: []
---

# Work on `main`

## Continuation point (start here)

Phases 1–2 built; MVP 62f80ec and MVP+ c482b1b committed by the product owner (HISTORY.md), who
commits on main; I never commit. Product **Mimirbase** (decision 2026-11-27-the-product-is-named-…).

OVERNIGHT 2026-11-27→28 (product owner: "I think you can proceed all the way to LikeC4 and version
history. If you get blocked on anything, line up the questions for me for tomorrow morning, and I'll
unblock you then, so just keep going."): work through the whole queue below, each round ending in
review loop + gate + e2e + smoke + verified AppImage; take the conservative choice for anything
unsettled, mark it assumed, and list it under "Morning questions"; no commits (the product owner
commits). index.md in the tree: taking (a), a folder click opens its index.md, as an assumption.

Next, in order (all accepted; details in the proposals and decisions):
1. Round 2: done and verified (see In progress).
2–2c. Done and verified: projects by marker, title links + viewer skip, search step 1, small fixes.
3. Done and verified: statuses + priority and project archiving. Then a test build with a "what to try" list, and HOLD: nothing running,
   tell the product owner to commit (summary + message); resume on their word.
3a. Files in the tree (proposals/files-in-the-tree.md). 3b. Tables (proposals/tables.md); then a
   test build + HOLD for the commit.
4. People + agents (docs/proposals/agent-collaboration.md); then a test build + HOLD for the
   commit (asked 2026-11-28); then the publishing pass (history scan,
   licence files, checks, legal review) and the first release. 4b. Procedures (proposals/procedures.md,
   accepted). 5. LikeC4 (spike, then blocks).
6. Version history (docs/proposals/version-history.md) + retention settings (config.toml
   history_full_days 30, history_keep_days unset = forever). 7. Later: insights (proposals/insights.md, accepted; before app sync), app sync, notifications
   (proposals/notifications.md, accepted), calendar, mobile, sharing; last: approvals (proposals/approvals.md, accepted; then the proxy, its §3.5).

Procedures (SOPs with branches): docs/proposals/procedures.md, status proposal; settled: branches
from the start, vault-wide + per project (decision 2026-11-27-procedures-have-branches-…). Its §Q0–Q5
await the product owner (Q0 answered: marked anywhere, same model as projects; Q5: queue
position, recommended after people + agents). Not built until answered.

## Open questions for the product owner

None open: both batches answered 2026-11-28 (decisions 2026-11-28-morning-answers-…, -second-…);
`discipline assumptions` is empty; what is left to build from them is queue item 2c.

## In progress

- HOLD since 22:12, 2026-11-28: nothing running. Test build 1b (AppImage 22:10) = test build 1 +
  the product owner's two faults fixed (status menu without To do/Done, decision 2026-11-28-the-
  status-menu-offers-only-…; sidebar Projects filter as a menu button) + tabs/placeholders fit.
  Verified: review loop (3 fixed), gate 929 app + 55 wasm, e2e web 113 + desktop 56 (desktop
  locales now built by fixtures.ts localeEnv), AppImage. Waiting for their commit; then 3a, 3b.
  Open for them: review question app-ui-tasks#1 (no status button in a vault with statuses = [],
  built as assumed); 5 assumptions (`discipline assumptions`). Commit messages I suggest carry no
  Co-Authored-By line (USER.md, 2026-11-28).
- Step 3 verified 19:51 (gate 914 app tests, review all 173 pairs current, e2e web 89 + desktop 44,
  smoke, AppImage). Open, non-blocking: CLI init's English status names (assumed, R-3.1.65).
- People + agents: steps 1, 2, 3 verified alone, 4+5 together. Name: Mimirbase stays.

## State

- **Done on this branch:** phases 1–2, the MVP (62f80ec) and the MVP+ round (HISTORY.md).
- **Committed:** c482b1b; the product owner commits.
- **Open questions (this branch only):** "Open questions for the product owner" above.
