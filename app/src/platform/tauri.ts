// SPDX-License-Identifier: AGPL-3.0-or-later
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { CoreError, toCoreError } from "../core/errors";
import { reportIfInternal } from "../core/reporting";
import {
  ACCOUNT_COMMANDS,
  decodeAccount,
  decodeAccounts,
  decodeAgentToken,
  decodeAgentTokens,
  decodeCloudAgentToken,
  decodeCertificateCheck,
  decodeDevices,
  decodeImported,
  decodeInfo,
  decodeInviteOutcome,
  decodeCreatedInvite,
  decodeVaultInvites,
  decodeServerPage,
  decodeServerVaults,
  decodeSyncPeople,
  decodeVaultSync,
  toAccountsFailure,
  type AccountsApi,
} from "./accounts";
import {
  decodeCheckStarted,
  decodeCheckStatus,
  decodeConnections,
  decodeConnectOutcome,
  decodeDisconnect,
  decodeForget,
  decodeNothing,
  decodeOverview,
  decodePlan,
  decodePresence,
  decodeRecords,
  decodeSandbox,
  decodeTerminal,
  decodeUndo,
  type AgentsApi,
} from "./agents";
import { decodeAppInfo, type PlatformApi } from "./api";
import { createTauriLive } from "./live";
import type { LiveApi } from "../core/live";
import { decodeUpdateCheck, decodeUpdateProgress, type UpdatesApi } from "./updates";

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
export const SHELL_COMMANDS = { appInfo: "app_info", pickFolder: "pick_vault_folder", reportError: "report_client_error", openFile: "core_open_file", loadRemoteImage: "fetch_remote_image", openWebLink: "open_web_link", openThirdPartyNotices: "open_third_party_notices", takeCaptureRequest: "take_capture_request", closeWindow: "close_window", setMenuLabels: "set_menu_labels" } as const;
export const QUICK_CAPTURE_EVENT = "shell://quick-capture";
/** The app menu's "Close Tab" (app/src-tauri/src/menu.rs, R-3.6.107). */
export const CLOSE_TAB_EVENT = "shell://close-tab";
/** A vault chosen in the macOS menu's "Open Recent", with its folder (menu.rs `OPEN_RECENT_EVENT`, R-3.6.149). */
export const OPEN_RECENT_EVENT = "shell://open-recent";

/** The shell's update commands (app/src-tauri/src/update.rs, R-3.6.168). */
export const UPDATE_COMMANDS = { check: "update_check", download: "update_download", install: "update_install" } as const;

/**
 * The app's updates through `invoke`. A check that can't reach GitHub, a refused signature or a
 * failed install is expected and rejects with the shell's error; only `internal` is reported.
 */
export function createTauriUpdates(report: PlatformApi["reportError"]): UpdatesApi {
  return {
    check: () => invokeShell(report, "updateCheck", UPDATE_COMMANDS.check, {}, decodeUpdateCheck),
    download: (version, onProgress) => {
      const progress = new Channel<unknown>();
      progress.onmessage = (raw) => {
        const decoded = decodeUpdateProgress(raw);
        if (decoded !== null) onProgress(decoded);
      };
      return invokeShell(report, "updateDownload", UPDATE_COMMANDS.download, { version, progress }, () => undefined);
    },
    install: (version) => invokeShell(report, "updateInstall", UPDATE_COMMANDS.install, { version }, () => undefined),
  };
}

/** The connect engine's commands (app/src-tauri/src/connect/, R-3.6.75 to R-3.6.81). */
export const AGENT_COMMANDS = {
  overview: "agents_overview",
  plan: "agents_plan",
  sandbox: "agents_sandbox",
  connect: "agents_connect",
  connections: "agents_connections",
  records: "agents_records",
  disconnect: "agents_disconnect",
  undo: "agents_undo",
  forget: "agents_forget",
  presence: "agents_presence",
  terminal: "agents_terminal",
  terminalAdd: "agents_terminal_add",
  terminalUndo: "agents_terminal_undo",
  checkStart: "agents_check_start",
  checkStatus: "agents_check_status",
  checkCancel: "agents_check_cancel",
  setChangeCheck: "agents_set_change_check",
} as const;

