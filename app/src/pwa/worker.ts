// SPDX-License-Identifier: AGPL-3.0-or-later
// The service worker's entry, built on its own into `/sw.js` (vite.config.ts `installableWeb`;
// R-3.12.13). It imports only ./serviceWorker.ts and exports nothing, so it shares no code with the
// app and its chunk is a plain script, which every browser runs as a service worker. The build
// replaces the placeholder below with the app's files and their version.
import { readPrecache, serve, type WorkerScope } from "./serviceWorker";

/** What the build writes in: the JSON of a `Precache`. Left as is, nothing is kept. */
const PRECACHE = "__ALLMEND_PRECACHE__";

// Only in a service worker's scope: a page (or a test) that imports this module binds nothing.
if (typeof (globalThis as { ServiceWorkerGlobalScope?: unknown }).ServiceWorkerGlobalScope !== "undefined") serve(self as unknown as WorkerScope, readPrecache(PRECACHE));
