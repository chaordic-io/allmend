---
title: 'Fix: members who join later are named, the members cache is written, the web''s found edits start a round'
proposal: docs/proposals/app-sync.md
status: ready                # draft | ready | building | built | blocked | dropped
owns: [app/src/shell, app/src/core, app/src-tauri/src/sync, crates/vault-core/src/sync, crates/vault-core/src/vault/members.rs, crates/vault-core/src/vault/members_tests.rs, crates/vault-wasm/src, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/07]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.6.23, R-3.6.68, R-3.1.83, R-3.12.1] # the docs/SPEC.md section(s)
acceptance: [app/src/shell/syncPeople.test.tsx] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
---

## Brief

Three bugs task app-sync/08's journeys found (2026-12-22); 08 waits on this task. Each fix gets a
regression test that fails without it (CLAUDE.md), and journey 1 in app/src/test/e2e/syncJourneys.ts
must then pass on web and desktop (`make app-e2e-*`; the journey checks the right behaviour already,
do not change its expectations).

1. Changes names a member who joined after the vault was synced. app/src/shell/syncPeople.tsx
   reloads people only when a vault turns synced after another state; a vault that stays synced
   (rounds go syncing, synced) never reloads, so a later member shows as their account id until the
   app restarts. Reload when the shown names miss an actor of the vault (an unknown `user:` id seen
   in Changes), or when a round pulled changes, throttled so a busy vault doesn't ask the server
   every round; pick the simplest that is correct and say why in the decision.
2. The members cache `.allmend/local/sync/members.json` (R-3.1.83, crates/vault-core/src/vault/
   members.rs MEMBERS_CACHE_PATH) is never written: only remote.rs removes it. So Settings → People
   on the web says "The members come from the sync server at the next sync." after syncing. Write it
   from the server's member list where the client learns it (vault-core, so web and desktop share it).
3. Web: a change found in the browser's storage by the 3 s refresh (app/src/core/wasm.ts) never calls
   `sync.localChanged`, so it isn't counted while signed out and no round runs 1 s later (R-3.12.1:
   another program's edit in a picked folder). Call it as the desktop does.

Also correct the decision of 2026-12-21 on the web app's server side: it says browsers accept the
Secure cookie on http://localhost, but Playwright's WebKit does not keep it from http://127.0.0.1
(found by task 08; noted in its journeys decision and deploy/README.md). Record that in the decision
(a dated note, not a rewrite).

Read first: docs/proposals/app-sync.md, CLAUDE.md, tasks app-sync/05, 07 and 08 and their decisions.

## Tests

<!-- How this task proves it works: the acceptance tests (named in `acceptance:`, which must exist and
change with the task), and the kinds it needs: property or fuzz tests for parsers, conversions and
invariants; tests against the real service for code that talks to one (E5); a regression test that
fails without the fix. `discipline tasks built` refuses code changed without a test, unless waived
with the reason (`--no-tests "<reason>"`). -->

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->