/**
 * A shell command through `invoke`, its reply decoded. A refusal rejects with the shell's error as
 * a CoreError; an `internal` failure, or a reply the decoder refuses, is a bug of the shell and is
 * reported under `operation` (R-3.6.35) before it rejects.
 */
async function invokeShell<T>(
  report: PlatformApi["reportError"],
  operation: string,
  command: string,
  args: Record<string, unknown> | undefined,
  decode: (raw: unknown) => T,
): Promise<T> {
  try {
    return decode(await invoke<unknown>(command, args));
  } catch (raw: unknown) {
    reportIfInternal(report, raw, operation);
    throw toCoreError(raw);
  }
}

/**
 * The connect engine through `invoke`, each reply checked at the boundary. A refusal (a bad agent
 * name, a file that can't be read) is expected and rejects with the shell's error; a failure of
 * the shell itself or a reply that isn't what the contract says is a bug, reported (R-3.6.35).
 */
export function createTauriAgents(report: PlatformApi["reportError"]): AgentsApi {
  const call = <T>(command: string, args: Record<string, unknown> | undefined, decode: (raw: unknown) => T): Promise<T> =>
    invokeShell(report, command, command, args, decode);
  return {
    overview: () => call(AGENT_COMMANDS.overview, undefined, decodeOverview),
    plan: (request) => call(AGENT_COMMANDS.plan, { request }, decodePlan),
    sandbox: (request) => call(AGENT_COMMANDS.sandbox, { request }, decodeSandbox),
    connect: (request, token) => call(AGENT_COMMANDS.connect, { request: { ...request, token } }, decodeConnectOutcome),
    connections: () => call(AGENT_COMMANDS.connections, undefined, decodeConnections),
    records: () => call(AGENT_COMMANDS.records, undefined, decodeRecords),
    disconnect: (id) => call(AGENT_COMMANDS.disconnect, { id }, decodeDisconnect),
    undo: (id) => call(AGENT_COMMANDS.undo, { id }, decodeUndo),
    forget: (id) => call(AGENT_COMMANDS.forget, { id }, decodeForget),
    presence: (vault, agent) => call(AGENT_COMMANDS.presence, { vault, agent }, decodePresence),
    terminal: () => call(AGENT_COMMANDS.terminal, undefined, decodeTerminal),
    terminalAdd: () => call(AGENT_COMMANDS.terminalAdd, undefined, decodeTerminal),
    terminalUndo: () => call(AGENT_COMMANDS.terminalUndo, undefined, decodeTerminal),
    checkStart: (vault) => call(AGENT_COMMANDS.checkStart, { vault }, decodeCheckStarted),
    checkStatus: (vault, code) => call(AGENT_COMMANDS.checkStatus, { vault, code }, decodeCheckStatus),
    checkCancel: (vault, code) => call(AGENT_COMMANDS.checkCancel, { vault, code }, decodeNothing(AGENT_COMMANDS.checkCancel)),
    setChangeCheck: (seconds) => call(AGENT_COMMANDS.setChangeCheck, { seconds }, decodeNothing(AGENT_COMMANDS.setChangeCheck)),
  };
}

/**
 * The shell's accounts and sync connections through `invoke`, each reply checked. A refusal (a
 * wrong password, a server out of reach, a certificate to accept) rejects as an AccountsFailure the
 * UI words by its code; `internal`, or a reply the decoder refuses, is a bug and is reported
 * (R-3.6.35) before it rejects.
 */
