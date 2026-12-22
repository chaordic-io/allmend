// SPDX-License-Identifier: AGPL-3.0-or-later
// Connect: what the desktop shell's connect engine (app/src-tauri/src/connect/) answers, and the
// checks that read its replies at the boundary (SPEC R-3.6.75 to R-3.6.81). Product names,
// commands, paths and file contents come from the engine as they are, never translated.
import { CONNECTIONS_LOCKS, type ConnectionsLock } from "../core/errors";
import type { VaultId } from "../core/types";

export const TARGET_IDS = ["claude-code", "copilot", "codex", "gemini", "claude-desktop", "cursor", "openclaw", "hermes", "goose"] as const;
export type TargetId = (typeof TARGET_IDS)[number];
/** "Another agent": Copy setup only (R-3.6.78). */
export type TargetChoice = TargetId | "other";

export const HINTS = ["restart", "newSession", "reload", "trust"] as const;
/** Which hint the live check adds after two minutes (R-3.6.79). */
export type Hint = (typeof HINTS)[number];

/** One row of the engine's target table (R-3.6.75). */
export interface AgentTarget {
  readonly id: TargetId;
  /** The product name, never translated. */
  readonly name: string;
  /** The agent name the setup uses unless the user changes it. */
  readonly defaultAgent: string;
  /** Found on this computer. */
  readonly detected: boolean;
  /** How Connect works on this OS; "copy": Copy setup only. */
  readonly connect: "command" | "file" | "copy";
  /** The file Connect edits, for a "file" row. */
  readonly configPath: string | null;
  /** Offers "Use in your sandbox" (recommended for these, R-3.6.80). */
  readonly sandbox: boolean;
  readonly hint: Hint;
}

export interface AgentsOverview {
  /** The `allmend` the setups run (the per-user copy, R-3.6.74); null: Copy setup only. */
  readonly cli: string | null;
  /** Detected first, then the rest. */
  readonly targets: readonly AgentTarget[];
}

export interface PlanRequest {
  readonly target: TargetChoice;
  readonly vault: VaultId;
  /** The name after `agent:`. */
  readonly agent: string;
  readonly readOnly: boolean;
}

export type PlannedChange =
  | { readonly kind: "file"; readonly path: string; readonly created: boolean; readonly diff: string }
  | { readonly kind: "command"; readonly command: string; readonly folder: string | null };

export const COPY_REASONS = ["unconfirmed", "noCli", "unreadable", "readOnly"] as const;
export type CopyReason = (typeof COPY_REASONS)[number];

/** What Connect would change, shown before anything changes (R-3.6.76). */
export interface AgentPlan {
  readonly target: TargetChoice;
  readonly vault: string;
  readonly agent: string;
  readonly readOnly: boolean;
  readonly serverName: string;
  /** The MCP server's command line on this computer. */
  readonly line: string;
  /** The config block for Copy setup. */
  readonly setup: string;
  readonly change: PlannedChange | null;
  /** Why `change` is null. */
  readonly copyReason: CopyReason | null;
  /** Passed back to connect, which refuses when the file changed since. */
  readonly token: string;
}

/** "Use in your sandbox" (R-3.6.80). */
export interface SandboxSetup {
  readonly cli: string | null;
  readonly staticBuilds: readonly string[];
  readonly vaultFolder: string;
  readonly mount: string;
  readonly line: string;
  readonly setup: string;
  readonly setupKind: "command" | "json" | "toml" | "yaml";
}

/** A connection Connect made, as recorded on this device (R-3.6.77). */
export interface AgentConnection {
  readonly id: string;
  /**
   * The row's id as recorded: any string, since a record may name a row this build's table doesn't
   * have (written by a newer version, or by hand). The shell serves it with the id as its name;
   * show `targetName`.
   */
  readonly target: string;
  readonly targetName: string;
  /** The vault's folder. */
  readonly vault: string;
  readonly vaultName: string;
  readonly agent: string;
  readonly readOnly: boolean;
  readonly serverName: string;
  readonly how: "command" | "file";
  readonly path: string | null;
  readonly connectedAt: string;
  /**
   * "changed": our key was edited by hand; "gone": it was removed; "unknown": the row isn't one
   * this build has and its app may still hold the connection, so it can't be disconnected here, only
   * forgotten; a row this build doesn't have whose app plainly no longer holds it is "gone" (review
   * questions app-shell#4 and Q21).
   */
  readonly state: "connected" | "changed" | "gone" | "unknown";
  readonly canUndo: boolean;
  /** Presence (R-3.3.83) of this agent in this vault, when the vault is open. */
  readonly lastSeen: string | null;
}

