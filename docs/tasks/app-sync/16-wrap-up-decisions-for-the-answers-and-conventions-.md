---
title: 'Wrap-up: decisions for the answers and conventions, STATUS and dependent proposals'' notes, review of the changed units, the full gate (step 11)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [docs, .agents/STATUS.md, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/06, app-sync/08, app-sync/09, app-sync/10, app-sync/12, app-sync/13, app-sync/14, app-sync/15] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [docs/proposals/app-sync.md] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-23T00:26:10.319Z'
base: 39014b6b983ac4e921901d7482a5bba46d29196d
built: '2026-12-23T00:46:00.965Z'
built-tree: cb2743e171e535c0969d27f1bc53335d101141ab
units: []
blocked-by:
---

## Brief

Build step 11, last: decisions for every answer and convention not yet recorded; `.agents/STATUS.md`
and the notes in the proposals app sync unblocks (§"What app sync unblocks"); the proposal's
"Built" section filled and its status set to `built`; the full gate green.

Read first: docs/proposals/app-sync.md (accepted; every §Q answered in "Q-a. Answers"), its
§5 "Tests and verification" and §3.14 "Spec changes in the build steps", CLAUDE.md, and the
decisions of 2026-12-19 and 2026-12-21 on app sync (`discipline decisions search app sync`).
Already built: step 8 (async `AsyncTransport`/`SyncClient::sync_async`, `block_on`; commit dab4780)
and step 3 (server: session cookie R-3.8.17, `POST /client-errors` R-3.8.18, `[web] dir`
R-3.8.19; commit b7c921b). Update the spec where behaviour changes, record conventions as decisions
or in "Built", and mark anything the proposal says "(verify)" that you could not verify as an
assumption (`discipline assumptions add`).

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Decisions: 2026-12-23-app-sync-live-co-editing-as-its-own-step-after-the-rest-pres (product,
  the owner's §Q14 to §Q22 of 2026-12-01, which no decision held) and
  2026-12-23-app-sync-s-last-conventions-a-device-token-reaches-the-whole (technical: the device
  token's scope, the real-phone check before a release, the wake by the clock with Tauri's events
  checked in its locked source). DECISIONS.md re-indexed.
- Corrected: R-3.6.176 and decision 2026-12-22-live-co-editing-… cited §Q14 (b); the owner's answer
  is (a), built as its own step after the others.
- The proposal: §Q14 to §Q22 marked answered, its decisions listed, "Built" filled (by step; what
  was built differently or not at all; the "(verify)" points). Its status stays `building`: task
  app-sync/17 is not built, and discipline takes tasks only from an accepted or building proposal.
- Found not built though answered: §Q11 (a)'s agent-token list and revoke in Settings → Agents, and
  §3.13a's Connect by URL (nothing in the app calls `/agent-tokens`); recorded in the proposal's
  "Built" and STATUS, for a follow-up task owning app/src and app/src-tauri.
- Notes in the proposals app sync unblocks: notifications, agent-collaboration (step 6),
  approvals, version-history, people-and-agents-list (its "(app sync)" row), headless-sync (not
  built with it). `.agents/STATUS.md` (phase 2, follow-ups) and SPEC §7 updated.
- docs/assumptions/app-sync.md A16: the Tauri check noted. The "(verify)" points still open stay
  A111 to A113; nothing was added with `discipline assumptions add` (a builder runs no
  state-changing assumptions command).
- Not done here: the review loop over the changed units and the full gate (`make check`), which the
  workflow runs; the slow suites are the main session's.
