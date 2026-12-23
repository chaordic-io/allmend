// SPDX-License-Identifier: AGPL-3.0-or-later
// App sync on the web (docs/proposals/app-sync.md §5 "E2e", journeys 1–6; app-sync step 10;
// R-3.8.17, R-3.8.19, R-3.12.8 to R-3.12.12), in Chromium and WebKit: the production web build
// served by a real `allmend-server` (`[web] dir`) on a real store (SeaweedFS in a container, E5)
// and loaded from it, so the app signs in by cookie to the server that serves it and syncs its
// vault in the browser's own storage (OPFS) with it.
// The page reaches the server through syncServer.ts's proxy, which speaks HTTPS with a self-signed
// certificate: the session cookie is `Secure` (R-3.8.17), and WebKit keeps no `Secure` cookie from
// plain `http://127.0.0.1`.
// The journeys are syncJourneys.ts's, shared with the desktop app's (appSync.e2e.ts); decision
// 2026-12-22-app-sync-s-journeys-are-one-set-for-the-desktop-and-the-web-.
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test webSync --project=web-chromium --project=web-webkit`.
import { syncJourneys } from "./syncJourneys";

syncJourneys("web");