export type ConnectOutcome =
  | { readonly kind: "connected"; readonly connection: AgentConnection }
  | { readonly kind: "changedSincePlan" }
  | { readonly kind: "failed"; readonly output: string };

/**
 * "failed": a command row's remove command failed (or its program is gone); "unknown": the row
 * isn't one this build has and its app may still hold the connection, so nothing was done. The
 * record is kept either way.
 */
export type DisconnectOutcome = { readonly outcome: "removed" | "changed" | "gone" | "unknown" } | { readonly outcome: "failed"; readonly output: string };
export type UndoOutcome = "restored" | "changed";

export const TERMINAL_STATES = ["onPath", "added", "available", "readOnly", "unreadable", "noCli"] as const;

/** "Use `allmend` in my terminal" (R-3.6.81). */
export interface TerminalPath {
  /**
   * "readOnly": the shell's file can't be written (a link into the read-only Nix store, a link that loops);
   * "unreadable": it can't be read. Either way: the lines to add by hand.
   */
  readonly state: (typeof TERMINAL_STATES)[number];
  readonly at: string | null;
  readonly change: string | null;
  /** "profile": lines at the end of a shell's file (Linux, macOS); "userPath": a folder added to the user's Path (Windows). */
  readonly kind: "profile" | "userPath";
}

/** Why the record of connections can't be changed now (R-3.6.77); the list is core's, shared with the refusal. */
export type RecordsLock = ConnectionsLock;

/** What Settings → Agents says about the record of connections, `connections.json` (R-3.6.77). */
export interface RecordsState {
  /** A damaged record moved aside since the last ask (told once): the file, and where it was kept. */
  readonly movedAside: { readonly path: string; readonly kept: string } | null;
  /** While Connect, Disconnect, Undo and Forget refuse: the file and why. */
  readonly locked: { readonly path: string; readonly why: RecordsLock } | null;
}

/** "Check for changes by other programs" (R-3.6.87): the intervals offered, in seconds; 0 is off. */
export const CHANGE_CHECK_CHOICES = [0, 1, 2, 5, 10, 30] as const;
export type ChangeCheckSeconds = (typeof CHANGE_CHECK_CHOICES)[number];
/** The interval until the person chooses another (R-3.6.87). */
export const DEFAULT_CHANGE_CHECK: ChangeCheckSeconds = 2;

export const CHECK_LINES = ["pass", "fail", "not_checked"] as const;
/** One line of a sandbox check (R-3.3.93): ✓, ✗ with its fix, or not reached. */
export type CheckLine = (typeof CHECK_LINES)[number];
/** How a process reached the vault's folder (R-3.3.83, R-3.3.93; vault_core::vault::presence::Mount). */
export const MOUNTS = ["local", "fuse", "9p", "unknown"] as const;
export type Mount = (typeof MOUNTS)[number];
/** Where a sandbox check stands (vault_core::vault::probe::Status::STATES). */
export const CHECK_STATES = ["waiting", "running", "done", "expired", "gone"] as const;

/** What a sandbox check found (R-3.3.93; vault_core::vault::probe::CheckResult). */
export interface SandboxCheckResult {
  readonly sameVault: CheckLine;
  readonly writesReachApp: CheckLine;
  readonly locksShared: CheckLine;
  readonly ownedByYou: CheckLine;
  /** How the sandbox reaches the folder. */
  readonly mount: Mount | null;
}

/** Where a sandbox check stands (vault_core::vault::probe::Status). */
export type SandboxCheckStatus =
  | { readonly state: "waiting" | "running" | "expired" | "gone" }
  | { readonly state: "done"; readonly result: SandboxCheckResult };

/** The connect engine, on the desktop only (absent on the web, R-3.6.78). */
export interface AgentsApi {
  overview(): Promise<AgentsOverview>;
  plan(request: PlanRequest): Promise<AgentPlan>;
  sandbox(request: PlanRequest): Promise<SandboxSetup>;
  connect(request: PlanRequest, token: string): Promise<ConnectOutcome>;
  connections(): Promise<readonly AgentConnection[]>;
  /** Whether the record was moved aside or can't be changed now (R-3.6.77). */
  records(): Promise<RecordsState>;
  disconnect(id: string): Promise<DisconnectOutcome>;
  undo(id: string): Promise<UndoOutcome>;
  forget(id: string): Promise<void>;
  /** When the agent was last seen in the vault (R-3.3.83), or null. */
  presence(vault: VaultId, agent: string): Promise<string | null>;
  terminal(): Promise<TerminalPath>;
  terminalAdd(): Promise<TerminalPath>;
  terminalUndo(): Promise<TerminalPath>;
  /** Starts a sandbox check of the vault (R-3.3.93): its code. */
  checkStart(vault: VaultId): Promise<string>;
  checkStatus(vault: VaultId, code: string): Promise<SandboxCheckStatus>;
  /** Ends a check; its files go. */
  checkCancel(vault: VaultId, code: string): Promise<void>;
  /** "Check for changes by other programs" (R-3.6.87), applied at once. */
  setChangeCheck(seconds: ChangeCheckSeconds): Promise<void>;
}

