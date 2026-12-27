// SPDX-License-Identifier: AGPL-3.0-or-later
// The web app's own updates (R-3.12.17; docs/proposals/web-app-updates.md §5), in Chromium and
// WebKit: the production web build, copied into a folder of the journey's own that a real
// `allmend-server` serves (`[web] dir`, R-3.8.19) on a real store (SeaweedFS in a container, E5).
// The app is open in two pages; the journey then changes the served copy into a new build (a kept
// file and the version in `sw.js`, as a deploy does), and:
// - Settings → "Check for a new version" finds it: Settings and the bar say a new version is
//   ready, in both pages;
// - Restart in the bar reloads both pages into it, and Settings shows the new build;
// - another new build is found by a page becoming visible again.
// Plain HTTP to 127.0.0.1, a secure context: browsers register no worker on a page whose
// certificate they don't trust (app-sync §3.11), as the HTTPS proxy's self-signed one is
// (offlineWeb.e2e.ts).
// Run: `make app-e2e-web`, or `npm run build` in app/, then in this folder
// `E2E_WEB=1 npx playwright test webUpdates --project=web-chromium --project=web-webkit`.
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";
import { WEB_DIR } from "./syncJourneys";
import { startServer, startStore, type Store } from "./syncServer";

const APP_VERSION = (JSON.parse(readFileSync(join(import.meta.dirname, "..", "..", "..", "package.json"), "utf8")) as { version: string }).version;
const READY = "A new version of Allmend is ready.";

/** The version the build wrote into `sw.js` (vite.config.ts `installableWeb`, the precache list as a string literal). */
const VERSION_IN_WORKER = /\\"version\\":\\"([0-9a-f]+)\\"/;

/** Turns the served copy in `dir` into a new build of `version`: a kept file changes, and so does the worker's version. */
function deploy(dir: string, version: string): void {
  const icon = join(dir, "icon.svg");
  writeFileSync(icon, `${readFileSync(icon, "utf8")}\n<!-- build ${version} -->\n`);
  const worker = join(dir, "sw.js");
  const code = readFileSync(worker, "utf8");
  if (!VERSION_IN_WORKER.test(code)) throw new Error("no version in the served sw.js");
  writeFileSync(worker, code.replace(VERSION_IN_WORKER, `\\"version\\":\\"${version}\\"`));
}

/** The version the served `sw.js` holds now. */
function servedVersion(dir: string): string {
  const found = VERSION_IN_WORKER.exec(readFileSync(join(dir, "sw.js"), "utf8"));
  if (found?.[1] === undefined) throw new Error("no version in the served sw.js");
  return found[1];
}

/** Waits until a worker serves `page`: its files are kept, and a later build is a new version. */
async function controlled(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => navigator.serviceWorker.controller !== null), { message: "no service worker controls the page", timeout: 120_000 }).toBe(true);
}

async function openSettings(page: Page): Promise<void> {
  await page.evaluate(() => {
    location.hash = "#/settings";
  });
  await expect(page.getByRole("heading", { name: "Updates" })).toBeVisible({ timeout: 15_000 });
}

const updatesSection = (page: Page) => page.getByRole("region", { name: "Updates" });
const bar = (page: Page) => page.getByRole("status", { name: "New version" });
const buildLine = (version: string) => `Version ${APP_VERSION} (build ${version.slice(0, 7)})`;

/**
 * As the browser says the page was hidden (another app in front) and is visible again: how many
 * times the page asked its worker's registration to look for a new version as it did. Counted on
 * the page's own `update()` calls, in the same moment, so the browser's own look after a
 * navigation (whenever it runs) is never counted (review app-ui#2).
 */
