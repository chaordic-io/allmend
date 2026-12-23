// SPDX-License-Identifier: AGPL-3.0-or-later
// The connect engine as the tests and the demo page see it: the fixture replies
// (app/src/platform/fixtures/agents.json, decoded as the Tauri adapter decodes them), a plan worked
// out per request the way the engine words it, and a record of every call.
import { CoreError } from "../core/errors";
import type { VaultId } from "../core/types";
import {
  decodeConnection,
  decodeConnections,
  decodeOverview,
  decodePlan,
  decodeSandbox,
  decodeTerminal,
  type AgentConnection,
  type AgentPlan,
  type AgentsApi,
  type AgentsOverview,
  type ConnectOutcome,
  type DisconnectOutcome,
  type PlanRequest,
  type RecordsState,
  type SandboxCheckStatus,
  type TerminalPath,
  type UndoOutcome,
} from "../platform/agents";
import fixture from "../platform/fixtures/agents.json";

export const AGENTS_FIXTURE = fixture;

export interface FakeAgents extends AgentsApi {
  overviewData: AgentsOverview;
  connectionsData: AgentConnection[];
  terminalData: TerminalPath;
  /** What `records` answers; a `movedAside` is told once, as the shell does. */
  recordsData: RecordsState;
  /** When an agent was last seen, by `<vault> <agent>`; read by `presence`. */
  readonly seen: Map<string, string>;
  /** The outcomes the next connects return, in order; "connected" once they run out. */
  readonly connectOutcomes: ConnectOutcome["kind"][];
  /** What the next disconnect and undo answer, when set. */
  disconnectOutcome: DisconnectOutcome["outcome"];
  undoOutcome: UndoOutcome;
  /** The output a "failed" connect shows. */
  failedOutput: string;
  /** The code `checkStart` gives (R-3.3.93). */
  checkCode: string;
  /** What the next `checkStatus` calls answer, in order; the last one again once they run out. */
  readonly checkStatuses: SandboxCheckStatus[];
  /** The interval `setChangeCheck` set last, if any (R-3.6.87). */
  changeCheck: number | null;
  /** Every call, by command and arguments. */
  readonly calls: { readonly command: string; readonly args: unknown }[];
}

/** R-3.3.8: 1 to 128 bytes, no whitespace or control characters. */
const validName = (name: string) => name !== "" && new TextEncoder().encode(name).length <= 128 && !/[\s\p{Cc}]/u.test(name);