// ---- Decoding: a reply that isn't what the contract says is a TypeError, never a cast. ----

type Fields = Readonly<Record<string, unknown>>;

function record(raw: unknown, what: string): Fields {
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) throw new TypeError(`${what}: not an object`);
  return raw as Fields;
}

function text(fields: Fields, key: string, what: string): string {
  const value = fields[key];
  if (typeof value !== "string") throw new TypeError(`${what}: ${key}`);
  return value;
}

function textOrNull(fields: Fields, key: string, what: string): string | null {
  const value = fields[key];
  if (value === null) return null;
  if (typeof value !== "string") throw new TypeError(`${what}: ${key}`);
  return value;
}

function flag(fields: Fields, key: string, what: string): boolean {
  const value = fields[key];
  if (typeof value !== "boolean") throw new TypeError(`${what}: ${key}`);
  return value;
}

function oneOf<T extends string>(fields: Fields, key: string, options: readonly T[], what: string): T {
  const value = fields[key];
  const found = options.find((option) => option === value);
  if (found === undefined) throw new TypeError(`${what}: ${key}`);
  return found;
}

function oneOfOrNull<T extends string>(fields: Fields, key: string, options: readonly T[], what: string): T | null {
  return fields[key] === null ? null : oneOf(fields, key, options, what);
}

function list(fields: Fields, key: string, what: string): readonly unknown[] {
  const value = fields[key];
  if (!Array.isArray(value)) throw new TypeError(`${what}: ${key}`);
  return value as readonly unknown[];
}

const CHOICES: readonly TargetChoice[] = [...TARGET_IDS, "other"];

export function decodeTarget(raw: unknown): AgentTarget {
  const what = "agent target";
  const f = record(raw, what);
  return {
    id: oneOf(f, "id", TARGET_IDS, what),
    name: text(f, "name", what),
    defaultAgent: text(f, "defaultAgent", what),
    detected: flag(f, "detected", what),
    connect: oneOf(f, "connect", ["command", "file", "copy"] as const, what),
    configPath: textOrNull(f, "configPath", what),
    sandbox: flag(f, "sandbox", what),
    hint: oneOf(f, "hint", HINTS, what),
  };
}

export function decodeOverview(raw: unknown): AgentsOverview {
  const what = "agents_overview";
  const f = record(raw, what);
  return { cli: textOrNull(f, "cli", what), targets: list(f, "targets", what).map(decodeTarget) };
}

function decodeChange(raw: unknown): PlannedChange | null {
  if (raw === null) return null;
  const what = "agents_plan change";
  const f = record(raw, what);
  const kind = oneOf(f, "kind", ["file", "command"] as const, what);
  return kind === "file"
    ? { kind, path: text(f, "path", what), created: flag(f, "created", what), diff: text(f, "diff", what) }
    : { kind, command: text(f, "command", what), folder: textOrNull(f, "folder", what) };
}

export function decodePlan(raw: unknown): AgentPlan {
  const what = "agents_plan";
  const f = record(raw, what);
  return {
    target: oneOf(f, "target", CHOICES, what),
    vault: text(f, "vault", what),
    agent: text(f, "agent", what),
    readOnly: flag(f, "readOnly", what),
    serverName: text(f, "serverName", what),
    line: text(f, "line", what),
    setup: text(f, "setup", what),
    change: decodeChange(f["change"]),
    copyReason: oneOfOrNull(f, "copyReason", COPY_REASONS, what),
    token: text(f, "token", what),
  };
}

export function decodeSandbox(raw: unknown): SandboxSetup {
  const what = "agents_sandbox";
  const f = record(raw, what);
  return {
    cli: textOrNull(f, "cli", what),
    staticBuilds: list(f, "staticBuilds", what).map((build) => {
      if (typeof build !== "string") throw new TypeError(`${what}: staticBuilds`);
      return build;
    }),
    vaultFolder: text(f, "vaultFolder", what),
    mount: text(f, "mount", what),
    line: text(f, "line", what),
    setup: text(f, "setup", what),
    setupKind: oneOf(f, "setupKind", ["command", "json", "toml", "yaml"] as const, what),
  };
}

