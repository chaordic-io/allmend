// SPDX-License-Identifier: AGPL-3.0-or-later
// A real sync server for the app-sync journeys (docs/proposals/app-sync.md §5 "E2e"; E5):
// SeaweedFS in a container as its store (the image `crates/test-support` pins), the
// `allmend-server` of this workspace with open sign-up, an HTTP proxy in front of it that a
// journey can take offline or whose event streams it can hold, and the account, invite, agent
// token and remote MCP calls a journey makes as another person or an agent would.
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import {
  createServer,
  request,
  type IncomingMessage,
  type Server,
  type ServerResponse,
} from "node:http";
import { createServer as createTlsServer } from "node:https";
import type { Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const here = import.meta.dirname;
const root = join(here, "..", "..", "..", "..");

/** The SeaweedFS image `crates/test-support/src/seaweed.rs` pins (and deploy/compose.yml ships). */
function seaweedImage(): string {
  const source = readFileSync(
    join(root, "crates", "test-support", "src", "seaweed.rs"),
    "utf8",
  );
  const image = /SEAWEEDFS_IMAGE: &str = "([^"]+)"/.exec(source)?.[1];
  if (image === undefined)
    throw new Error("no SEAWEEDFS_IMAGE in crates/test-support/src/seaweed.rs");
  return image;
}

const BUCKET = "vaults";
const S3_PORT = 8333;

/** `CONTAINER_ENGINE`, else docker. */
const engine = process.env["CONTAINER_ENGINE"] ?? "docker";

function run(args: readonly string[]): string {
  return execFileSync(engine, args, {
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  });
}

/** Whether `address` (host:port) answers HTTP at all. */
async function answers(address: string): Promise<boolean> {
  try {
    await fetch(`http://${address}/`, { signal: AbortSignal.timeout(1_000) });
    return true;
  } catch {
    return false;
  }
}

/** Polls `probe` until it gives a value, for at most `ms`. */
async function until<T>(
  what: string,
  ms: number,
  probe: () => Promise<T | null>,
): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const found = await probe();
    if (found !== null) return found;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(250);
  }
}

/** A running SeaweedFS with the bucket; removed by `stop`. */
export interface Store {
  /** `http://host:port` of its S3 API, reachable from here. */
  readonly endpoint: string;
  stop(): void;
}

/**
 * Starts SeaweedFS as `crates/test-support` does: its S3 port published on a random host port,
 * reached at the first of the container's own address, its network's gateway, or this host's
 * loopback that answers (a test inside a container reaches it differently from one outside).
 */
export async function startStore(): Promise<Store> {
  const name = `vault-e2e-seaweedfs-${String(process.pid)}-${String(Date.now())}`;
  run([
    "create",
    "--name",
    name,
    "-p",
    String(S3_PORT),
    seaweedImage(),
    "server",
    "-s3",
  ]);
  const stop = () => {
    try {
      run(["rm", "-f", "-v", name]);
    } catch {
      // Gone already.
    }
  };
  try {
    run(["start", name]);
    const candidates = () => {
      const networks = run([
        "inspect",
        "-f",
        "{{range .NetworkSettings.Networks}}{{.IPAddress}} {{.Gateway}}\n{{end}}",
        name,
      ]);
      const published = run(["port", name, `${String(S3_PORT)}/tcp`])
        .split("\n")[0]
        ?.split(":")
        .pop()
        ?.trim();
      const out: string[] = [];
      for (const line of networks.split("\n")) {
        const [ip, gateway] = line.trim().split(/\s+/);
        if (ip !== undefined && ip !== "") out.push(`${ip}:${String(S3_PORT)}`);
        if (gateway !== undefined && gateway !== "" && published !== undefined)
          out.push(`${gateway}:${published}`);
      }
      if (published !== undefined && published !== "")
        out.push(`127.0.0.1:${published}`);
      return out;
    };
    const address = await until("SeaweedFS's S3 API", 90_000, async () => {
      for (const candidate of candidates())
        if (await answers(candidate)) return candidate;
      return null;
    });
    await until("the bucket", 90_000, () => {
      const out = run([
        "exec",
        name,
        "sh",
        "-c",
        `echo 's3.bucket.create -name ${BUCKET}' | weed shell`,
      ]);
      return Promise.resolve(
        out.includes("created bucket") || out.includes("already exist")
          ? true
          : null,
      );
    });
    return { endpoint: `http://${address}`, stop };
  } catch (error) {
    stop();
    throw error;
  }
}

