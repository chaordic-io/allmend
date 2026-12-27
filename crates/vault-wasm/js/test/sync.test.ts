// SPDX-License-Identifier: AGPL-3.0-or-later
// The built package's sync bindings in Node (R-3.12.8 to R-3.12.12): what crosses the boundary
// between the transport in Rust (src/sync.rs, tested there against a real server) and the port to
// `fetch` here. Needs `crates/vault-wasm/pkg/` (docs/SPEC.md 3.12).
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { beforeAll, describe, expect, it } from "vitest";
import type { SyncBodyLike, SyncHttpLike } from "../../pkg/vault_wasm";
import { MemoryStorage } from "../src/storage";

const pkg = fileURLToPath(new URL("../../pkg/", import.meta.url));
type Wasm = typeof import("../../pkg/vault_wasm.js");
type WebVault = import("../../pkg/vault_wasm.js").WebVault;
let wasm: Wasm;

beforeAll(async () => {
  if (!existsSync(`${pkg}vault_wasm_bg.wasm`)) throw new Error(`build the package first: ${pkg} is missing (see docs/SPEC.md 3.12)`);
  wasm = (await import("../../pkg/vault_wasm.js")) as Wasm;
  wasm.initSync({ module: readFileSync(`${pkg}vault_wasm_bg.wasm`) });
});

const text = (s: string) => new TextEncoder().encode(s);

interface Sent {
  method: string;
  path: string;
  headers: Record<string, string>;
}

/** A port answering every request with `status` and `body`, recording them; `null`: no answer at all. */
function port(answer: { status: number; body: string } | null, chunks: (string | Error)[] = []) {
  const sent: Sent[] = [];
  let cancelled = 0;
  const http: SyncHttpLike = {
    send(method, path, headers) {
      sent.push({ method, path, headers });
      return answer === null ? Promise.reject(new TypeError("Failed to fetch")) : Promise.resolve({ status: answer.status, body: text(answer.body) });
    },
    stream(method, path, headers) {
      sent.push({ method, path, headers });
      if (answer === null) return Promise.reject(new TypeError("Failed to fetch"));
      const body: SyncBodyLike = {
        read: () => {
          const next = chunks.shift();
          if (next instanceof Error) return Promise.reject(next);
          return Promise.resolve(next === undefined ? null : text(next));
        },
        cancel: () => {
          cancelled += 1;
        },
      };
      return Promise.resolve({ status: answer.status, body });
    },
  };
  return { http, sent, cancelled: () => cancelled };
}

interface ServerOp {
  op: "put" | "delete" | "rename";
  path?: string;
  hash?: string;
  base_hash: string | null;
  from?: string;
  to?: string;
}

/**
 * A port that answers as a tiny server vault `sv1` would (docs/spec/04-sync.md): its role, its
 * changes and head, its manifest, its blobs, and pushes it commits. `put` adds a change as
 * another device's; `failing` answers every later request with no answer at all.
 */
