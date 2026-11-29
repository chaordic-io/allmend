import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { toCoreError } from "../core/errors";
import { reportIfInternal } from "../core/reporting";
import { decodeAppInfo, type PlatformApi } from "./api";

/**
 * The shell's answer to `fetch_remote_image` (app/src-tauri/src/remote.rs): the media type, a
 * line feed, then the image's bytes; as a blob of that type.
 */
export function remoteImageBlob(body: ArrayBuffer): Blob {
  const bytes = new Uint8Array(body);
  const end = bytes.indexOf(0x0a);
  if (end <= 0) throw new TypeError("fetch_remote_image: no media type");
  const type = new TextDecoder().decode(bytes.subarray(0, end));
  if (!type.startsWith("image/")) throw new TypeError("fetch_remote_image: not an image type");
  return new Blob([bytes.slice(end + 1)], { type });
}

/** Shell commands and events (app/src-tauri/src/commands.rs, lib.rs). */
export const SHELL_COMMANDS = { appInfo: "app_info", pickFolder: "pick_vault_folder", reportError: "report_client_error", openFile: "core_open_file", loadRemoteImage: "fetch_remote_image", openWebLink: "open_web_link", takeCaptureRequest: "take_capture_request" } as const;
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
    loadRemoteImage: async (url) => {
      try {
        return remoteImageBlob(await invoke<ArrayBuffer>(SHELL_COMMANDS.loadRemoteImage, { url }));
      } catch (raw: unknown) {
        // A server that can't be reached or answers with no image is expected; only a failure
        // of the shell itself (`internal`) is a bug, reported as one (R-3.6.35).
        reportIfInternal(
          (error, operation) => {
            platform.reportError(error, operation);
          },
          raw,
          "loadRemoteImage",
        );
        throw toCoreError(raw);
      }
    },
    openWebLink: async (url) => {
      try {
        await invoke(SHELL_COMMANDS.openWebLink, { url });
      } catch (raw: unknown) {
        // A refused scheme or a system that can't open it is expected; only a failure of the
        // shell itself (`internal`) is a bug, reported as one (R-3.6.35).
        reportIfInternal(
          (error, operation) => {
            platform.reportError(error, operation);
          },
          raw,
          "openWebLink",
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
      // R-3.6.73: `allmend add --gui` started the app to open quick capture, before anything
      // listened. Asked only by a listener still active, so a remount doesn't lose it.
      void unlisten
        .then(() => (active ? invoke<unknown>(SHELL_COMMANDS.takeCaptureRequest) : false))
        .then((pending) => {
          if (pending === true && active) listener();
        })
        .catch(() => undefined);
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
