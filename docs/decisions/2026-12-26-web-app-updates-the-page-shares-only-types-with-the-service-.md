---
title: 'Web app updates: the page shares only types with the service worker, finds its registration from the browser, and the bar''s styles sit beside it'
date: 2026-12-26
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [web]                  # one or two of the spec's areas, e.g. invoicing
spec: [R-3.12.13, R-3.12.17]  # the docs/SPEC.md section(s)
tests: [app/src/pwa/webUpdates.test.ts, app/src/pwa/serviceWorker.test.ts, app/src/shell/updates/WebUpdates.test.tsx, app/src/test/e2e/webUpdates.e2e.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: web-app-updates/01
---

## Trigger

Building R-3.12.17 (docs/tasks/web-app-updates/01): the page has to talk to its service worker
(take over, say its version), find the worker's registration, and draw a bar, without the
worker's build (vite.config.ts `installableWeb`, which refuses a `sw.js` that imports code) or
the code outside the task's paths changing.

## Decision

- **Messages, typed on both sides, one implementation each.** The worker
  (app/src/pwa/serviceWorker.ts) reads `{type: "allmend:take-over"}` (calls `skipWaiting()`) and
  `{type: "allmend:version"}` (answers `{version}` on the message's port) and nothing else. The
  page (app/src/pwa/webUpdates.ts) writes the same messages typed as the worker's `PageMessage`,
  importing only types from serviceWorker.ts: a value shared by the page and the worker would be
  split into a chunk both import, and `sw.js` must stay a plain script.
- **The registration from the browser.** Once `keepForOffline` says the worker is kept, the page
  asks `navigator.serviceWorker.getRegistration("/")`, checked at the boundary;
  app/src/pwa/register.ts is unchanged. The page's updates are a `WebUpdatesApi` on the platform
  (`webUpdates`), built in runtime.ts for a production web build only, so the UI and its tests
  never touch `navigator`.
- **A reload only for a new version.** On `controllerchange` a page saves and reloads only when a
  worker served it before or it asked for the take-over itself, so a first install's
  `clients.claim()` reloads nothing.
- **The version asked by message**, with a 3 s wait: a worker that doesn't answer (a build before
  this one) leaves the build out.
- **The bar's styles** in app/src/shell/updates/webUpdates.css, imported by WebUpdates.tsx (Vite
  puts them in the app's stylesheet), below dialogs and toasts, above the phone's full-screen
  detail.

## Alternatives turned down

- **Sharing the message constants as values** with the worker: the build would split them into a
  chunk `sw.js` imports, which the build refuses.
- **Returning the registration from `registerWorker`/`keepForOffline`**: changes their answers,
  which runtime.ts's and register.ts's callers and tests read as `OfflineUse`.
- **`navigator.serviceWorker.ready`** for the registration: it waits for an active worker, never
  resolving where the first install failed, so a later check could never run.
- **The build in the page's bundle**: the bundle can't hold the digest of the files it is part of
  (docs/proposals/web-app-updates.md §3).
- **Reloading on every `controllerchange`**: a page's first visit would reload as its first worker
  takes it.
- **The rules in app/src/styles.css**, beside the print bar's: outside the task's paths; they can
  move there whenever styles.css is edited next.