/** Variables a run may carry that change what rustc builds (`BUILD_VARS_LEFT_OUT` in crates/test-support/src/server.rs). */
const BUILD_VARS_LEFT_OUT = [
  "RUSTFLAGS",
  "CARGO_ENCODED_RUSTFLAGS",
  "LLVM_PROFILE_FILE",
  "RUSTC_WRAPPER",
  "RUSTC_WORKSPACE_WRAPPER",
];

/**
 * `env` without what changes the server's build: the coverage run's flags, its rustc wrapper and
 * cargo-llvm-cov's own variables, as `crates/test-support` and `make e2e-programs` leave them out.
 * Cargo does not count the wrapper in its fingerprint, so a server built under it into the shared
 * folder stays instrumented for every later build there (task app-sync/19).
 */
export function serverBuildEnv(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return Object.fromEntries(
    Object.entries(env).filter(
      ([name]) => !BUILD_VARS_LEFT_OUT.includes(name) && !name.includes("CARGO_LLVM_COV"),
    ),
  );
}

/**
 * The `allmend-server` binary: `E2E_SERVER`, else built as `crates/test-support` builds it, into
 * `target/allmend-server-e2e` (once per run; nothing to do when it is current: `make
 * app-e2e-desktop` builds it there before the journeys, so a cold build never runs inside one's
 * time limit).
 */
let built: string | null = null;
function serverBinary(): string {
  const given = process.env["E2E_SERVER"];
  if (given !== undefined) return given;
  if (built !== null) return built;
  const target = join(root, "target", "allmend-server-e2e");
  execFileSync(
    "cargo",
    ["build", "-p", "allmend-server", "--bin", "allmend-server", "--locked"],
    {
      cwd: root,
      stdio: "inherit",
      env: { ...serverBuildEnv(process.env), CARGO_TARGET_DIR: target },
    },
  );
  built = join(target, "debug", "allmend-server");
  return built;
}

/**
 * The ports the server and the proxy take, as `crates/test-support/src/server.rs` takes its
 * (`PORTS`, read from there so the range is kept in one place): below every system's ephemeral
 * range (task app-sync/19).
 */
export function testPorts(): { readonly start: number; readonly end: number } {
  const source = readFileSync(
    join(root, "crates", "test-support", "src", "server.rs"),
    "utf8",
  );
  const found = /const PORTS: std::ops::Range<u16> = ([\d_]+)\.\.([\d_]+);/.exec(source);
  if (found?.[1] === undefined || found[2] === undefined)
    throw new Error("no PORTS in crates/test-support/src/server.rs");
  return {
    start: Number(found[1].replaceAll("_", "")),
    end: Number(found[2].replaceAll("_", "")),
  };
}

/** Whether `port` can be listened on now. */
async function bindable(port: number): Promise<boolean> {
  const probe = createServer();
  const bound = await new Promise<boolean>((resolve) => {
    probe.once("error", () => {
      resolve(false);
    });
    probe.listen(port, "127.0.0.1", () => {
      resolve(true);
    });
  });
  if (bound)
    await new Promise<void>((resolve) =>
      probe.close(() => {
        resolve();
      }),
    );
  return bound;
}

/**
 * A port free at the moment, from {@link testPorts}. Not port 0: a port the system handed out and
 * this released could go to a container's published port (another journey's SeaweedFS, `-p 8333`)
 * before allmend-server bound it, and the server then answered that store's S3 requests (the
 * failure of 2026-12-22, task app-sync/19), as test-support's `free_port` says.
 */
export async function freePort(): Promise<number> {
  const { start, end } = testPorts();
  for (let tries = 0; tries < 1_000; tries++) {
    const port = start + Math.floor(Math.random() * (end - start));
    if (await bindable(port)) return port;
  }
  throw new Error(`no free port in ${String(start)}..${String(end)} after 1000 tries`);
}