function scripted() {
  const sha = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");
  const blobs = new Map<string, Uint8Array>();
  const files = new Map<string, string>();
  const changes: { rev: number; parent: number; actor: string; device: null; timestamp: string; ops: ServerOp[] }[] = [];
  let failAfter = Infinity;
  const sent: Sent[] = [];
  const commit = (ops: ServerOp[], actor: string) => {
    for (const op of ops) {
      if (op.op === "put" && op.path !== undefined && op.hash !== undefined) files.set(op.path, op.hash);
      if (op.op === "delete" && op.path !== undefined) files.delete(op.path);
      if (op.op === "rename" && op.from !== undefined && op.to !== undefined) {
        files.set(op.to, files.get(op.from) ?? "");
        files.delete(op.from);
      }
    }
    const rev = changes.length + 1;
    changes.push({ rev, parent: rev - 1, actor, device: null, timestamp: "2026-12-22T10:00:00Z", ops });
    return rev;
  };
  const json = (status: number, value: unknown) => Promise.resolve({ status, body: text(JSON.stringify(value)) });
  const http: SyncHttpLike = {
    send(method, path, headers, body) {
      sent.push({ method, path, headers });
      if (sent.length > failAfter) return Promise.reject(new TypeError("Failed to fetch"));
      const url = new URL(path, "https://s");
      const rest = url.pathname.slice("/vaults/sv1".length);
      if (rest === "") return json(200, { vault: { id: "sv1", name: "Shared", role: "editor" } });
      if (rest === "/head") return json(200, { rev: changes.length });
      if (rest === "/changes" && method === "GET") {
        const since = Number(url.searchParams.get("since"));
        return json(200, { changes: changes.filter((c) => c.rev > since), head: changes.length });
      }
      if (rest === "/manifest") return json(200, { rev: changes.length, files: Object.fromEntries(files) });
      if (rest === "/blobs/missing") {
        const { hashes } = JSON.parse(new TextDecoder().decode(body ?? new Uint8Array())) as { hashes: string[] };
        return json(200, { missing: hashes.filter((h) => !blobs.has(h)) });
      }
      if (rest.startsWith("/blobs/")) {
        const hash = rest.slice("/blobs/".length);
        if (method === "PUT") {
          blobs.set(hash, body ?? new Uint8Array());
          return json(200, {});
        }
        const blob = blobs.get(hash);
        return blob === undefined ? json(404, { code: "not_found" }) : Promise.resolve({ status: 200, body: blob });
      }
      if (rest === "/changes" && method === "POST") {
        const { ops } = JSON.parse(new TextDecoder().decode(body ?? new Uint8Array())) as { ops: ServerOp[] };
        return json(200, { rev: commit(ops, "device:d1") });
      }
      return json(404, { code: "not_found" });
    },
    stream: () => Promise.reject(new TypeError("Failed to fetch")),
  };
  return {
    http,
    sent,
    /** Writes `path` as another device of the account would. */
    put(path: string, content: string) {
      const bytes = text(content);
      const hash = sha(bytes);
      blobs.set(hash, bytes);
      commit([{ op: "put", path, hash, base_hash: files.get(path) ?? null }], "device:other");
    },
    /** Every request from the `n`th on gets no answer. */
    failFrom(n: number) {
      failAfter = n - 1;
    },
  };
}

async function open(): Promise<WebVault> {
  return (await wasm.openVault("v1", new MemoryStorage(), { init: { name: "Web", timezone: "UTC" } })) as WebVault;
}