export function createTauriAccounts(report: PlatformApi["reportError"]): AccountsApi {
  const call = async <T>(command: string, args: Record<string, unknown> | undefined, decode: (raw: unknown) => T): Promise<T> => {
    try {
      return decode(await invoke<unknown>(command, args));
    } catch (raw: unknown) {
      const failure = toAccountsFailure(raw);
      if (failure.code === "internal") {
        try {
          report(new CoreError("internal", failure.message), command);
        } catch {
          // A broken report must not hide the error it reports.
        }
      }
      throw failure;
    }
  };
  const nothing = () => undefined;
  const signIn = (command: string) => (request: Parameters<AccountsApi["signIn"]>[0]) =>
    call(
      command,
      {
        server: request.server,
        email: request.email,
        password: request.password,
        deviceName: request.deviceName === undefined || request.deviceName.trim() === "" ? null : request.deviceName,
        // Only a sign-up names an invite (R-3.8.2).
        ...(request.invite === undefined ? {} : { invite: request.invite }),
      },
      (raw) => decodeAccount(raw, command),
    );
  const text = (command: string) => (raw: unknown) => {
    if (typeof raw !== "string") throw new TypeError(`${command}: not a string`);
    return raw;
  };
  const flag = (command: string) => (raw: unknown) => {
    if (typeof raw !== "boolean") throw new TypeError(`${command}: not a boolean`);
    return raw;
  };
  const c = ACCOUNT_COMMANDS;
  return {
    list: () => call(c.list, undefined, decodeAccounts),
    signIn: signIn(c.signIn),
    signUp: signIn(c.signUp),
    signOut: (server) =>
      call(c.signOut, { server }, (raw) => {
        if (typeof raw !== "object" || raw === null || typeof (raw as { serverTold?: unknown }).serverTold !== "boolean") throw new TypeError(`${c.signOut}: serverTold`);
        return { serverTold: (raw as { serverTold: boolean }).serverTold };
      }),
    devices: (server) => call(c.devices, { server }, decodeDevices),
    revokeDevice: (server, deviceId) => call(c.revokeDevice, { server, deviceId }, flag(c.revokeDevice)),
    checkCertificate: (server) => call(c.checkCertificate, { server }, decodeCertificateCheck),
    acceptCertificate: (server, fingerprint) =>
      call(c.acceptCertificate, { server, fingerprint }, (raw) => {
        if (raw !== null && typeof raw !== "string") throw new TypeError(`${c.acceptCertificate}: not a string or null`);
        return raw;
      }),
    forgetCertificate: (server) => call(c.forgetCertificate, { server }, nothing),
    serverVaults: (server) => call(c.serverVaults, { server }, decodeServerVaults),
    upload: (vault, server, name) => call(c.upload, { vault, server, name: name ?? null }, nothing),
    link: (vault, server, vaultId) => call(c.link, { vault, server, vaultId }, nothing),
    open: (server, vaultId, folder) => call(c.open, { server, vaultId, folder }, decodeVaultSync(c.open)),
    checkNewFolder: (folder) => call(c.checkNewFolder, { folder }, nothing),
    disconnect: (vault) => call(c.disconnect, { vault }, nothing),
    people: (vault) => call(c.people, { vault }, decodeSyncPeople),
    findServer: (given) => call(c.findServer, { text: given }, text(c.findServer)),
    info: (server) => call(c.info, { server }, decodeInfo),
    acceptInvite: (server, token) => call(c.acceptInvite, { server, token }, decodeInviteOutcome),
    vaultInvites: (vault) => call(c.vaultInvites, { vault }, decodeVaultInvites),
    invite: (vault, email, role) => call(c.invite, { vault, email, role }, decodeCreatedInvite),
    revokeInvite: (vault, inviteId) => call(c.revokeInvite, { vault, inviteId }, nothing),
    serverPage: (server) => call(c.serverPage, { server }, decodeServerPage),
    setOperator: (server, userId, operator) => call(c.setOperator, { server, userId, operator }, nothing),
    setSignup: (server, mode) => call(c.setSignup, { server, mode }, nothing),
    setAccountDisabled: (server, userId, disabled) => call(c.setAccountDisabled, { server, userId, disabled }, nothing),
    removeAccount: (server, userId) => call(c.removeAccount, { server, userId }, nothing),
    exportVaultFile: (server, vaultId, fileName) => call(c.exportVaultFile, { server, vaultId, fileName }, flag(c.exportVaultFile)),
    importVaultFile: (server) => call(c.importVaultFile, { server }, decodeImported),
    agentTokens: (server) => call(c.agentTokens, { server }, decodeAgentTokens),
    revokeAgentToken: (server, id) => call(c.revokeAgentToken, { server, id }, nothing),
    issueAgentToken: (vault, agent, readOnly) => call(c.issueAgentToken, { vault, agent, readOnly }, (raw) => decodeAgentToken(raw)),
    issueCloudAgentToken: (vault, agent, readOnly) => call(c.issueCloudAgentToken, { vault, agent, readOnly }, decodeCloudAgentToken),
    forgetAgentToken: (server, agent) => call(c.forgetAgentToken, { server, agent }, flag(c.forgetAgentToken)),
    restoreAgentToken: (server, agent, role, vaultIds) => call(c.restoreAgentToken, { server, agent, role, vaultIds }, (raw) => decodeAgentToken(raw, c.restoreAgentToken)),
  };
}