export function createFakeAgents(): FakeAgents {
  let nextId = 10;
  let plans = 0;
  const serverOf = (name: string) => `allmend-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
  const vaultFolder = (vault: VaultId) => (vault === ("v-personal" as VaultId) ? "/home/me/Personal" : String(vault));
  const vaultName = (vault: VaultId) => vaultFolder(vault).split("/").at(-1) ?? "vault";
  const lineOf = (request: PlanRequest, cli: string, folder: string) =>
    `${cli} mcp --vault ${folder} --as agent:${request.agent}${request.readOnly ? " --read-only" : ""}`;
  const check = (request: PlanRequest) => {
    // The engine trims the name first (check_agent, src-tauri/src/connect/engine.rs).
    if (!validName(request.agent.trim())) return Promise.reject(new CoreError("invalid", "not a valid agent name", "agent"));
    return null;
  };
  const planOf = (request: PlanRequest): AgentPlan => {
    plans += 1;
    const folder = vaultFolder(request.vault);
    const server = serverOf(vaultName(request.vault));
    const cli = fake.overviewData.cli ?? "allmend";
    const line = lineOf(request, cli, folder);
    const args = line.split(" ").slice(1).map((arg) => JSON.stringify(arg)).join(", ");
    const entry = `"${server}": {\n      "command": ${JSON.stringify(cli)},\n      "args": [${args}]\n    }`;
    const setup = `{\n  "mcpServers": {\n    ${entry}\n  }\n}`;
    const target = fake.overviewData.targets.find((t) => t.id === request.target);
    const base = { ...decodePlan(fixture.planCopy), target: request.target, vault: folder, agent: request.agent, readOnly: request.readOnly, serverName: server, line, setup, token: `t-${String(plans)}` };
    if (target === undefined || target.connect === "copy" || fake.overviewData.cli === null) return base;
    if (target.connect === "command") {
      const command =
        target.id === "gemini" ? `gemini mcp add -s user ${server} ${line}` : target.id === "openclaw" ? `openclaw mcp set ${server} '${setup}'` : `claude mcp add --scope local ${server} -- ${line}`;
      return { ...base, copyReason: null, change: { kind: "command", command, folder: target.id === "claude-code" ? folder : null } };
    }
    const path = target.configPath ?? "";
    const diff = `--- ${path}\n+++ ${path}\n {\n   "mcpServers": {\n-    "other": { "command": "other" }\n+    "other": { "command": "other" },\n+    ${entry.split("\n").join("\n+")}\n   }\n }\n`;
    return { ...base, copyReason: null, change: { kind: "file", path, created: false, diff } };
  };
  const record = <T>(command: string, args: unknown, answer: () => T | Promise<T>): Promise<T> => {
    fake.calls.push({ command, args });
    try {
      return Promise.resolve(answer());
    } catch (error) {
      return Promise.reject(error instanceof Error ? error : new Error(String(error)));
    }
  };
  const fake: FakeAgents = {
    overviewData: decodeOverview(fixture.overview),
    connectionsData: [...decodeConnections(fixture.connections)],
    terminalData: decodeTerminal(fixture.terminalAvailable),
    recordsData: { movedAside: null, locked: null },
    seen: new Map(),
    connectOutcomes: [],
    disconnectOutcome: "removed",
    undoOutcome: "restored",
    failedOutput: fixture.failed.output,
    checkCode: "K7Q2XM",
    checkStatuses: [],
    changeCheck: null,
    calls: [],
    overview: () => record("overview", null, () => fake.overviewData),
    plan: (request) => check(request) ?? record("plan", request, () => planOf(request)),
    sandbox: (request) =>
      check(request) ??
      record("sandbox", request, () => {
        // As the engine does (R-3.6.80): the setup runs the same line, so a read-only agent's
        // setup ends in --read-only too.
        const line = lineOf(request, "allmend", "/vault");
        return {
          ...decodeSandbox(fixture.sandbox),
          vaultFolder: vaultFolder(request.vault),
          cli: fake.overviewData.cli,
          line,
          setup: `claude mcp add --scope user ${serverOf(vaultName(request.vault))} -- ${line}`,
        };
      }),
    connect: (request, token) =>
      record("connect", { ...request, token }, (): ConnectOutcome => {
        const kind = fake.connectOutcomes.shift() ?? "connected";
        if (kind === "changedSincePlan") return { kind };
        if (kind === "failed") return { kind, output: fake.failedOutput };
        const target = fake.overviewData.targets.find((t) => t.id === request.target);
        nextId += 1;
        const connection: AgentConnection = {
          ...decodeConnection(fixture.connected.connection),
          id: `c-${String(nextId)}`,
          target: target?.id ?? "cursor",
          targetName: target?.name ?? "",
          vault: vaultFolder(request.vault),
          vaultName: vaultName(request.vault),
          agent: request.agent,
          readOnly: request.readOnly,
          how: target?.connect === "command" ? "command" : "file",
          path: target?.connect === "file" ? target.configPath : null,
          canUndo: target?.connect === "file",
        };
        // As the engine does (R-3.6.76): connecting a vault again on the same row replaces its record.
        fake.connectionsData = [...fake.connectionsData.filter((c) => !(c.target === connection.target && c.vault === connection.vault)), connection];
        return { kind, connection };
      }),
    connections: () => record("connections", null, () => [...fake.connectionsData]),
    records: () =>
      record("records", null, () => {
        const state = fake.recordsData;
        fake.recordsData = { ...state, movedAside: null };
        return state;
      }),
    disconnect: (id) =>
      record("disconnect", { id }, () => {
        const outcome = fake.disconnectOutcome;
        if (outcome === "failed") return { outcome, output: fake.failedOutput };
        // As the engine does (review question app-shell#4): nothing done, the record kept.
        if (outcome === "unknown") fake.connectionsData = fake.connectionsData.map((c) => (c.id === id ? { ...c, state: "unknown", canUndo: false } : c));
        else if (outcome === "changed") fake.connectionsData = fake.connectionsData.map((c) => (c.id === id ? { ...c, state: "changed", canUndo: false } : c));
        else fake.connectionsData = fake.connectionsData.filter((c) => c.id !== id);
        return { outcome };
      }),
    undo: (id) =>
      record("undo", { id }, () => {
        if (fake.undoOutcome === "restored") fake.connectionsData = fake.connectionsData.filter((c) => c.id !== id);
        return fake.undoOutcome;
      }),
    forget: (id) =>
      record("forget", { id }, () => {
        fake.connectionsData = fake.connectionsData.filter((c) => c.id !== id);
      }),
    presence: (vault, agent) => record("presence", { vault, agent }, () => fake.seen.get(`${String(vault)} ${agent}`) ?? null),
    terminal: () => record("terminal", null, () => fake.terminalData),
    terminalAdd: () =>
      record("terminalAdd", null, () => {
        fake.terminalData = { ...fake.terminalData, state: "added" };
        return fake.terminalData;
      }),
    checkStart: (vault) => record("checkStart", { vault }, () => fake.checkCode),
    checkStatus: (vault, code) =>
      record("checkStatus", { vault, code }, (): SandboxCheckStatus => {
        const next = fake.checkStatuses.length > 1 ? fake.checkStatuses.shift() : fake.checkStatuses[0];
        return next ?? { state: "waiting" };
      }),
    checkCancel: (vault, code) => record("checkCancel", { vault, code }, () => undefined),
    setChangeCheck: (seconds) =>
      record("setChangeCheck", { seconds }, () => {
        fake.changeCheck = seconds;
      }),
    terminalUndo: () =>
      record("terminalUndo", null, () => {
        fake.terminalData = { ...fake.terminalData, state: "available" };
        return fake.terminalData;
      }),
  };
  return fake;
}

/** The fake's calls of one command, their arguments in order. */
export function callsOf(agents: FakeAgents, command: string): unknown[] {
  return agents.calls.filter((call) => call.command === command).map((call) => call.args);
}
