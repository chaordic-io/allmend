// SPDX-License-Identifier: AGPL-3.0-or-later
// App sync on the desktop (docs/proposals/app-sync.md §5 "E2e", journeys 1–6; R-3.4.30,
// R-3.6.23, R-3.6.70): the Tauri app signed in to a real `allmend-server` through Settings, its
// vault a folder on disk. The journeys are syncJourneys.ts's, shared with the web build's
// (webSync.e2e.ts).
import { syncJourneys } from "./syncJourneys";

syncJourneys("desktop");
