import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { toCoreError } from "../core/errors";
import { reportIfInternal } from "../core/reporting";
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

export function createTauriPlatform(): PlatformApi {
  const report: PlatformApi["reportError"] = (error, operation) => {
    platform.reportError(error, operation);
  };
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
    agents: createTauriAgents(report),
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
