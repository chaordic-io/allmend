// SPDX-License-Identifier: AGPL-3.0-or-later
import { canPickFolder, pickFolder } from "@vault-wasm/js/src/storage";
import { registerFolder } from "../core/webStorage";
import { CoreError } from "../core/errors";
import type { PlatformApi } from "./api";
import type { AccountsApi } from "./accounts";
import type { ClientErrorReport } from "../core/webServer";
import { version } from "../../package.json";
import { isWebAddress } from "./webAddress";
import type { OfflineUse } from "../pwa/register";
import type { WebUpdatesApi } from "../pwa/webUpdates";
import type { LiveApi } from "../core/live";

/**
 * Whether the page is going away: from its `pagehide` (navigated away from, closed, or put in the
 * back-forward cache) until a `pageshow` brings it back.
 */
function pageLeaving(page: Pick<EventTarget, "addEventListener"> | undefined): () => boolean {
  let leaving = false;
  page?.addEventListener("pagehide", () => {
    leaving = true;
  });
  page?.addEventListener("pageshow", () => {
    leaving = false;
  });
  return () => leaving;
}

/**
 * The browser build: a folder the user picks where the browser can (File System Access API,
 * Chromium-based), and the browser's own storage where it keeps files (`keepsFiles`, from
 * `canKeepFiles`); a browser that doesn't is taken for a private window (R-3.12.7). A browser has
 * no global hotkey. Served by an `allmend-server`, it signs in to that server and syncs with it
 * (R-3.12.8): Settings → Accounts, a vault's sync, the error reports, and live co-editing
 * (R-3.6.176). A production build also looks for a new version of itself (`updates`, R-3.12.17).
 */
export function createWebPlatform(
  keepsFiles: boolean,
  picker: { can: () => boolean; pick: (id: string) => Promise<unknown> } = { can: canPickFolder, pick: pickFolder },
  served?: { readonly accounts: AccountsApi; readonly report: (report: ClientErrorReport) => Promise<void>; readonly live?: LiveApi },
  offline?: Promise<OfflineUse>,
  page: Pick<EventTarget, "addEventListener"> | undefined = globalThis.window,
  updates?: WebUpdatesApi,
): PlatformApi {
  const leaving = pageLeaving(page);
  return {
    kind: "web",
    canPickFolder: picker.can(),
    browserStorage: keepsFiles,
    privateWindow: !keepsFiles,
    appInfo: () => Promise.resolve(null),
    pickFolder: async () => {
      try {
        const storage = await picker.pick("vault");
        // The folder's own name names the vault, not a fixed word (a new vault's name too).
        const name = (storage as { name?: unknown }).name;
        return registerFolder(typeof name === "string" && name !== "" ? name : "vault", storage);
      } catch (error) {
        // The user closed the picker.
        if (error instanceof DOMException && error.name === "AbortError") return null;
        throw error;
      }
    },
    // A new tab that can't reach back into the app (R-3.6.13). Only an `http` or `https` address
    // opens, as in the desktop shell, refused with the shell's error (R-3.10.13).
    openWebLink: (url) => {
      if (!isWebAddress(url)) return Promise.reject(new CoreError("invalid", "not an http or https address", "url"));
      window.open(url, "_blank", "noopener,noreferrer");
      return Promise.resolve();
    },
    onQuickCapture: () => () => undefined,
    // To the server that serves the app, when there is one and this browser is signed in to it
    // (R-3.6.35, R-3.8.18); else nowhere. A report that fails is dropped. Nothing is reported
    // while the page is going away: the browser stops what the page had in flight as it leaves
    // (a round's Web Lock, its storage calls, its requests), which is no bug of the app's.
    reportError: (error, operation) => {
      if (leaving()) return;
      void served?.report({ code: error.code, operation, detail: error.message, appVersion: version });
    },
    ...(served === undefined ? {} : { accounts: served.accounts }),
    ...(served?.live === undefined ? {} : { live: served.live }),
    ...(offline === undefined ? {} : { offlineUse: () => offline }),
    ...(updates === undefined ? {} : { webUpdates: updates }),
  };
}
