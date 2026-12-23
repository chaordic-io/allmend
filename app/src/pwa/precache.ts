// SPDX-License-Identifier: AGPL-3.0-or-later
// What the build (vite.config.ts `installableWeb`) keeps for offline use and writes into the
// service worker (R-3.12.13). Pure, so the build and the tests share it; it runs under Node in the
// build, so it uses neither the page's nor Node's own APIs.

/** The service worker's file, at the origin's root so its scope is the whole app. */
export const SERVICE_WORKER_FILE = "sw.js";

/** The text in ./worker.ts that the build replaces with the precache list. */
export const PRECACHE_PLACEHOLDER = "__ALLMEND_PRECACHE__";

/**
 * The app's files to keep, as paths from the origin's root, sorted: every file of the build but
 * source maps (only a debugger reads them) and the worker itself (the browser keeps it).
 */
export function precacheFiles(files: Iterable<string>): string[] {
  return [...new Set([...files].map((file) => file.split("\\").join("/").replace(/^\/+/, "")))]
    .filter((file) => file !== "" && !file.endsWith(".map") && file !== SERVICE_WORKER_FILE)
    .sort()
    .map((file) => `/${file}`);
}

/**
 * The worker's code with the placeholder replaced by the precache list (the JSON of
 * `{version, files}`, as a string literal). The placeholder must be there exactly once: a build
 * whose worker lost it would keep nothing, so it fails instead.
 */
export function writePrecache(code: string, precache: { readonly version: string; readonly files: readonly string[] }): string {
  const literal = new RegExp(`(["'\`])${PRECACHE_PLACEHOLDER}\\1`, "g");
  const found = code.match(literal)?.length ?? 0;
  if (found !== 1) throw new Error(`the service worker has the precache placeholder ${String(found)} times, not once`);
  const json = JSON.stringify(JSON.stringify({ version: precache.version, files: precache.files }));
  return code.replace(literal, () => json);
}