describe("a vault's sync in the browser (R-3.12.8)", () => {
  it("is local until linked; a linked vault with no sync running shows signed out with its edits waiting", async () => {
    const vault = await open();
    expect(vault.syncRemote()).toBeNull();
    expect(vault.syncStatus()).toEqual({ state: "local" });
    vault.syncSetRemote("https://s", "sv1", true);
    expect(vault.syncRemote()).toEqual({ server: "https://s", vault_id: "sv1" });
    expect(vault.syncStatus()).toMatchObject({ state: "offline", reason: "signedOut", server: "https://s" });
    expect(vault.syncWaiting()).toBeGreaterThanOrEqual(0);
    vault.syncDisconnect();
    expect(vault.syncRemote()).toBeNull();
    expect(() => vault.syncSetRemote("https://s", "not a vault id", false)).not.toThrow();
  });

  it("names the vault as an Upload under a typed name says, trimmed, and leaves it otherwise (R-3.4.34)", async () => {
    // Review vault-wasm#1: the binding's `name` argument, its trim and its `undefined`.
    const storage = new MemoryStorage();
    const vault = (await wasm.openVault("v1", storage, { init: { name: "Web", timezone: "UTC" } })) as WebVault;
    await vault.flush();
    const config = async () => new TextDecoder().decode((await storage.read(".allmend/config.toml")) ?? new Uint8Array());
    const before = await config();
    expect(before).toContain('name = "Web"');
    vault.syncSetRemote("https://s", "sv1", true, "  Notes ");
    await vault.flush();
    const named = await config();
    expect(named).toBe(before.replace('name = "Web"', 'name = "Notes"'));
    // No name, or a blank one: the name stays.
    vault.syncSetRemote("https://s", "sv1", false);
    vault.syncSetRemote("https://s", "sv1", false, "   ");
    await vault.flush();
    expect(await config()).toBe(named);
    expect(vault.syncRemote()).toEqual({ server: "https://s", vault_id: "sv1" });
  });

  it("refuses a round, a stream or a claim before the sync started, and ids that are not ids", async () => {
    const vault = await open();
    await expect(vault.syncRound(false)).rejects.toMatchObject({ code: "unavailable" });
    await expect(vault.syncEvents()).rejects.toMatchObject({ code: "unavailable" });
    const claim = { kind: "claim_task", task: { vault: "v1", path: "Inbox.md", line: 1, id: null } };
    await expect(vault.syncClaim(claim, null)).rejects.toMatchObject({ code: "unavailable", field: "server" });
    const { http } = port(null);
    expect(() => {
      vault.syncStart(http, "https://s", "bad id!", "d1", "Firefox");
    }).toThrow();
    expect(() => {
      vault.syncStart(http, "https://s", "sv1", "", "Firefox");
    }).toThrow();
  });

  it("sends every request as the web app, and words a refused cookie as signed out", async () => {
    const vault = await open();
    vault.syncSetRemote("https://s", "sv1", true);
    const { http, sent } = port({ status: 401, body: '{"code":"unauthenticated"}' });
    vault.syncStart(http, "https://s", "sv1", "d1", "Firefox");
    const round = (await vault.syncRound(false)) as { status: { state: string }; error: { code: string; retry: boolean } | null; changed: string[]; trace: string };
    expect(round.error).toMatchObject({ code: "signedOut", retry: false });
    expect(round.status).toMatchObject({ state: "offline", reason: "signedOut" });
    expect(round.changed).toEqual([]);
    expect(round.trace).toMatch(/^[0-9a-f]{32}$/u);
    // The vault's role, then its changes: every path the server vault's.
    expect(sent.map((r) => r.path)).toEqual(["/vaults/sv1", "/vaults/sv1/changes?since=0&limit=500"]);
    for (const request of sent) {
      expect(request.headers["x-allmend-client"]).toBe("web");
      expect(request.headers.traceparent).toContain(round.trace);
    }
    expect(vault.syncStatus()).toMatchObject({ state: "offline", reason: "signedOut" });
    vault.syncStop();
    expect(vault.syncStatus()).toMatchObject({ reason: "signedOut" });
  });

  it("words no answer at all as offline, to try again", async () => {
    const vault = await open();
    vault.syncSetRemote("https://s", "sv1", true);
    vault.syncStart(port(null).http, "https://s", "sv1", "d1", "Firefox");
    const round = (await vault.syncRound(false)) as { error: { code: string; retry: boolean } };
    expect(round.error).toMatchObject({ code: "offline", retry: true });
    const link = (await vault.syncRound(true)) as { error: { code: string; reached: boolean } };
    expect(link.error).toMatchObject({ code: "offline", reached: false });
    await expect(vault.syncEvents()).rejects.toMatchObject({ code: "unavailable", sync: "offline" });
  });

  it("reads the event stream as it arrives, and ends with the body", async () => {
    const vault = await open();
    vault.syncSetRemote("https://s", "sv1", true);
    const { http, sent } = port({ status: 200, body: "" }, ["event: head\nda", 'ta: {"rev":7}\n\n: keep-alive\n\nevent: rev\ndata: {"rev":8}\n\nevent: resync\ndata: {}\n\n']);
    vault.syncStart(http, "https://s", "sv1", "d1", "Firefox");
    const events = await vault.syncEvents();
    expect(sent.at(-1)).toMatchObject({ method: "GET", path: "/vaults/sv1/events" });
    expect(await events.next()).toEqual({ kind: "head", rev: 7 });
    expect(await events.next()).toEqual({ kind: "keepAlive", rev: null });
    expect(await events.next()).toEqual({ kind: "rev", rev: 8 });
    expect(await events.next()).toEqual({ kind: "resync", rev: null });
    expect(await events.next()).toBeNull();
  });

  it("words a broken stream and a refused one as the round's errors", async () => {
    const vault = await open();
    vault.syncSetRemote("https://s", "sv1", true);
    vault.syncStart(port({ status: 200, body: "" }, [new Error("network")]).http, "https://s", "sv1", "d1", "Firefox");
    const events = await vault.syncEvents();
    await expect(events.next()).rejects.toMatchObject({ code: "unavailable", field: "offline" });
    vault.syncStart(port({ status: 403, body: '{"code":"forbidden"}' }).http, "https://s", "sv1", "d1", "Firefox");
    await expect(vault.syncEvents()).rejects.toMatchObject({ sync: "accessLost" });
  });

  it("opens a server vault into the storage, synced, and takes in what a later round pulls (R-3.12.12)", async () => {
    const server = scripted();
    server.put("Shared.md", "# Shared\n- [ ] Plan\n");
    const storage = new MemoryStorage();
    const vault = (await wasm.openFromServer("server:sv1", storage, server.http, "https://s", "sv1", "Shared", "d1", "Firefox")) as WebVault;
    // Every file is in the storage, the remote with them, and the sync runs.
    expect(new TextDecoder().decode((await storage.read("Shared.md")) ?? new Uint8Array())).toBe("# Shared\n- [ ] Plan\n");
    expect(await storage.read(".allmend/config.toml")).not.toBeNull();
    expect(await storage.read(".allmend/local/remote.json")).not.toBeNull();
    expect(vault.syncRemote()).toEqual({ server: "https://s", vault_id: "sv1" });
    const opened = vault.syncStatus() as { state: string; server: string; lastSync?: number };
    expect(opened).toMatchObject({ state: "synced", server: "https://s" });
    expect(typeof opened.lastSync).toBe("number");
    // Another device edits; the next round pulls it, names it, and the session reads it.
    server.put("Shared.md", "# Shared\n- [x] Plan\n");
    server.put("New.md", "# New\n");
    const round = (await vault.syncRound(false)) as { status: { state: string; lastSync?: number }; changed: string[]; error: unknown };
    expect(round.error).toBeNull();
    expect([...round.changed].sort()).toEqual(["New.md", "Shared.md"]);
    expect(round.changed.some((p) => p.startsWith(".allmend/local"))).toBe(false);
    expect(round.status.state).toBe("synced");
    expect(round.status.lastSync).toBeGreaterThanOrEqual(opened.lastSync ?? 0);
    expect((vault.readNote("Shared.md") as { text: string }).text).toBe("# Shared\n- [x] Plan\n");
    await vault.flush();
    expect(new TextDecoder().decode((await storage.read("New.md")) ?? new Uint8Array())).toBe("# New\n");
  });

  it("opens a vault whose first round reached the server and then failed with no last sync", async () => {
    const server = scripted();
    server.put("Shared.md", "# Shared\n");
    // The manifest for the config, the role, the changes and the note's blob answer: the round
    // got the server's files; the push of what the vault wrote gets no answer.
    server.failFrom(6);
    const storage = new MemoryStorage();
    const vault = (await wasm.openFromServer("server:sv1", storage, server.http, "https://s", "sv1", "Shared", "d1", "Firefox").catch((e: unknown) => e)) as WebVault | { code: string };
    if (!("syncStatus" in vault)) throw new Error(`the first round did not reach the server: ${JSON.stringify(vault)}`);
    const status = vault.syncStatus() as { state: string; lastSync?: number };
    expect(status.state).not.toBe("synced");
    expect(status.lastSync).toBeUndefined();
  });

  it("opens nothing from a server it can't reach", async () => {
    const storage = new MemoryStorage();
    await expect(wasm.openFromServer("server:sv1", storage, port(null).http, "https://s", "sv1", "Shared", "d1", "Firefox")).rejects.toMatchObject({ sync: "offline" });
    expect(await storage.list()).toEqual([]);
    await expect(wasm.openFromServer("server:sv1", storage, port(null).http, "https://s", "bad id!", "Shared", "d1", "Firefox")).rejects.toMatchObject({ code: "invalid" });
  });
});
