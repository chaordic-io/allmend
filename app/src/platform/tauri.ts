import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { toCoreError } from "../core/errors";
import { reportIfInternal } from "../core/reporting";
import { decodeAppInfo, type PlatformApi } from "./api";

/** Shell commands and events (app/src-tauri/src/commands.rs, lib.rs). */
export const SHELL_COMMANDS = { appInfo: "app_info", pickFolder: "pick_vault_folder", reportError: "report_client_error", openFile: "core_open_file" } as const;
export const QUICK_CAPTURE_EVENT = "shell://quick-capture";

export function createTauriPlatform(): PlatformApi {
  const platform: PlatformApi = {
    kind: "desktop",
    canPickFolder: true,
    browserStorage: false,
    privateWindow: false,
    appInfo: async () => decodeAppInfo(await invoke<unknown>(SHELL_COMMANDS.appInfo)),
    pickFolder: async () => {
      const picked = await invoke<unknown>(SHELL_COMMANDS.pickFolder);
      if (picked === null || typeof picked === "string") return picked;
      throw new TypeError("pick_vault_folder: not a string or null");
    },
    openFile: async (vault, path) => {
      try {
        await invoke(SHELL_COMMANDS.openFile, { vault, path });
      } catch (raw: unknown) {
        // The command goes through the vault's session, as a core call does: an internal
        // failure is a bug, and is reported like one (R-3.6.35).
        reportIfInternal(
          (error, operation) => {
            platform.reportError(error, operation);
          },
          raw,
          "openFile",
        );
        throw toCoreError(raw);
      }
    },
    reportError: (error, operation) => {
      // A report that can't be delivered is dropped: reporting must never fail the UI.
      invoke(SHELL_COMMANDS.reportError, { code: error.code, operation, detail: error.message }).catch(() => undefined);
    },
    onQuickCapture(listener) {
      let active = true;
      const unlisten = listen(QUICK_CAPTURE_EVENT, () => {
        if (active) listener();
      });
      return () => {
        active = false;
        void unlisten.then((stop) => {
          stop();
        });
      };
    },
  };
  return platform;
}