/**
 * A shell event's listener, called only until `stop`: `ready` settles once the shell listens
 * (refused when it can't), and `active` says whether `stop` has not been called yet. A refused
 * listen is a failure of the shell, reported once here (R-3.6.35), whether or not anyone waits
 * on `ready`, so it never goes unhandled.
 */
function listenWhileActive(
  report: PlatformApi["reportError"],
  event: string,
  listener: (payload: unknown) => void,
): { readonly stop: () => void; readonly active: () => boolean; readonly ready: Promise<unknown> } {
  let active = true;
  const unlisten = listen(event, (heard) => {
    if (active) listener(heard.payload);
  });
  unlisten.catch((raw: unknown) => {
    reportIfInternal(report, raw, `listen:${event}`);
  });
  return {
    stop: () => {
      active = false;
      // A listen the shell refused has nothing to stop.
      unlisten.then((stop) => {
        stop();
      }, () => undefined);
    },
    active: () => active,
    ready: unlisten,
  };
}

export function createTauriPlatform(): PlatformApi {
  const report: PlatformApi["reportError"] = (error, operation) => {
    platform.reportError(error, operation);
  };
  const accounts = createTauriAccounts(report);
  let live: LiveApi | undefined;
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
    // The file goes through the vault's session, as a core call does; a server that can't be
    // reached or a refused scheme is expected. Only `internal` is reported (R-3.6.35).
    openFile: (vault, path) => invokeShell(report, "openFile", SHELL_COMMANDS.openFile, { vault, path }, () => undefined),
    loadRemoteImage: (url) => invokeShell(report, "loadRemoteImage", SHELL_COMMANDS.loadRemoteImage, { url }, (raw) => remoteImageBlob(raw as ArrayBuffer)),
    openWebLink: (url) => invokeShell(report, "openWebLink", SHELL_COMMANDS.openWebLink, { url }, () => undefined),
    openThirdPartyNotices: () => invokeShell(report, "openThirdPartyNotices", SHELL_COMMANDS.openThirdPartyNotices, {}, () => undefined),
    agents: createTauriAgents(report),
    updates: createTauriUpdates(report),
    accounts,
    // Live co-editing through the shell (R-3.6.176), started when the UI first asks for it.
    get live(): LiveApi {
      live ??= createTauriLive(accounts, report);
      return live;
    },
    menu: {
      onCloseTab: (listener) => listenWhileActive(report, CLOSE_TAB_EVENT, listener).stop,
      // The folder comes from the shell's own list; opening it goes through the same check (R-3.6.34).
      onOpenRecent: (listener) =>
        listenWhileActive(report, OPEN_RECENT_EVENT, (folder) => {
          if (typeof folder === "string") listener(folder);
        }).stop,
      closeWindow: () => invokeShell(report, "closeWindow", SHELL_COMMANDS.closeWindow, {}, () => undefined),
      setLabels: (labels) => invokeShell(report, "setMenuLabels", SHELL_COMMANDS.setMenuLabels, { labels }, () => undefined),
    },
    reportError: (error, operation) => {
      // A report that can't be delivered is dropped: reporting must never fail the UI.
      invoke(SHELL_COMMANDS.reportError, { code: error.code, operation, detail: error.message }).catch(() => undefined);
    },
    onQuickCapture(listener) {
      const subscription = listenWhileActive(report, QUICK_CAPTURE_EVENT, listener);
      // R-3.6.73: `allmend add --gui` started the app to open quick capture, before anything
      // listened. Asked only by a listener still active, so a remount doesn't lose it.
      void subscription.ready
        .then(() => (subscription.active() ? invoke<unknown>(SHELL_COMMANDS.takeCaptureRequest) : false))
        .then((pending) => {
          if (pending === true && subscription.active()) listener();
        })
        .catch(() => undefined);
      return subscription.stop;
    },
  };
  return platform;
}
