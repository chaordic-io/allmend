// SPDX-License-Identifier: AGPL-3.0-or-later
import { isTauri } from "@tauri-apps/api/core";
import type { CoreApi } from "./core/api";
import { logCalls } from "./core/callLog";
import { createTauriCore } from "./core/tauri";
import { reportIfInternal, withErrorReports, type ErrorReport } from "./core/reporting";
import { createWasmCore, type WasmModule } from "./core/wasm";
import type { PlatformApi } from "./platform/api";
import { createTauriPlatform } from "./platform/tauri";
import { canKeepFiles } from "@vault-wasm/js/src/storage";
import { createWebPlatform } from "./platform/web";
import { createWebServer, webHeaders, type ClientErrorReport, type WebServer } from "./core/webServer";
import { createWebSync } from "./core/webSync";
import { createLive } from "./core/live";
import { createWebAccounts } from "./platform/webAccounts";
import { keepForOffline, type OfflineUse } from "./pwa/register";
import { watchWebUpdates, type WebUpdatesApi } from "./pwa/webUpdates";
import { saveOpenEditors } from "./shell/editor/openEditor";
import { version } from "../package.json";

const SERVED = "web-served-by-server";

/** How long the start waits for `/healthz` before it goes by the last visit: nothing local waits on the network (docs/spec/06-ux.md). */
export const PROBE_TIMEOUT_MS = 3000;

/**
 * Whether an `allmend-server` serves this page (R-3.12.8): its `/healthz` answers. When it can't
 * be reached, whether it did on an earlier visit, so a vault downloaded from it still opens and
 * waits to sync (assumed 2026-12-22, not confirmed). Only a definite answer settles it: a success
 * with the server's body, or another success or a 404 (a static host); a gateway's 5xx, a 408 or
 * a 429 while the server restarts behind its proxy, or no answer within `PROBE_TIMEOUT_MS`, is
 * the server out of reach.
 */
export async function servedByServer(fetchFn: (input: string, init: RequestInit) => Promise<Response> = (i, n) => globalThis.fetch(i, n)): Promise<boolean> {
  const remember = (served: boolean) => {
    try {
      if (served) window.localStorage.setItem(SERVED, "1");
      else window.localStorage.removeItem(SERVED);
    } catch {
      // Not remembered: asked again on the next visit.
    }
    return served;
  };
  const remembered = () => {
    try {
      return window.localStorage.getItem(SERVED) === "1";
    } catch {
      return false;
    }
  };
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  // A fetch that does not heed the signal still ends: the deadline settles the probe on its own.
  const deadline = new Promise<null>((resolve) => {
    timer = setTimeout(() => {
      controller.abort();
      resolve(null);
    }, PROBE_TIMEOUT_MS);
  });
  try {
    const probe = (async () => {
      const answer = await fetchFn("/healthz", { credentials: "same-origin", cache: "no-store", headers: webHeaders(), signal: controller.signal });
      if (!answer.ok && answer.status !== 404) return null;
      const body: unknown = answer.ok ? await answer.json().catch(() => null) : null;
      return typeof body === "object" && body !== null && (body as { status?: unknown }).status === "ok";
    })();
    const settled = await Promise.race([probe, deadline]);
    return settled === null ? remembered() : remember(settled);
  } catch {
    return remembered();
  } finally {
    clearTimeout(timer);
  }
}

/**
 * The web app's offline start (R-3.12.13, R-3.12.15): in a production build only, as a development
 * server has no service worker to register.
 */
function startOffline(keepsFiles: boolean): Promise<OfflineUse> | undefined {
  return import.meta.env.PROD ? keepForOffline(window, keepsFiles) : undefined;
}

/**
 * The web app's own updates (R-3.12.17), once its worker is registered (`use`): in a production
 * build only, as only it has a worker.
 */
function startUpdates(use: Promise<OfflineUse>): WebUpdatesApi {
  return watchWebUpdates(window, use, saveOpenEditors, version);
}

/**
 * Picks the adapters for where the app runs: inside a Tauri shell, or in a browser, after asking
 * the browser whether its own storage keeps files (R-3.12.7). In a browser it also starts keeping
 * the app's files for offline use (`offline`), which nothing waits for, and, where it does, looks
 * for new versions of them (`updates`).
 */
export async function createRuntime(
  inShell: boolean = isTauri(),
  keepsFiles: () => Promise<boolean> = canKeepFiles,
  loadWasm?: () => Promise<WasmModule>,
  server: () => Promise<WebServer | null> = async () => ((await servedByServer()) ? createWebServer() : null),
  offline: (keepsFiles: boolean) => Promise<OfflineUse> | undefined = startOffline,
  updates: (use: Promise<OfflineUse>) => WebUpdatesApi = startUpdates,
): Promise<{ core: CoreApi; platform: PlatformApi }> {
  // The probe of the server and the storage check side by side: neither waits for the other.
  const [web, keeps] = inShell ? [null, false] : await Promise.all([server(), keepsFiles()]);
  const sync = web === null ? undefined : createWebSync(web);
  const served = web === null || sync === undefined ? undefined : { accounts: createWebAccounts(web, sync), report: (r: ClientErrorReport) => web.reportError(r), live: createLive(sync) };
  const use = inShell ? undefined : offline(keeps);
  const platform = inShell ? createTauriPlatform() : createWebPlatform(keeps, undefined, served, use, undefined, use === undefined ? undefined : updates(use));
  // Internal errors go to the platform's report (R-3.6.35): the calls the UI makes, and the web
  // core's own refreshes, which no caller sees.
  const report: ErrorReport = (error, operation) => {
    platform.reportError(error, operation);
  };
  const core = inShell
    ? createTauriCore()
    : createWasmCore(loadWasm, {
        report: (raw, operation) => {
          reportIfInternal(report, raw, operation);
        },
        ...(sync === undefined ? {} : { sync }),
      });
  // The calls logged only while the performance harness asks (./core/callLog.ts).
  return { core: withErrorReports(logCalls(core), report), platform };
}