/** What the proxy in front of the server does with the app's requests. */
export type ProxyMode =
  /** Passes everything on. */
  | "open"
  /** Answers nothing: every connection is closed at once, as for a computer offline. */
  | "offline"
  /** Passes requests on, but holds every event stream open without a byte, so no event reaches the app. */
  | "holdEvents";

/** A running `allmend-server`, and the proxy the app reaches it through. */
export interface SyncServer {
  /** The server's own address: the CLI, the agents and the journey's HTTP calls use it. */
  readonly url: string;
  /** The proxy's address: the desktop app's sign-in uses it, and the web app is loaded from it. */
  readonly appUrl: string;
  /** Sets what the proxy does from now on; open connections that the new mode refuses are cut. */
  setMode(mode: ProxyMode): void;
  /** The server's log lines at error level (JSON, `level: "ERROR"`). */
  errorLines(): string[];
  stop(): Promise<void>;
}

/** What else the server is started with. */
export interface ServerOptions {
  /**
   * A folder with the web app's build, which the server then serves at `/` (`[web] dir`,
   * R-3.8.19): the web journeys load the app from it, through the proxy.
   */
  readonly webDir?: string;
  /**
   * Whether the proxy speaks HTTPS, with a self-signed certificate of its own (the browser is
   * told to take it): a browser page needs a secure context for the session cookie, which is
   * `Secure` (R-3.8.17), and WebKit keeps no `Secure` cookie from plain `http://127.0.0.1`,
   * where Chromium does. A real server is reached through TLS too (deploy/README.md).
   */
  readonly tls?: boolean;
}

/**
 * A self-signed certificate for 127.0.0.1, made with `openssl` in `dir` (the extensions from a
 * config file rather than `-addext`, which LibreSSL's `openssl` on macOS may lack).
 */
