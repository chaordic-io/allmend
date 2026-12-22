// SPDX-License-Identifier: AGPL-3.0-or-later
// App sync on the web (docs/proposals/app-sync.md §5 "E2e", journeys 1–6; app-sync step 10;
// R-3.8.17, R-3.8.19, R-3.12.8 to R-3.12.12), in Chromium and WebKit: the production web build
// served by a real `allmend-server` (`[web] dir`) and loaded from it, so the app signs in by cookie
// to the server that serves it and syncs its vault in the browser's own storage (OPFS) with it.
// The journeys are syncJourneys.ts's, shared with the desktop app's (appSync.e2e.ts).
import { syncJourneys } from "./syncJourneys";

syncJourneys("web");
