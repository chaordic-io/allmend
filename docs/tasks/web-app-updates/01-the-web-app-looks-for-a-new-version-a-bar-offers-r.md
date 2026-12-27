---
title: 'The web app looks for a new version, a bar offers Restart, Settings shows the version (web only)'
proposal: docs/proposals/web-app-updates.md
status: built                # draft | ready | building | built | blocked | dropped
owns: [app/src/pwa, app/src/shell/updates, app/src/shell/Shell.tsx, app/src/shell/views/SettingsView.tsx, app/src/platform/web.ts, app/src/platform/api.ts, app/src/runtime.ts, app/src/i18n/locales, app/src/test/e2e/webUpdates.e2e.ts, app/vite.config.ts, docs/SPEC.md] # the paths this task changes; nobody else edits them meanwhile
depends-on: []               # task ids (<proposal>/<NN>) that must be done first
exclusive: no                # yes: runs alone (renames across the code, dependency upgrades)
spec: [R-3.12.13, R-3.12.17] # the docs/SPEC.md section(s)
acceptance: [app/src/pwa, app/src/shell/updates, app/src/test/e2e/webUpdates.e2e.ts] # the tests or spec rules that show it works
tracker:                     # the issue in the team's tracker, if any (e.g. LIN-412)
started: '2026-12-26T22:57:44.044Z'
base: 8399d3c3513fd8eb72e46a4916025ffc7f874977
built: '2026-12-26T23:09:49.730Z'
built-tree: d3b5fde74fb118995a67792f260ee8d61bc1c0ef
units: [app-ui, app-ui-core, app-ui-tasks]
blocked-by:
---

## Brief

Build R-3.12.17 (docs/SPEC.md) as the decision
docs/decisions/2026-12-26-the-web-app-looks-for-a-new-version-itself-and-restarts-into.md and
docs/proposals/web-app-updates.md §3 describe it. Web only: nothing runs or shows in the desktop
shell (no worker; its own updater, R-3.6.168, stays as it is) or a development server.

- Worker (app/src/pwa/serviceWorker.ts): a `message` handler; a message asking the waiting worker
  to take over calls `skipWaiting()`. Its `activate` (old caches removed, `clients.claim()`) stays.
  It also answers a message asking its version with `precache.version`. Update R-3.12.13's comment
  at serviceWorker.ts:119.
- Page (app/src/pwa/, beside register.ts): from the registration, `update()` on
  `visibilitychange` to visible and every 60 min while visible (failures quiet); "ready" when a
  worker reaches `installed` while the page has a controller, or one is `waiting` at the start;
  `restart()`: `saveOpenEditors()` (app/src/shell/editor/openEditor.ts) and stop on false; then the
  message to the waiting worker; on `controllerchange` every page saves its editors and reloads
  (stays when its save fails). The build: the active worker's version, first 7 characters. Behind
  the platform API (app/src/platform/api.ts, web.ts) so the UI and tests don't touch `navigator`.
- The bar: bottom of the window, "A new version of Allmend is ready." + Restart, no close button,
  in Shell; while restarting the button is busy; a failed save says so in the bar (the editor says
  why). Role status/region with a name; it must not cover the phone layout's bottom controls, and
  respects the safe area (the iPhone home indicator).
- Settings → Updates on the web: "Version 0.2.0 (build 3f9a1c)" (app version as web.ts has it) and
  "Check for a new version" with checking / latest / ready (Restart) / couldn't check. Reuse
  app/src/shell/updates/Updates.tsx's patterns where it fits without bending the desktop flow.
- Copy in all twelve catalogues (app/src/i18n/locales), written natively per CLAUDE.md; de-CH no ß.
- Spec: R-3.12.17 and R-3.12.13 are written; adjust their wording only if the build shows them wrong,
  and say so.

## Tests

- Unit (vitest): the worker's messages; the page's checks with a fake registration and clock
  (start, visible again, hourly only while visible, a failing update() quiet); ready detection
  (installed with a controller, waiting at the start, none on a first install); restart saves first
  and stops on a failed save; controllerchange saves then reloads, and stays when the save fails;
  the bar (shown when ready, no close button, Escape doesn't close it); Settings → Updates states;
  nothing in the desktop platform.
- e2e (app/src/test/e2e/webUpdates.e2e.ts, web projects only, against the production build served
  by allmend-server from a copy of the build directory, as syncJourneys.ts's webJourneyServers
  does): open the app in two pages; change the served copy (a kept file and the version in sw.js)
  so it is a new build; Settings → Check now finds it, the bar shows; also found by the page
  becoming visible again; Restart reloads both pages and Settings shows the new build.

## Built

<!-- Filled in while building: conventions taken without asking, and each assumption made where the
spec was silent (its item in docs/assumptions/), so they can be confirmed or changed. -->

Conventions (technical; decision
docs/decisions/2026-12-26-web-app-updates-the-page-shares-only-types-with-the-service-.md):
- The page's side is app/src/pwa/webUpdates.ts (`createWebUpdates` on fakes, `watchWebUpdates` on
  the window), on the platform as `webUpdates` (api.ts, web.ts), built in runtime.ts for a
  production web build only (`createRuntime`'s new `updates` parameter). register.ts is unchanged:
  the registration comes from `navigator.serviceWorker.getRegistration("/")` once the worker is kept.
- Messages `{type: "allmend:take-over"}` and `{type: "allmend:version"}` (answered `{version}` on a
  MessageChannel port, 3 s wait); the page imports only types from serviceWorker.ts, so `sw.js`
  stays one plain script.
- The start's look is an explicit `update()` once the registration is known; hourly is a 60-minute
  interval that looks only while the page is visible.
- `controllerchange` reloads only a page a worker served before, or the page that asked: a first
  install's `clients.claim()` reloads nothing. A page whose save fails there shows the "couldn't
  be saved" bar; its Restart then saves and reloads.
- Restart with no waiting worker left (another page took it over) saves and reloads.
- Catalogue keys `webUpdate.*`; the section's heading reuses `update.heading` ("Updates").
- The bar's styles are app/src/shell/updates/webUpdates.css (styles.css is outside the task's
  paths): centred at the bottom like the print bar, above the phone's capture button, z-index 38
  (below dialogs and toasts, above the phone's full-screen detail), never printed.
- The bar's region (`role="status"`, named "New version") is there, empty, from the start, so a
  screen reader hears the bar as it appears.

Assumptions (spec silent; reported for the workflow):
- Where the browser keeps no worker, Settings → Updates shows "Version x" alone, no build and no
  "Check for a new version" (marked assumed in R-3.12.17).
- On a phone the bar sits above the capture button; a toast shown meanwhile covers it for its
  moment.
- Once Restart has asked the new version to take over, its button stays busy until the page
  reloads; there is no time limit after which it gives up.