function selfSigned(dir: string): { key: Buffer; cert: Buffer } {
  const config = join(dir, "tls.cnf");
  writeFileSync(
    config,
    [
      "[req]",
      "distinguished_name = dn",
      "x509_extensions = ext",
      "prompt = no",
      "[dn]",
      "CN = 127.0.0.1",
      "[ext]",
      "subjectAltName = IP:127.0.0.1",
      "basicConstraints = critical, CA:FALSE",
      "keyUsage = critical, digitalSignature, keyEncipherment",
      "extendedKeyUsage = serverAuth",
      "",
    ].join("\n"),
  );
  const key = join(dir, "tls.key");
  const cert = join(dir, "tls.crt");
  execFileSync(
    "openssl",
    ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-config", config, "-keyout", key, "-out", cert],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  return { key: readFileSync(key), cert: readFileSync(cert) };
}

/** Starts the server on `store` under `prefix`, with open sign-up, and its proxy. */
export async function startServer(
  store: Store,
  prefix: string,
  options: ServerOptions = {},
): Promise<SyncServer> {
  const dir = mkdtempSync(join(tmpdir(), "vault-e2e-server-"));
  const port = await freePort();
  const url = `http://127.0.0.1:${String(port)}`;
  const config = join(dir, "allmend-server.toml");
  writeFileSync(
    config,
    [
      `listen = "127.0.0.1:${String(port)}"`,
      `public_url = "${url}"`,
      "[log]",
      'level = "info"',
      'format = "json"',
      "[gc]",
      "enabled = false",
      "[signup]",
      'mode = "open"',
      "[storage.vaults]",
      'kind = "s3"',
      `bucket = "${BUCKET}"`,
      `endpoint = "${store.endpoint}"`,
      `prefix = "${prefix}"`,
      "allow_http = true",
      'credentials = { access_key_id = "vault-test", secret_access_key = "vault-test-secret" }',
      "[storage.accounts]",
      'kind = "sqlite"',
      `path = "${join(dir, "accounts.db")}"`,
      ...(options.webDir === undefined
        ? []
        : ["[web]", `dir = ${JSON.stringify(options.webDir)}`]),
      "",
    ].join("\n"),
  );
  const log = join(dir, "server.log");
  writeFileSync(log, "");
  const child: ChildProcess = spawn(
    serverBinary(),
    ["--config", config, "serve"],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  let logging = true;
  child.stderr?.on("data", (chunk: Buffer) => {
    if (logging) writeFileSync(log, chunk, { flag: "a" });
  });
  await until("allmend-server's /readyz", 60_000, async () => {
    if (child.exitCode !== null)
      throw new Error(`allmend-server exited: ${readFileSync(log, "utf8")}`);
    try {
      return (await fetch(`${url}/readyz`)).ok ? true : null;
    } catch {
      return null;
    }
  });

  // The proxy: plain HTTP passed on, so the app's event stream flows through as it comes.
  let mode: ProxyMode = "open";
  const sockets = new Set<Socket>();
  const streams = new Set<ServerResponse>();
  const isEvents = (req: IncomingMessage) =>
    (req.url ?? "").split("?")[0]?.endsWith("/events") ?? false;
  const handle = (req: IncomingMessage, res: ServerResponse) => {
    if (mode === "offline") {
      req.socket.destroy();
      return;
    }
    if (mode === "holdEvents" && isEvents(req)) {
      // Held: the app's stream stays open, silent, until the mode changes and it is cut.
      streams.add(res);
      res.on("close", () => streams.delete(res));
      return;
    }
    const upstream = request(
      `${url}${req.url ?? "/"}`,
      { method: req.method, headers: req.headers },
      (answer) => {
        res.writeHead(answer.statusCode ?? 502, answer.headers);
        answer.pipe(res);
        if (isEvents(req)) {
          streams.add(res);
          res.on("close", () => streams.delete(res));
        }
      },
    );
    upstream.on("error", () => res.destroy());
    req.pipe(upstream);
  };
  const proxy: Server = options.tls === true ? createTlsServer(selfSigned(dir), handle) : createServer(handle);
  proxy.on("connection", (socket: Socket) => {
    if (mode === "offline") {
      socket.destroy();
      return;
    }
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });
  const proxyPort = await freePort();
  await new Promise<void>((resolve) =>
    proxy.listen(proxyPort, "127.0.0.1", resolve),
  );

  return {
    url,
    appUrl: `${options.tls === true ? "https" : "http"}://127.0.0.1:${String(proxyPort)}`,
    setMode(next) {
      mode = next;
      // Offline cuts every connection; holding events (or opening again) cuts the event streams
      // so the app reopens them under the new mode.
      if (next === "offline") for (const socket of sockets) socket.destroy();
      for (const stream of streams) stream.destroy();
      streams.clear();
    },
    errorLines: () =>
      readFileSync(log, "utf8")
        .split("\n")
        .filter((line) => {
          try {
            return (JSON.parse(line) as { level?: string }).level === "ERROR";
          } catch {
            return false;
          }
        }),
    stop: async () => {
      for (const socket of sockets) socket.destroy();
      await new Promise<void>((resolve) =>
        proxy.close(() => {
          resolve();
        }),
      );
      logging = false;
      child.kill();
      rmSync(dir, { recursive: true, force: true });
    },
  };
}

/** A JSON request to the server (with a bearer `token`); fails on an error status. */
export async function api<T = Record<string, unknown>>(
  server: SyncServer,
  method: string,
  path: string,
  token: string | null,
  body?: unknown,
): Promise<T> {
  const response = await fetch(`${server.url}${path}`, {
    method,
    headers: {
      "content-type": "application/json",
      ...(token === null ? {} : { authorization: `Bearer ${token}` }),
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  const text = await response.text();
  if (!response.ok)
    throw new Error(`${method} ${path}: ${String(response.status)} ${text}`);
  return (text === "" ? {} : JSON.parse(text)) as T;
}

/**
 * A file's text in the server vault at its head (R-3.9.10, R-3.9.2), read with a member's
 * `token`; null while the vault has no such file.
 */
export async function serverFile(server: SyncServer, token: string, vaultId: string, path: string): Promise<string | null> {
  const head = await api<{ files: Record<string, string> }>(server, "GET", `/vaults/${vaultId}/manifest`, token);
  const hash = head.files[path];
  if (hash === undefined) return null;
  const blob = await fetch(`${server.url}/vaults/${vaultId}/blobs/${hash}`, { headers: { authorization: `Bearer ${token}` } });
  if (!blob.ok) throw new Error(`GET blob ${hash}: ${String(blob.status)}`);
  return blob.text();
}

export const PASSWORD = "correct horse battery";

/** Creates an account (open sign-up) and logs a device of it in: its device token. */
export async function person(
  server: SyncServer,
  email: string,
  device: string,
  signUp = true,
): Promise<string> {
  if (signUp)
    await api(server, "POST", "/auth/signup", null, {
      email,
      password: PASSWORD,
    });
  const login = await api<{ token: string }>(
    server,
    "POST",
    "/auth/login",
    null,
    { email, password: PASSWORD, device_name: device },
  );
  return login.token;
}

/** Invites `email` to the server vault as an editor (`owner` the owner's token) and accepts it with `invitee`'s token. */
export async function share(
  server: SyncServer,
  vaultId: string,
  owner: string,
  email: string,
  invitee: string,
): Promise<void> {
  const invite = await api<{ token: string }>(
    server,
    "POST",
    `/vaults/${vaultId}/invites`,
    owner,
    { email, role: "editor" },
  );
  await api(server, "POST", "/invites/accept", invitee, {
    token: invite.token,
  });
}

/** An agent token named `name` for the vault, created by `creator` (an editor or owner). */
export async function agentToken(
  server: SyncServer,
  vaultId: string,
  creator: string,
  name: string,
): Promise<string> {
  const created = await api<{ token: string }>(
    server,
    "POST",
    "/agent-tokens",
    creator,
    { name, role: "editor", vault_ids: [vaultId] },
  );
  return created.token;
}

/** The JSON-RPC answer in a streamable HTTP reply: the body, or the first `data:` of an event stream. */
function rpcAnswer(
  text: string,
  type: string | null,
): { result?: unknown; error?: unknown } {
  if (type?.includes("text/event-stream") === true) {
    const data = text
      .split("\n")
      .filter((line) => line.startsWith("data:"))
      .map((line) => line.slice("data:".length).trim())
      .find((line) => line !== "");
    if (data === undefined)
      throw new Error(`no data in the event stream: ${text}`);
    return JSON.parse(data) as { result?: unknown; error?: unknown };
  }
  return JSON.parse(text) as { result?: unknown; error?: unknown };
}

/** A remote MCP session on the server's `/mcp` as an agent token (R-3.13.1): its tools' calls. */
export interface McpSession {
  /** Calls a tool: whether it failed, and its structured content. */
  call(
    name: string,
    args: Record<string, unknown>,
  ): Promise<{ failed: boolean; content: unknown }>;
}

/** Opens a streamable HTTP MCP session with `token`. */
export async function mcpSession(
  server: SyncServer,
  token: string,
): Promise<McpSession> {
  let session: string | null = null;
  let id = 0;
  const post = async (body: Record<string, unknown>) => {
    const response = await fetch(`${server.url}/mcp`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${token}`,
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
        ...(session === null ? {} : { "mcp-session-id": session }),
      },
      body: JSON.stringify({ jsonrpc: "2.0", ...body }),
    });
    session = response.headers.get("mcp-session-id") ?? session;
    const text = await response.text();
    if (!response.ok)
      throw new Error(
        `MCP ${String(body["method"])}: ${String(response.status)} ${text}`,
      );
    return { text, type: response.headers.get("content-type") };
  };
  const ask = async (method: string, params: Record<string, unknown>) => {
    id += 1;
    const { text, type } = await post({ id, method, params });
    const answer = rpcAnswer(text, type);
    if (answer.error !== undefined)
      throw new Error(`MCP ${method}: ${JSON.stringify(answer.error)}`);
    return answer.result as Record<string, unknown>;
  };
  await ask("initialize", {
    protocolVersion: "2025-03-26",
    capabilities: {},
    clientInfo: { name: "e2e-agent", version: "1" },
  });
  await post({ method: "notifications/initialized" });
  return {
    call: async (name, args) => {
      const result = await ask("tools/call", { name, arguments: args });
      return {
        failed: result["isError"] === true,
        content: result["structuredContent"] ?? result["content"],
      };
    },
  };
}