export function decodeConnection(raw: unknown): AgentConnection {
  const what = "agent connection";
  const f = record(raw, what);
  return {
    id: text(f, "id", what),
    target: text(f, "target", what),
    targetName: text(f, "targetName", what),
    vault: text(f, "vault", what),
    vaultName: text(f, "vaultName", what),
    agent: text(f, "agent", what),
    readOnly: flag(f, "readOnly", what),
    serverName: text(f, "serverName", what),
    how: oneOf(f, "how", ["command", "file"] as const, what),
    path: textOrNull(f, "path", what),
    connectedAt: text(f, "connectedAt", what),
    state: oneOf(f, "state", ["connected", "changed", "gone", "unknown"] as const, what),
    canUndo: flag(f, "canUndo", what),
    lastSeen: textOrNull(f, "lastSeen", what),
  };
}

export function decodeConnections(raw: unknown): readonly AgentConnection[] {
  if (!Array.isArray(raw)) throw new TypeError("agents_connections: not a list");
  return (raw as readonly unknown[]).map(decodeConnection);
}

export function decodeRecords(raw: unknown): RecordsState {
  const what = "agents_records";
  const f = record(raw, what);
  const moved = f["movedAside"];
  let movedAside: RecordsState["movedAside"] = null;
  if (moved !== null) {
    const m = record(moved, what);
    movedAside = { path: text(m, "path", what), kept: text(m, "kept", what) };
  }
  const why = oneOfOrNull(f, "locked", CONNECTIONS_LOCKS, what);
  const path = textOrNull(f, "lockedPath", what);
  if ((why === null) !== (path === null)) throw new TypeError(`${what}: locked`);
  return { movedAside, locked: why === null || path === null ? null : { path, why } };
}

export function decodeConnectOutcome(raw: unknown): ConnectOutcome {
  const what = "agents_connect";
  const f = record(raw, what);
  const kind = oneOf(f, "kind", ["connected", "changedSincePlan", "failed"] as const, what);
  if (kind === "connected") return { kind, connection: decodeConnection(f["connection"]) };
  if (kind === "failed") return { kind, output: text(f, "output", what) };
  return { kind };
}

export function decodeDisconnect(raw: unknown): DisconnectOutcome {
  const what = "agents_disconnect";
  const f = record(raw, what);
  const outcome = oneOf(f, "outcome", ["removed", "changed", "gone", "unknown", "failed"] as const, what);
  return outcome === "failed" ? { outcome, output: text(f, "output", what) } : { outcome };
}

export function decodeUndo(raw: unknown): UndoOutcome {
  return oneOf(record(raw, "agents_undo"), "outcome", ["restored", "changed"] as const, "agents_undo");
}

export function decodeForget(raw: unknown): void {
  if (raw !== null && raw !== undefined) throw new TypeError("agents_forget: not null");
}

export function decodePresence(raw: unknown): string | null {
  return textOrNull(record(raw, "agents_presence"), "lastSeen", "agents_presence");
}

export function decodeTerminal(raw: unknown): TerminalPath {
  const what = "agents_terminal";
  const f = record(raw, what);
  return {
    state: oneOf(f, "state", TERMINAL_STATES, what),
    at: textOrNull(f, "at", what),
    change: textOrNull(f, "change", what),
    kind: oneOf(f, "kind", ["profile", "userPath"] as const, what),
  };
}

export function decodeCheckStarted(raw: unknown): string {
  return text(record(raw, "agents_check_start"), "code", "agents_check_start");
}

export function decodeCheckStatus(raw: unknown): SandboxCheckStatus {
  const what = "agents_check_status";
  const f = record(raw, what);
  const state = oneOf(f, "state", CHECK_STATES, what);
  if (state !== "done") return { state };
  const r = record(f["result"], what);
  return {
    state,
    result: {
      sameVault: oneOf(r, "same_vault", CHECK_LINES, what),
      writesReachApp: oneOf(r, "writes_reach_app", CHECK_LINES, what),
      locksShared: oneOf(r, "locks_shared", CHECK_LINES, what),
      ownedByYou: oneOf(r, "owned_by_you", CHECK_LINES, what),
      mount: oneOfOrNull(r, "mount", MOUNTS, what),
    },
  };
}

export function decodeNothing(what: string): (raw: unknown) => void {
  return (raw) => {
    if (raw !== null && raw !== undefined) throw new TypeError(`${what}: not null`);
  };
}
