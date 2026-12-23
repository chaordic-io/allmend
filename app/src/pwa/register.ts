// SPDX-License-Identifier: AGPL-3.0-or-later
// The page's side of the installable, offline web app (R-3.12.13, R-3.12.15; docs/proposals/
// app-sync.md §3.19): once the page has loaded, it registers the service worker that keeps the
// app's files and asks the browser to keep its storage (the vaults in OPFS, R-3.12.1) rather than
// clear it when space runs low. Neither is ever an error: a browser that refuses either still runs
// the app, which then opens only while its server can be reached, and its vaults download again
// after a wipe (§3.2a row 3).

/** Whether the browser keeps the app's files for use offline. */
export type OfflineUse = "kept" | "unavailable";

/** The service worker's address; its file is the build's `SERVICE_WORKER_FILE` (./precache.ts). */
export const SERVICE_WORKER_URL = "/sw.js";

/** The parts of `navigator` this module uses. */
export interface OfflineNavigator {
  readonly serviceWorker?: { register(url: string, options: RegistrationOptions): Promise<unknown> };
  readonly storage?: { persisted?(): Promise<boolean>; persist?(): Promise<boolean> };
}

/**
 * Registers the service worker. Unavailable outside a secure context (plain `http://` to anything
 * but this computer), in a browser without service workers, and where the browser refuses it, as
 * browsers do on a page whose certificate they don't trust (§3.11).
 */
export async function registerWorker(nav: OfflineNavigator, secure: boolean): Promise<OfflineUse> {
  if (!secure || nav.serviceWorker === undefined) return "unavailable";
  try {
    // `updateViaCache: "none"`: the browser asks the server for the worker on every check, never
    // its HTTP cache, so a new build is found at the next start.
    await nav.serviceWorker.register(SERVICE_WORKER_URL, { scope: "/", updateViaCache: "none" });
    return "kept";
  } catch {
    return "unavailable";
  }
}

/**
 * Asks the browser to keep this origin's storage (`navigator.storage.persist()`), unless it does
 * already: whether it does now. The browser decides; some ask the user (Firefox), others go by
 * how the site is used (Chromium, Safari).
 */
export async function askPersistentStorage(nav: OfflineNavigator): Promise<boolean> {
  const storage = nav.storage;
  if (storage?.persist === undefined) return false;
  try {
    if ((await storage.persisted?.()) === true) return true;
    return await storage.persist();
  } catch {
    return false;
  }
}

/** Resolves once the page's `load` has fired: the worker's downloads never compete with the app's own start. */
export function pageLoaded(win: Pick<Window, "addEventListener"> & { readonly document: Pick<Document, "readyState"> }): Promise<void> {
  if (win.document.readyState === "complete") return Promise.resolve();
  return new Promise((resolve) => {
    win.addEventListener(
      "load",
      () => {
        resolve();
      },
      { once: true },
    );
  });
}

/**
 * The web app's start, after the page has loaded: asks for persistent storage when the browser
 * keeps the app's vaults (`keepsFiles`, R-3.12.7), and registers the service worker. Whether the
 * app's files are kept for offline use.
 */
export async function keepForOffline(win: Window, keepsFiles: boolean): Promise<OfflineUse> {
  await pageLoaded(win);
  if (keepsFiles) void askPersistentStorage(win.navigator);
  return registerWorker(win.navigator, win.isSecureContext);
}
