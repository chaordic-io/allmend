---
title: 'Installable and offline web: manifest, service worker, persistent storage, iOS icons, offline and wiped-storage e2e, the Tailscale guide (step 18)'
proposal: docs/proposals/app-sync.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src, app/public, app/vite.config.ts, app/index.html, docs/guides, docs/SPEC.md, docs/spec, docs/decisions, docs/DECISIONS.md, docs/assumptions] # the paths this task changes; nobody else edits them meanwhile
depends-on: [app-sync/08]    # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: []                     # the docs/SPEC.md section(s)
acceptance: [app/src/test/e2e/offlineWeb.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-22T21:15:46.354Z'
base: a8978b07ab48a252ca850644b6139711d29b65e0
built: '2026-12-22T22:29:58.366Z'
built-tree: caf5ee23e1e35316285f3d07578a95e3dcbcef0f
units: [app-ui, app-ui-core, app-ui-editor, app-ui-tasks]
blocked-by:
---

## Brief

Build step 18: §3.19 installable and offline web: web app manifest, a service worker for the
app's own files (no server data in it), persistent storage requested, iOS home-screen icons; e2e for
opening offline and the wiped-storage journey (§3.2a row 3); §3.20's guide for a home server on
Tailscale (docs/guides/). Items marked "(verify)" for iOS Safari that can't be checked here become
assumptions for the owner to check on a phone. Spec 3.12 and 06.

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

- `app/src/test/e2e/offlineWeb.e2e.ts` (acceptance; Chromium and WebKit, a real `allmend-server` with
  `[web] dir` on SeaweedFS): the manifest and the 180 px icon are served; the worker controls the
  page, keeps one `allmend-app-` cache and persistent storage is asked for; with the server gone the
  app opens again, loads the editor and writes a note while `/healthz` still fails; after the site
  data is wiped, signing in again and Open from server bring the vault back (§3.2a row 3).
- Unit tests: `app/src/pwa/{serviceWorker,precache,icons,register,worker}.test.ts`,
  `app/src/shell/settings/OfflineNote.test.tsx`, `app/src/runtime.test.ts`.
- Regression (gate under load, 2026-12-22): `NoteEditor.test.tsx`'s `[[` task-link tests waited
  100 ms outside act and left the language switch's reloads unsettled, so a TaskList update logged
  an act warning; the wait is inside act and the test settles after the switch.

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

- Decision `docs/decisions/2026-12-22-the-web-app-keeps-its-own-files-with-a-service-worker-of-its.md`:
  our own service worker built by a Vite plugin (`installableWeb`), no Workbox; icons drawn at build
  from `app/public/icon.svg`; the demo build leaves the plugin out.
- Spec: R-3.12.13 to R-3.12.16 in docs/SPEC.md; docs/spec/06-ux.md "Web specifics".
- Assumptions (docs/assumptions/app-sync.md): A105 when persistent storage is asked for; A106 no
  Install prompt of our own; A107 a new version takes over once no page is open; A108 the worker
  keeps every build file but source maps; A109 the Settings note's place; A110 the guide in
  docs/guides/ (deploy/README.md doesn't link to it yet); A111 iOS Safari (verify on a phone);
  A112 no worker on an untrusted certificate (verify per browser); A113 `tailscale serve`
  (verify against Tailscale's docs); A114 theme colours.
