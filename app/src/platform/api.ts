// SPDX-License-Identifier: AGPL-3.0-or-later
// What the UI needs from the platform it runs on, apart from vault content (that is CoreApi):
// the shell's version, the folder picker, the global quick-capture hotkey, and where internal
// errors are reported.
import type { CoreError } from "../core/errors";
import type { NotePath, VaultId } from "../core/types";
import type { AccountsApi } from "./accounts";
import type { AgentsApi } from "./agents";
import type { UpdatesApi } from "./updates";
import type { OfflineUse } from "../pwa/register";
import type { WebUpdatesApi } from "../pwa/webUpdates";
import type { LiveApi } from "../core/live";

/** The shell's answer to `app_info` (app/src-tauri/src/commands.rs). */
export interface AppInfo {
  readonly appVersion: string;
  /**
   * Whether this build is the release its version names: built by release.yml for the tag
   * `v<appVersion>`. A local or untagged build is not (Settings → Updates marks it; assumed
   * 2026-12-13, docs/assumptions/general.md#a6).
   */
  readonly released: boolean;
  /** The vault format version vault-core reads and writes. */
  readonly formatVersion: number;
  readonly quickCapture: QuickCaptureShortcut;
}

/**
 * The global quick-capture hotkey. It may fail to register: another app holds it, or the desktop
 * has no global-shortcut API (Wayland without the portal), where the fallback is binding a system
 * shortcut to `allmend add --gui` (docs/spec/06-ux.md "Desktop specifics").
 */
export interface QuickCaptureShortcut {
  readonly accelerator: string;
  readonly registered: boolean;
}

export interface PlatformApi {
  readonly kind: "desktop" | "web";
  /** Null when the platform has no shell to ask (the web build). */
  appInfo(): Promise<AppInfo | null>;
  /** Whether pickFolder can be offered at all. */
  readonly canPickFolder: boolean;
  /** Whether a vault can live in the browser's own storage (the web build). */
  readonly browserStorage: boolean;
  /** The web build in a browser that refuses its own storage, as a private window does (R-3.12.7). */
  readonly privateWindow: boolean;
  /** Asks the user for a vault folder; null when they cancel. */
  pickFolder(): Promise<string | null>;
  /**
   * Opens a vault file that is not a note in the system's app for it (desktop only; the core
   * refuses notes, `.allmend/` and anything outside the vault). Absent on the web, which downloads.
   */
  readonly openFile?: (vault: VaultId, path: NotePath) => Promise<void>;
  /**
   * Loads a remote `https` image a note embeds, once the user asked for it (R-3.6.36): the shell
   * fetches it (https only, an image type, at most 32 MiB) and the page shows it from a `blob:`
   * URL, so the desktop policy needs no remote image source. Absent on the web, where the page
   * shows the address itself (its policy allows `https:` images) after the same click.
   */
  readonly loadRemoteImage?: (url: string) => Promise<Blob>;
  /**
   * Opens a web address (`http` or `https`) a link points at, after the user clicked it
   * (R-3.6.13): the system browser on desktop (the shell refuses any other scheme), a new tab
   * on the web.
   */
  openWebLink(url: string): Promise<void>;
  /**
   * Opens the third-party notices the bundle carries (`THIRD-PARTY-NOTICES.txt`, R-3.6.145) in
   * the system's app for text files; `notFound` from a build that isn't bundled. Desktop only;
   * absent on the web, whose build is not handed out as a bundle.
   */
  readonly openThirdPartyNotices?: () => Promise<void>;
  /**
   * Connect: the agent apps on this computer, the connections made from this device, and
   * `allmend` in the terminal (R-3.6.75 to R-3.6.81). Desktop only; absent on the web, which says
   * to connect agents from the desktop app.
   */
  readonly agents?: AgentsApi;
  /**
   * The desktop shell's app menu (R-3.6.107), which macOS shows: its "Close Tab" (Cmd+W) asks the
   * page, which closes the shown tab or, with one tab left, the window. Absent on the web.
   */
  readonly menu?: ShellMenu;
  /**
   * The app's own updates (R-3.6.168): checked against GitHub's latest published release,
   * installed in place after asking. Desktop only; absent on the web.
   */
  readonly updates?: UpdatesApi;
  /**
   * Accounts on sync servers and the vaults' connections to them (R-3.4.32 to R-3.4.34): Settings →
   * Accounts and the sync rows of Settings → Vaults. Desktop only; the web app syncs with the
   * server that serves it (app-sync §Q2) and has none of this.
   */
  readonly accounts?: AccountsApi;
  /**
   * Whether the browser keeps the app's own files for use offline (its service worker, R-3.12.13):
   * Settings says so where it doesn't (§3.11, R-3.12.16). Web production builds only; absent on the
   * desktop, whose files are installed, and on a development server.
   */
  readonly offlineUse?: () => Promise<OfflineUse>;
  /**
   * The web app's own updates (R-3.12.17): it looks for a new build and restarts into it, from a
   * bar and Settings → Updates. Web production builds only; absent on the desktop, which has its
   * own updater (`updates`, R-3.6.168), and on a development server, which has no worker.
   */
  readonly webUpdates?: WebUpdatesApi;
  /**
   * Live co-editing (R-3.6.176 to R-3.6.178): who has which note open, and the live session of
   * the note shown. The web app served by a sync server, and the desktop app through its shell;
   * absent in a web app no server serves.
   */
  readonly live?: LiveApi;
  /** Called when the global quick-capture hotkey fires. */
  onQuickCapture(listener: () => void): () => void;
  /**
   * Reports an `internal` error (a bug) the UI hit in `operation` (R-3.6.35): into the desktop
   * shell's log; nowhere on the web until a server is connected. Never throws.
   */
  reportError(error: CoreError, operation: string): void;
}

/** The desktop shell's app menu (app/src-tauri/src/menu.rs). */
export interface ShellMenu {
  /** Called when the menu's "Close Tab" is chosen (Cmd+W on macOS). */
  onCloseTab(listener: () => void): () => void;
  /** Called with a vault's folder when it is chosen in the menu's "Open Recent" (R-3.6.149). */
  onOpenRecent(listener: (folder: string) => void): () => void;
  /** Closes the window, as its close button does. */
  closeWindow(): Promise<void>;
  /** The menu's labels in the user's language, by item (app/src/shell/appMenu.ts). */
  setLabels(labels: Readonly<Record<string, string>>): Promise<void>;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/** Checks the shell's `app_info` reply at the boundary instead of trusting a cast. */
export function decodeAppInfo(raw: unknown): AppInfo {
  if (!isRecord(raw)) throw new TypeError("app_info: not an object");
  const { appVersion, released, formatVersion, quickCapture } = raw;
  if (typeof appVersion !== "string") throw new TypeError("app_info: appVersion");
  if (typeof released !== "boolean") throw new TypeError("app_info: released");
  if (typeof formatVersion !== "number" || !Number.isInteger(formatVersion)) throw new TypeError("app_info: formatVersion");
  if (!isRecord(quickCapture)) throw new TypeError("app_info: quickCapture");
  const { accelerator, registered } = quickCapture;
  if (typeof accelerator !== "string" || typeof registered !== "boolean") throw new TypeError("app_info: quickCapture fields");
  return { appVersion, released, formatVersion, quickCapture: { accelerator, registered } };
}
