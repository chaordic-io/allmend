---
title: The web app looks for a new version itself and restarts into it from a bar; web only
date: 2026-12-26
kind: product                # product | technical
decided-by: people           # agent | together | people
people: [product owner]      # who decided (names or roles); empty when an agent decided alone
area: [web, ux]              # one or two of the spec's areas, e.g. invoicing
spec: [R-3.12.13, R-3.12.17]   # the docs/SPEC.md section(s)
tests: [app/src/pwa/webUpdates.test.ts, app/src/shell/updates/WebUpdates.test.tsx, app/src/test/e2e/webUpdates.e2e.ts]                   # the tests that pin it
superseded-by:               # set later: the file of the decision that replaced it
from: docs/proposals/web-app-updates.md
---

## Trigger

Told that a home-screen web app on iOS only moves to a new version once it is closed fully (the app
switcher), and that there is no way in the app to see or start it, the product owner asked: "can
we do something similar to todoist, where the webapp, and webapp only, checks for the latest
version, and allows us to refresh in app?" and added "Should also be webapp only, as the desktop
app will check once a day, and mobile apps should likely use app store update mechanism".
They then chose (2026-12-26): a bar that can't be closed; other open pages restart with it; checks
at the start, on coming back to the app and hourly; Settings shows the version with Check now.

## Decision

- **Web app only.** The browser build with its service worker (R-3.12.13) looks for a new version
  and offers to restart into it. The desktop app keeps its own updater (R-3.6.168, daily, asking
  first); the native mobile apps (0.3.0) are updated by their app stores. Neither gets this.
- **When it looks:** at each start (as the browser does already), each time the app becomes
  visible again (switching back to it on a phone included), and once an hour while it is visible.
  A check that fails (offline, the server not answering) says nothing.
- **What it shows:** once a new version is downloaded whole, a bar at the bottom of the window,
  "A new version of Allmend is ready." with Restart. It has no close button and stays until the
  user restarts; closing the app fully still moves to the new version at its next start.
- **Restart:** every open editor is saved first (E13); a note that can't be saved stops the
  restart, its editor saying why. The new version then takes over, and every open page of the app
  (other tabs and windows too) saves its editors and reloads into it.
- **Settings → Updates** in the web app: "Version 0.2.0 (build 3f9a1c)" and "Check for a new
  version", which says what it found (the latest version; a new one ready, with Restart; or that it
  couldn't check).

## Alternatives turned down

- **A bar with a close button** (recommended to the owner): turned down by the owner, who wants it to
  stay until restarted.
- **Only in Settings, no bar:** turned down; the point is to see it without looking.
- **Other pages showing their own Reload bar:** turned down for restarting with the first page: an old
  page can't keep working once its version's files are gone from the server and the cache.
- **Checking at the start only (today's behaviour):** a home-screen app on iOS stays suspended for
  days and would never look.
- **The same in the desktop app or the mobile apps:** each has its own update path (above).
- This reverses one alternative turned down on 2026-12-22
  (docs/decisions/2026-12-22-the-web-app-keeps-its-own-files-with-a-service-worker-of-its.md,
  "`skipWaiting` with a reload notice"). Its reasons are answered: every open page reloads at once,
  so none asks for the removed cache's chunks, and the owner asked for the notice's text in the
  twelve catalogues.

## Conventions taken during the build

Built as web-app-updates/01; the product owner confirmed its four choices on 2026-12-27 ("Choices
are fine, as long as message does not appear when offline/not connected to internet"): without a
worker Settings → Updates shows the version alone; on a phone the bar sits above the capture
button; Restart stays busy until the page reloads; dialogs cover the bar; the wording in the twelve
catalogues. No message appears offline: a failed check shows nothing, and the bar appears only for
a version downloaded whole. Only "Check for a new version", when pressed, says it couldn't check.