async function hideAndShow(page: Page): Promise<number> {
  return page.evaluate(() => {
    const proto = ServiceWorkerRegistration.prototype;
    let looks = 0;
    const update = Object.getOwnPropertyDescriptor(proto, "update");
    if (update === undefined) throw new Error("no ServiceWorkerRegistration.update");
    const original = update.value as (this: ServiceWorkerRegistration) => Promise<unknown>;
    Object.defineProperty(proto, "update", {
      ...update,
      value: function (this: ServiceWorkerRegistration) {
        looks += 1;
        return original.call(this);
      },
    });
    try {
      for (const state of ["hidden", "visible"]) {
        Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
        document.dispatchEvent(new Event("visibilitychange"));
      }
    } finally {
      Object.defineProperty(proto, "update", update);
    }
    return looks;
  });
}

test.describe("R-3.12.17: the web app looks for a new version and restarts into it", () => {
  let store: Promise<Store> | null = null;
  test.afterAll(async () => {
    if (store !== null) (await store).stop();
  });

  test("Check for a new version finds a new build, Restart reloads every page into it, and coming back to a page finds the next", async ({ launch }, testInfo) => {
    test.skip(!testInfo.project.name.startsWith("web-"), "the web app's journey");
    test.setTimeout(300_000);
    // A copy of the build of the journey's own, which it changes as a deploy would.
    const dir = mkdtempSync(join(tmpdir(), "vault-e2e-web-updates-"));
    cpSync(WEB_DIR, dir, { recursive: true });
    const server = await startServer(await (store ??= startStore()), `e2e-updates-${String(Date.now())}`, { webDir: dir, tls: false });
    try {
      const launched = await launch({ origin: server.appUrl });
      const first = launched.page;
      if (first === undefined) throw new Error("a web journey has a page");
      const second = await first.context().newPage();
      await second.goto("/");
      await controlled(first);
      await controlled(second);
      const started = servedVersion(dir);
      await openSettings(first);
      await expect(updatesSection(first).getByText(buildLine(started))).toBeVisible({ timeout: 15_000 });
      // Nothing new yet: the latest version, and no bar.
      await updatesSection(first).getByRole("button", { name: "Check for a new version" }).click();
      await expect(updatesSection(first).getByText("You have the latest version of Allmend.")).toBeVisible({ timeout: 30_000 });
      await expect(bar(first)).toBeEmpty();

      // A new build is served; Check for a new version finds it, and both pages show the bar.
      const next = "e2e0b01d00000001";
      deploy(dir, next);
      await updatesSection(first).getByRole("button", { name: "Check for a new version" }).click();
      await expect(updatesSection(first).getByText(READY)).toBeVisible({ timeout: 60_000 });
      await expect(bar(first).getByText(READY)).toBeVisible();
      await expect(bar(second).getByText(READY)).toBeVisible({ timeout: 30_000 });
      // The bar has nothing to close it with, and Escape leaves it.
      await expect(bar(first).getByRole("button")).toHaveText(["Restart"]);
      await first.keyboard.press("Escape");
      await expect(bar(first).getByText(READY)).toBeVisible();

      // Restart reloads both pages into the new build.
      const reloaded = Promise.all([first.waitForEvent("load", { timeout: 60_000 }), second.waitForEvent("load", { timeout: 60_000 })]);
      await bar(first).getByRole("button", { name: "Restart" }).click();
      await reloaded;
      await expect(updatesSection(first).getByText(buildLine(next))).toBeVisible({ timeout: 30_000 });
      await expect(bar(first)).toBeEmpty();
      await expect(second.getByRole("button", { name: /^Vault: / })).toBeVisible({ timeout: 30_000 });

      // The next build is found once a page becomes visible again, with no check asked for: the
      // page looks for it then (one `update()` as it is shown), and both pages show the bar.
      deploy(dir, "e2e0b01d00000002");
      expect(await hideAndShow(second)).toBe(1);
      await expect(bar(second).getByText(READY)).toBeVisible({ timeout: 60_000 });
      await expect(bar(first).getByText(READY)).toBeVisible({ timeout: 30_000 });
      // Nothing the app logged; the browser's own line for each signed-out question to the server
      // (its 401, R-3.12.8: this journey signs in to nothing) is no error of the app's.
      expect(launched.consoleErrors.filter((line) => !line.includes("status of 401"))).toEqual([]);
      expect(server.errorLines()).toEqual([]);
    } finally {
      await server.stop();
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
