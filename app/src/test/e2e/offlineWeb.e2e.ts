// SPDX-License-Identifier: AGPL-3.0-or-later
// The installable, offline web app (docs/proposals/app-sync.md §3.19, §5 "Phone"; step 18;
// R-3.12.13 to R-3.12.15), in Chromium and WebKit: the production web build served by a real
// `allmend-server` (`[web] dir`, R-3.8.19) on a real store (SeaweedFS in a container, E5), reached
// through syncServer.ts's proxy, which a journey takes offline by closing every connection.
// - Opening offline: the app keeps its own files with its service worker and asks for persistent
//   storage; with the server gone it opens again, mounts its vault, loads the editor's code and
//   writes a note, while a request to the server still fails (no server data in the worker).
//   The proxy speaks plain HTTP here: `http://127.0.0.1` is a secure context, where a worker
//   registers, while browsers register none on a page whose certificate they don't trust (§3.11),
//   as the HTTPS proxy's self-signed one is.
// - The wiped storage (§3.2a row 3): a signed-in browser whose site data is all cleared (its
//   vaults, the cookie, the worker) signs in again and downloads the vault from the server with
//   Open from server; the vault is the server's. HTTPS here, for the `Secure` session cookie
//   (decision 2026-12-22-app-sync-s-journeys-are-one-set-for-the-desktop-and-the-web-).
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test offlineWeb --project=web-chromium --project=web-webkit`.
import type { Page } from "@playwright/test";
import { openNoteAtEnd, type AppDriver } from "./app";
import { expect, test, type Launched, type LaunchOptions } from "./fixtures";
import { BO, openFromServer, openSignIn, settings, signInDialog, signUpAndUpload, WEB_DIR } from "./syncJourneys";
import { person, serverFile, startServer, startStore, type ServerOptions, type Store, type SyncServer } from "./syncServer";

/** Counts the page's `navigator.storage.persist()` calls in the tab's session storage, across reloads. */
const COUNT_PERSIST = `(() => {
  const storage = navigator.storage;
  if (!storage || typeof storage.persist !== "function") return;
  const persist = storage.persist.bind(storage);
  storage.persist = () => {
    sessionStorage.setItem("e2e-persist", String(Number(sessionStorage.getItem("e2e-persist") || "0") + 1));
    return persist();
  };
})();`;

/** The page's live page, which only the web projects have. */
function pageOf(launched: Launched): Page {
  if (launched.page === undefined) throw new Error("a web journey has a page");
  return launched.page;
}

/** Waits until the app's shell is there and a vault is mounted: the vault menu's button names it. */
async function mounted(app: AppDriver): Promise<void> {
  await app.waitFor({ role: "button", name: /^Vault: / }, 30_000);
}

/**
 * A text file of the vault downloaded from the server into this browser (`server-<id>` in OPFS,
 * R-3.12.12), or null while there is none.
 */
function downloaded(page: Page, path: string): Promise<string | null> {
  return page.evaluate(`(async () => {
    const root = await navigator.storage.getDirectory();
    for await (const [name, entry] of root.entries()) {
      if (!name.startsWith("vault-server-") || entry.kind !== "directory") continue;
      try {
        let folder = entry;
        const parts = ${JSON.stringify(path)}.split("/");
        const file = parts.pop();
        for (const part of parts) folder = await folder.getDirectoryHandle(part);
        return await (await (await folder.getFileHandle(file)).getFile()).text();
      } catch (e) {
        if (e.name !== "NotFoundError" && e.name !== "NotReadableError") throw e;
      }
    }
    return null;
  })()`);
}

/**
 * Clears everything the site keeps in this browser, as "Clear site data", Safari's 7-day rule or
 * a new phone leaves it: the private file system (the vaults), local and session storage,
 * IndexedDB, the worker's caches and the worker itself, then the cookies. Run on a page of the
 * server that is not the app (`/healthz`), so no tab of the app holds the storage meanwhile.
 */
async function wipeSiteData(page: Page): Promise<void> {
  await page.goto("/healthz");
  await page.evaluate(`(async () => {
    const root = await navigator.storage.getDirectory();
    const names = [];
    for await (const [name] of root.entries()) names.push(name);
    for (const name of names) await root.removeEntry(name, { recursive: true });
    localStorage.clear();
    sessionStorage.clear();
    for (const db of await indexedDB.databases()) if (db.name) await new Promise((done, fail) => { const r = indexedDB.deleteDatabase(db.name); r.onsuccess = done; r.onerror = fail; r.onblocked = done; });
    for (const name of await caches.keys()) await caches.delete(name);
    for (const registration of await navigator.serviceWorker.getRegistrations()) await registration.unregister();
  })()`);
  await page.context().clearCookies();
}

test.describe("app-sync step 18: the installable, offline web app", () => {
  // One store for the file's journeys, started by the first.
  let store: Promise<Store> | null = null;
  test.afterAll(async () => {
    if (store !== null) (await store).stop();
  });

  /** A journey on a server of its own that serves the web build, which the app is loaded from; the server must log no error (E9). */
  const journey = (title: string, server: ServerOptions, launchOptions: LaunchOptions, body: (launched: Launched, server: SyncServer) => Promise<void>): void => {
    test(title, async ({ launch }, testInfo) => {
      test.skip(!testInfo.project.name.startsWith("web-"), "the web app's journey");
      test.setTimeout(300_000);
      const running = await startServer(await (store ??= startStore()), `e2e-offline-${String(Date.now())}`, { webDir: WEB_DIR, ...server });
      try {
        await body(await launch({ ...launchOptions, origin: running.appUrl }), running);
        expect(running.errorLines()).toEqual([]);
      } finally {
        await running.stop();
      }
    });
  };

  journey("opens offline from its service worker, asks for persistent storage, and keeps nothing of the server's", { tls: false }, { initScript: COUNT_PERSIST }, async (launched, server) => {
    const { app, vault } = launched;
    const page = pageOf(launched);
    // Installable: the manifest and the home-screen icons are served, as the server serves them.
    const served = await page.evaluate(async () => {
      const manifest = await fetch("/manifest.webmanifest");
      const icon = await fetch("/icons/apple-touch-icon.png");
      return {
        manifest: manifest.headers.get("content-type"),
        name: ((await manifest.json()) as { name?: string }).name,
        icon: icon.headers.get("content-type"),
        width: new DataView(await icon.arrayBuffer()).getUint32(16),
        linked: document.querySelector('link[rel="manifest"]')?.getAttribute("href"),
      };
    });
    expect(served).toEqual({ manifest: "application/manifest+json", name: "Allmend", icon: "image/png", width: 180, linked: "/manifest.webmanifest" });
    // The worker has kept the app's files and answers this page; persistent storage was asked for.
    await expect.poll(() => page.evaluate(() => navigator.serviceWorker.controller !== null), { message: "no service worker controls the page", timeout: 120_000 }).toBe(true);
    expect(await page.evaluate(async () => (await caches.keys()).filter((name) => name.startsWith("allmend-app-")).length)).toBe(1);
    expect(Number(await page.evaluate(() => sessionStorage.getItem("e2e-persist")))).toBeGreaterThan(0);

    // The server goes away, and the app opens again all the same.
    server.setMode("offline");
    await app.reload();
    await mounted(app);
    // The editor's code, loaded only when a note opens, comes from the worker too.
    await openNoteAtEnd(app, "Landing page");
    await app.press("Enter");
    await app.type({ role: "textbox", name: "Text of Landing page" }, "Written offline.");
    await expect.poll(() => vault.read("Landing page.md"), { timeout: 15_000 }).toContain("Written offline.");
    // The worker answers only the app's files: the server's own answers still need the server.
    expect(await page.evaluate(() => fetch("/healthz", { cache: "no-store" }).then(() => "answered", () => "failed"))).toBe("failed");
    server.setMode("open");
  });

  journey("after the browser's storage is wiped, signing in again downloads the vault from the server (§3.2a row 3)", { tls: true }, {}, async (launched, server) => {
    const { app } = launched;
    const page = pageOf(launched);
    const vaultId = await signUpAndUpload(launched, server);
    // A line that reaches the server before the wipe: after it, only the server has it.
    await openNoteAtEnd(app, "Landing page");
    await app.press("Enter");
    await app.type({ role: "textbox", name: "Text of Landing page" }, "Kept on the server.");
    const bo = await person(server, BO, "e2e", false);
    await expect.poll(() => serverFile(server, bo, vaultId, "Landing page.md"), { timeout: 30_000, intervals: [500] }).toContain("Kept on the server.");

    await wipeSiteData(page);
    await page.goto("/");
    // Nothing is left in this browser: no vault, and signed out.
    await app.waitFor({ role: "button", name: "Open a vault" }, 30_000);
    await settings(app);
    await app.waitFor({ role: "button", name: "Sign in", within: { role: "listitem", name: server.appUrl } }, 15_000);

    // Signing in again and Open from server bring the vault back from the server.
    await openSignIn(app, server);
    await signInDialog(app, server, BO, "Sign in");
    await app.waitForText(`Signed in as ${BO}`, 15_000);
    await openFromServer(app);
    await expect.poll(() => downloaded(page, "Landing page.md"), { timeout: 30_000 }).toContain("Kept on the server.");
  });
});
