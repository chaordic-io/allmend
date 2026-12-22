---
title: App sync's journeys are one set for the desktop and the web; the web journeys load the app from the sync server through an HTTPS proxy
date: 2026-12-22
kind: technical              # product | technical
decided-by: agent            # agent | together | people
people: []                   # who decided (names or roles); empty when an agent decided alone
area: [sync/app, tooling]    # one or two of the spec's areas, e.g. invoicing
spec: [R-3.8.17, R-3.8.19, R-3.12.8]
tests: [app/src/test/e2e/webSync.e2e.ts, app/src/test/e2e/appSync.e2e.ts, app/src/test/e2e/syncJourneys.ts]
superseded-by:               # set later: the file of the decision that replaced it
from: app-sync/08            # where it came from: docs/proposals/<name>.md, a task <proposal>/<NN>, an assumption <name>#aN; empty otherwise
---

## Trigger

Step 10 of the accepted app-sync proposal (task app-sync/08): the web end-to-end journeys 1–6 of
§5 on Chromium and WebKit, after the desktop's (step 7, appSync.e2e.ts).

## Decision

- **One set of journeys.** Journeys 1–6 live in `app/src/test/e2e/syncJourneys.ts`, defined for a
  client by `syncJourneys("desktop" | "web")`; `appSync.e2e.ts` and `webSync.e2e.ts` each call it
  once, and each journey is skipped in the other client's projects. What differs is named in one
  place: how the sign-in dialog is opened (the desktop's "Sign in to a server", the web's own
  server row, R-3.12.8) and whether it asks for an address, and the edits the app's person makes
  (below).
- **The web app is served by the sync server.** A web journey starts its `allmend-server` with
  `[web] dir` set to the production build (`app/dist`, R-3.8.19) and loads the page from it, so the
  app takes itself for served (R-3.12.8) and signs in by cookie, as on a real deployment; the
  suite's own `vite preview` is not used by these journeys (`LaunchOptions.origin`).
- **Through an HTTPS proxy.** The proxy that takes a journey offline or holds its event streams
  speaks HTTPS for the web journeys, with a self-signed certificate for 127.0.0.1 made by `openssl`
  at the start (the browser context is told to take it). Playwright's WebKit keeps no `Secure`
  cookie from `http://127.0.0.1` (every web journey failed at the first request after sign-in,
  "Signed out on the server"), where Chromium does; the session cookie is always `Secure`
  (R-3.8.17), and a real deployment is reached through TLS (deploy/README.md).
- **The app's own edits on the web.** The desktop journeys change the vault as another editor does,
  by writing its folder; the web app's vault is in the browser's storage, written only by the app,
  so the web journeys type the change in the app's editor: before "room" in the plan's task (the
  same words as the desktop's, "Book the big room for Friday"), and a line in "Landing page" while
  signed out. The plan is opened before the server goes offline: the editor's code is loaded from
  the server on first use, and nothing keeps the app's files offline until step 18 (the service
  worker).
- `make app-e2e-web` builds the CLI (another person's computer) and the server first, as
  `make app-e2e-desktop` does (`make e2e-programs`).

## Alternatives turned down

- **A second copy of the journeys for the web:** jscpd fails the gate on copied blocks, and two
  copies drift.
- **The page from `vite preview`, the API on the sync server:** the web app syncs only with the
  origin that serves it (R-3.12.8, §Q2 (a)) and its policy allows `connect-src 'self'`; this would
  test a deployment that can't exist.
- **The proxy dropping `Secure` from `Set-Cookie`:** the journeys would then pass with a cookie the
  server never sends.
- **Plain HTTP for Chromium, HTTPS for WebKit only:** one setup for both browsers is simpler and
  closer to a deployment.
- **Writing the browser's storage from the test, as the other web journeys do, for the app's own
  edits:** the app takes such a write in on its 3 s refresh, but neither counts it as waiting
  while signed out nor runs a round 1 s after it (it waits for focus or the 5-minute round), so
  journeys 2 and 6 failed on it. Another program's edit in a folder the user picked (R-3.12.1) is taken in the same way; this is reported for the web sync's owner rather than
  worked around here.
