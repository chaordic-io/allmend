---
title: 'Web e2e journeys 1-6 on Chromium and WebKit; smoke: the served web, a cookie round, an agent on the server (step 10)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src/test, deploy, Makefile, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/07, app-sync/18] # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [app/src/test/e2e/webSync.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T20:54:44.970Z'
base: 3cff4d7b8954ea4c12a2f05ead9a355e7c704d9c
built: '2026-12-22T21:14:30.446Z'
built-tree: d61fd0be17abd1267c119242b8cc3d66744319dc
units: [app-ui]
blocked-by:
---

## Brief

Build step 10: the web end-to-end journeys 1–6 of §5 on Chromium and WebKit against a real
`allmend-server` serving the web build (`[web] dir`), and the smoke additions (deploy/smoke.sh and
`make smoke`): the image ships the web build and serves it at `/`, a cookie sign-in and one sync
round, an agent token on the server. The server image's Dockerfile is deploy/allmend-server/Dockerfile.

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

- `app/src/test/e2e/webSync.e2e.ts` (acceptance): journeys 1–6 in `web-chromium` and
  `web-webkit`, the production build served by a real `allmend-server` (`[web] dir`) on SeaweedFS,
  loaded through an HTTPS proxy; the journeys themselves are `syncJourneys.ts`, shared with the
  desktop's `appSync.e2e.ts`. Run: `make app-e2e-web` (or `E2E_WEB=1 npx playwright test webSync
  --project=web-chromium --project=web-webkit` in `app/src/test/e2e` after `npm run build`).
- `deploy/smoke.sh` (`make smoke`): the web app at `/` with its script and WebAssembly, a cookie
  sign-in and sync round, logout, an agent on the server through `/mcp`.

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Journeys 1–6 are one set for both clients (`syncJourneys.ts`); decision
  2026-12-22-app-sync-s-journeys-are-one-set-for-the-desktop-and-the-web-.
- The web journeys' proxy speaks HTTPS with a self-signed certificate: WebKit keeps no `Secure`
  cookie from `http://127.0.0.1`.
- The web journeys make the app's person's edits in the app's editor, not by writing the browser's
  storage (which the web sync does not count as waiting nor sync 1 s later).
- The image builds the web app in two new stages and the compose file serves it; decision
  2026-12-22-the-server-image-builds-the-web-app-from-the-same-sources-an.
- Assumptions (reported to the workflow, not recorded by this task): the compose stack serves the
  web app by default; the image ships the web build without a third-party notices file.
