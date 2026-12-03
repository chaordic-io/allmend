// SPDX-License-Identifier: AGPL-3.0-or-later
import { canPickFolder, pickFolder } from "@vault-wasm/js/src/storage";
import { registerFolder } from "../core/webStorage";
import { CoreError } from "../core/errors";
import type { PlatformApi } from "./api";
import { isWebAddress } from "./webAddress";

/**
 * The browser build: a folder the user picks where the browser can (File System Access API,
 * Chromium-based), and the browser's own storage where it keeps files (`keepsFiles`, from
 * `canKeepFiles`); a browser that doesn't is taken for a private window (R-3.12.7). A browser has
 * no global hotkey.
 */
export function createWebPlatform(
  keepsFiles: boolean,
  picker: { can: () => boolean; pick: (id: string) => Promise<unknown> } = { can: canPickFolder, pick: pickFolder },
): PlatformApi {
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
    // No server is connected in this version, so there is nowhere to report to (R-3.6.35).
    reportError: () => undefined,
  };
}
