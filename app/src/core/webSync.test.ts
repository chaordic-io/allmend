// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.8 to R-3.12.12: the web app's sync loop. Rounds run on the triggers the desktop's do,
// under the vault's lock, with what another tab wrote taken in first and what the round wrote
// flushed after; a refused cookie signs every vault out; a claim waits for the server.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { pageLocker } from "@vault-wasm/js/src/storage";
import type { SyncHttp } from "@vault-wasm/js/src/http";
import { AccountsFailure, NO_SYNC_PEOPLE } from "../platform/accounts";
import { BACKOFF_MS, createWebSync, DEBOUNCE_MS, SAFETY_MS, SILENCE_MS, type Mounted, type SyncHost, type SyncVaultLike } from "./webSync";
import type { WebServer, WebSession } from "./webServer";
import type { CoreEvent, Op, SyncStatus, VaultId } from "./types";

const V = "v1" as VaultId;
const SESSION: WebSession = { userId: "u1", email: "sam@example.org", deviceId: "d1", deviceName: "Firefox" };
const SYNCED = { state: "synced", server: "https://s", lastSync: 5 } as const;

interface RoundAnswer {
  status: SyncStatus;
  changed: string[];
  error: { code: string; message: string; retry: boolean; reached: boolean; paths: string[] } | null;
  trace: string;
}
const ok = (changed: string[] = []): RoundAnswer => ({ status: SYNCED, changed, error: null, trace: "t" });
const failed = (code: string, retry = false, reached = false, paths: string[] = []): RoundAnswer => ({ status: { state: "offline", pending: 1, server: "https://s" }, changed: [], error: { code, message: code, retry, reached, paths }, trace: "t" });

/** A stream the test feeds: `push` an event, `end` it. */
function stream() {
  const queue: unknown[] = [];
  let wake: (() => void) | null = null;
  return {
    push(event: unknown) {
      queue.push(event);
      wake?.();
    },
    next(): Promise<unknown> {
      if (queue.length > 0) return Promise.resolve(queue.shift());
      return new Promise((resolve) => {
        wake = () => {
          wake = null;
          resolve(queue.shift());
        };
      });
    },
  };
}

/** A vault whose sync calls are recorded and answered as the test sets. */
function vault(remote: { server: string; vault_id: string } | null = { server: "https://s", vault_id: "sv1" }) {
  const log: string[] = [];
  const state = {
    remote,
    rounds: [] as RoundAnswer[],
    events: [] as ReturnType<typeof stream>[],
    eventsFail: false,
    claim: null as unknown,
    roundFails: null as unknown,
    /** Fails the next round only, as `roundFails` every one. */
    roundFailsOnce: null as unknown,
    /** While set, a round waits for it before it answers (a request in flight). */
    roundHeld: null as Promise<void> | null,
  };
  const v: SyncVaultLike = {
    summary: () => ({ id: V, name: "Work" }),
    syncRemote: () => state.remote,
    syncSetRemote: (server, vaultId, fresh, name) => {
      log.push(`setRemote ${server} ${vaultId} ${String(fresh)}${name === undefined ? "" : ` named ${name}`}`);
      state.remote = { server, vault_id: vaultId };
    },
    syncDisconnect: () => {
      log.push("disconnect");
      state.remote = null;
    },
    syncStart: (_http, server, vaultId, device, label) => log.push(`start ${server} ${vaultId} ${device} ${label}`),
    syncStop: () => log.push("stop"),
    syncRound: (link) => {
      log.push(`round ${String(link)}`);
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- vault-wasm rejects with the core's ApiError as a plain value
      if (state.roundFails !== null) return Promise.reject(state.roundFails);
      const once = state.roundFailsOnce;
      state.roundFailsOnce = null;
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- as above
      if (once !== null) return Promise.reject(once);
      const answer = state.rounds.shift() ?? ok();
      const held = state.roundHeld;
      if (held === null) return Promise.resolve(answer);
      return held.then(() => {
        log.push("round ended");
        return answer;
      });
    },
    syncStatus: () => (state.remote === null ? { state: "local" } : { state: "offline", pending: 2, reason: "signedOut", server: state.remote.server }),
    syncEvents: () => {
      log.push("events");
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- as the binding rejects
      if (state.eventsFail) return Promise.reject({ code: "unavailable", sync: "offline" });
      const s = stream();
      state.events.push(s);
      return Promise.resolve(s);
    },
    syncClaim: (op, handle) => {
      log.push(`claim ${JSON.stringify(op)} ${String(handle)}`);
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- as the binding rejects
      if (state.claim instanceof Error || (typeof state.claim === "object" && state.claim !== null && "code" in state.claim)) return Promise.reject(state.claim);
      return Promise.resolve({ files: [{ path: "a.md", hash: null }], change: null, next: null, created: null, changes: [] });
    },
  };
  const mounted: Mounted = {
    vault: v,
    lock: `wal-${V}`,
    client: {
      read: (f) => Promise.resolve(f(v)),
      write: (f) => {
        log.push("write");
        return Promise.resolve({ result: f(v), conflicts: [] });
      },
      refresh: () => {
        log.push("refresh");
        return Promise.resolve({ changed: [] });
      },
      flush: () => {
        log.push("flush");
        return Promise.resolve({ conflicts: [] });
      },
    },
  };
  return { log, state, mounted };
}

function fakeServer(session: WebSession | null = SESSION) {
  const listeners = new Set<(s: WebSession | null) => void>();
  let current = session;
  let unreachable = false;
  const server: WebServer & { set(s: WebSession | null): void; unreachable(on: boolean): void } = {
    origin: "https://s",
    session: () => (unreachable ? Promise.reject(new AccountsFailure("unavailable")) : Promise.resolve(current)),
    signIn: () => Promise.resolve(SESSION),
    signUp: () => Promise.resolve(SESSION),
    signOut: () => Promise.resolve(true),
    forget: () => {
      server.set(null);
    },
    devices: () => Promise.resolve([{ id: "d1", name: "Firefox", createdAt: "x", lastUsedAt: null, current: true }]),
    revokeDevice: () => Promise.resolve(),
    vaults: () => Promise.resolve([{ id: "sv9", name: "Shared", role: "editor" }]),
    createVault: (name) => Promise.resolve(`new-${name}`),
    members: () => Promise.resolve([{ userId: "u1", handle: "sam" }, { userId: "u2", handle: "mia" }]),
    info: () => Promise.resolve(null),
    acceptInvite: () => Promise.resolve({ refused: "notFound" }),
    vaultInvites: () => Promise.resolve({ owner: false, invites: [] }),
    invite: () => Promise.reject(new AccountsFailure("refused")),
    revokeInvite: () => Promise.reject(new AccountsFailure("refused")),
    serverPage: () => Promise.resolve({ operator: false, userId: "u1", accounts: [], ownVaults: [] }),
    setOperator: () => Promise.reject(new AccountsFailure("refused")),
    setSignup: () => Promise.reject(new AccountsFailure("refused")),
    setAccountDisabled: () => Promise.reject(new AccountsFailure("refused")),
    removeAccount: () => Promise.reject(new AccountsFailure("refused")),
    exportVault: () => Promise.resolve("/vaults/v/export"),
    importVault: () => Promise.reject(new AccountsFailure("refused")),
    reportError: () => Promise.resolve(),
    onChange: (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    set(s) {
      current = s;
      for (const l of listeners) l(s);
    },
    unreachable(on) {
      unreachable = on;
    },
  };
  return server;
}

function http(): SyncHttp & { cancelled: number } {
  const h = {
    cancelled: 0,
    send: () => Promise.reject(new Error("not used")),
    stream: () => Promise.reject(new Error("not used")),
    cancelStreams: () => {
      h.cancelled += 1;
    },
  };
  return h;
}

function setup(options: { remote?: { server: string; vault_id: string } | null; session?: WebSession | null } = {}) {
  const v = vault(options.remote === undefined ? { server: "https://s", vault_id: "sv1" } : options.remote);
  const server = fakeServer(options.session === undefined ? SESSION : options.session);
  const port = http();
  const sync = createWebSync(server, () => port, pageLocker());
  const events: CoreEvent[] = [];
  const reported: [unknown, string][] = [];
  const host: SyncHost = { emit: (e) => events.push(e), report: (e, op) => reported.push([e, op]) };
  const opened: string[] = [];
  sync.bind(host, {
    openFromServer: (id, name, session) => {
      opened.push(`${id} ${name} ${session.deviceId}`);
      return Promise.resolve(`server:${id}` as VaultId);
    },
    // The vault set up is the test's, open and not syncing yet.
    setUpServerVault: (id, name, created) => {
      opened.push(`set up ${id} ${name} ${created.locale} ${String(created.starters)}`);
      sync.attach(V, v.mounted);
      return Promise.resolve(V);
    },
  });
  return { ...v, server, port, sync, events, reported, opened };
}

/** Lets every queued promise run, the timers as they are. */
const settle = async () => {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
};
const statuses = (events: CoreEvent[]) => events.flatMap((e) => (e.kind === "syncStatus" ? [e.status.state] : []));

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("the web sync loop (R-3.12.8, R-3.12.9, R-3.12.10, R-3.12.11)", () => {
  it("starts a vault on its server as this browser's device, rounds at once and follows the event stream", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.log).toContain("start https://s sv1 d1 Firefox");
    // Each round takes in what another tab wrote first, and flushes what it wrote after.
    const round = t.log.indexOf("round false");
    expect(t.log[round - 1]).toBe("refresh");
    expect(t.log[round + 1]).toBe("flush");
    expect(statuses(t.events)).toEqual(["syncing", "synced"]);
    expect(t.sync.summary()).toMatchObject({ state: "synced", vault: V, vaults: [{ ...SYNCED, vault: V }] });
    // An announcement brings a round; a keep-alive doesn't.
    t.state.events[0]?.push({ kind: "keepAlive", rev: null });
    await settle();
    expect(t.log.filter((l) => l === "round false")).toHaveLength(1);
    t.state.rounds.push(ok(["a.md"]));
    t.state.events[0]?.push({ kind: "rev", rev: 4 });
    await settle();
    expect(t.log.filter((l) => l === "round false")).toHaveLength(2);
    // What a round changed reaches the views.
    expect(t.events).toContainEqual({ kind: "vaultChanged", vault: V, paths: ["a.md"] });
    t.sync.detach(V);
    expect(t.log.at(-1)).toBe("stop");
    expect(t.port.cancelled).toBeGreaterThan(0);
  });

  it("rounds a second after an edit, on focus and on the safety timer; one asked while one runs follows it", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    const rounds = () => t.log.filter((l) => l === "round false").length;
    expect(rounds()).toBe(1);
    t.sync.localChanged(V);
    t.sync.localChanged(V);
    await vi.advanceTimersByTimeAsync(DEBOUNCE_MS - 1);
    expect(rounds()).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    await settle();
    expect(rounds()).toBe(2);
    t.sync.roundAll();
    t.sync.roundAll();
    await settle();
    expect(rounds()).toBe(4);
    await vi.advanceTimersByTimeAsync(SAFETY_MS);
    await settle();
    expect(rounds()).toBe(5);
    t.sync.detach(V);
  });

  it("retries a round that failed for a while, waiting longer each time, and stops when it worked", async () => {
    const t = setup();
    t.state.rounds.push(failed("offline", true), failed("offline", true), ok());
    t.sync.attach(V, t.mounted);
    await settle();
    const rounds = () => t.log.filter((l) => l === "round false").length;
    expect(rounds()).toBe(1);
    expect(t.sync.summary()).toMatchObject({ state: "offline" });
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0]);
    await settle();
    expect(rounds()).toBe(2);
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0]);
    expect(rounds()).toBe(2);
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0]);
    await settle();
    expect(rounds()).toBe(3);
    expect(t.sync.summary()).toMatchObject({ state: "synced" });
    // A refusal retrying can't fix waits for the next trigger.
    t.state.rounds.push(failed("accessLost"));
    t.sync.roundAll();
    await settle();
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[1]);
    expect(rounds()).toBe(4);
    t.sync.detach(V);
  });

  it("signs every vault out when the server no longer takes the cookie, and starts again on sign-in (R-3.4.32)", async () => {
    const t = setup();
    t.state.rounds.push(failed("signedOut"));
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.log).toContain("stop");
    expect(t.sync.summary()).toMatchObject({ state: "offline", reason: "signedOut", pending: 2 });
    // Signed out, an edit only changes the count shown.
    t.sync.localChanged(V);
    await settle();
    expect(t.log.filter((l) => l === "round false")).toHaveLength(1);
    t.server.set(SESSION);
    await settle();
    expect(t.log.filter((l) => l.startsWith("start"))).toHaveLength(2);
    expect(t.sync.summary()).toMatchObject({ state: "synced" });
    t.sync.detach(V);
  });

  it("shows a vault on this device only as local, and one whose server can't be reached as offline until it can", async () => {
    const local = setup({ remote: null });
    local.sync.attach(V, local.mounted);
    await settle();
    expect(local.sync.summary()).toEqual({ state: "local", vaults: [{ state: "local", vault: V }] });
    expect(local.log).not.toContain("round false");
    const away = setup();
    away.server.unreachable(true);
    away.sync.attach(V, away.mounted);
    await settle();
    expect(away.sync.summary()).toMatchObject({ state: "offline", server: "https://s" });
    away.server.unreachable(false);
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0]);
    await settle();
    expect(away.sync.summary()).toMatchObject({ state: "synced" });
    away.sync.detach(V);
  });

  it("never syncs a folder linked to another server with this one (R-3.12.8)", async () => {
    const t = setup({ remote: { server: "https://elsewhere.example", vault_id: "sv1" } });
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.log.filter((l) => l.startsWith("start") || l.startsWith("round") || l === "events")).toEqual([]);
    expect(t.sync.summary()).toMatchObject({ state: "offline", reason: "signedOut", server: "https://elsewhere.example" });
    t.sync.localChanged(V);
    t.sync.roundAll();
    await vi.advanceTimersByTimeAsync(SAFETY_MS);
    expect(t.log.filter((l) => l.startsWith("round"))).toEqual([]);
    // The same origin written another way is this server.
    const same = setup({ remote: { server: "https://s/", vault_id: "sv1" } });
    same.sync.attach(V, same.mounted);
    await settle();
    expect(same.log).toContain("start https://s/ sv1 d1 Firefox");
    t.sync.detach(V);
    same.sync.detach(V);
  });

  it("reports a round that could not run at all and shows the vault's own state", async () => {
    const t = setup();
    t.state.roundFails = { code: "io", message: "storage" };
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.reported).toEqual([[{ code: "io", message: "storage" }, "syncRound"]]);
    expect(t.sync.summary()).toMatchObject({ state: "offline", reason: "signedOut" });
    t.sync.detach(V);
  });

  it("opens a silent event stream again, and one that could not be opened after a wait", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.log.filter((l) => l === "events")).toHaveLength(1);
    // Silent for too long: cancelled, which ends it; opened again after the first wait.
    await vi.advanceTimersByTimeAsync(SILENCE_MS);
    expect(t.port.cancelled).toBe(1);
    t.state.events[0]?.push(null);
    await settle();
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0]);
    await settle();
    expect(t.log.filter((l) => l === "events")).toHaveLength(2);
    t.state.eventsFail = true;
    t.state.events[1]?.push(null);
    await settle();
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0]);
    await settle();
    expect(t.log.filter((l) => l === "events")).toHaveLength(3);
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[0] * 2);
    await settle();
    expect(t.log.filter((l) => l === "events")).toHaveLength(4);
    t.sync.detach(V);
  });
});

describe("claims through the server (R-3.4.30)", () => {
  const claim: Op = { kind: "claim_task", task: { vault: V, path: "a.md" as never, line: 1, id: null } };

  it("leaves ops that hold no claim, and any op of a vault on this device only, to the session", async () => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    expect(await t.sync.claim(V, [claim])).toBeNull();
    expect(await t.sync.claim(V, [{ kind: "complete_task" } as unknown as Op])).toBeNull();
    expect(await t.sync.claim("other" as VaultId, [claim])).toBeNull();
  });

  it("confirms a claim under the vault's lock as the account's member, and refuses one sent with other ops", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    t.log.length = 0;
    expect(await t.sync.claim(V, [claim])).toMatchObject({ files: [{ path: "a.md" }] });
    expect(t.log).toEqual(["refresh", `claim ${JSON.stringify(claim)} sam`, "flush"]);
    expect(t.events).toContainEqual({ kind: "vaultChanged", vault: V, paths: ["a.md"] });
    await expect(t.sync.claim(V, [claim, claim])).rejects.toMatchObject({ code: "invalid" });
    t.state.claim = { code: "unavailable", message: "offline", field: "server" };
    await expect(t.sync.claim(V, [claim])).rejects.toMatchObject({ code: "unavailable", field: "server" });
    t.sync.detach(V);
  });
});

describe("connecting a vault (R-3.4.34, R-3.12.12)", () => {
  it("uploads a vault as a new server vault named as the vault, its remote written before the first round", async () => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    await t.sync.upload(V);
    expect(t.log).toContain("setRemote https://s new-Work true");
    expect(t.log.indexOf("setRemote https://s new-Work true")).toBeLessThan(t.log.indexOf("round true"));
    await settle();
    expect(t.sync.summary()).toMatchObject({ state: "synced" });
    await expect(t.sync.upload(V, "x")).rejects.toMatchObject({ code: "connected" });
    t.sync.detach(V);
  });

  // The product owner, 2026-12-26 (Q1 "rename at once"): a name typed names the vault too.
  it("uploads under a name typed: the vault is named so with its remote, before the first round (R-3.4.34)", async () => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    await t.sync.upload(V, "Notes");
    const set = t.log.indexOf("setRemote https://s new-Notes true named Notes");
    expect(set).toBeGreaterThanOrEqual(0);
    expect(set).toBeLessThan(t.log.indexOf("round true"));
    t.sync.detach(V);
  });

  it("an Upload whose first round could not run at all is still linked, and its runner runs again", async () => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    t.state.roundFailsOnce = { code: "io", message: "quota" };
    await expect(t.sync.upload(V, "Named")).rejects.toMatchObject({ message: "quota" });
    expect(t.state.remote).toEqual({ server: "https://s", vault_id: "new-Named" });
    await settle();
    const after = t.log.slice(t.log.indexOf("round true") + 1);
    expect(after).toContain("stop");
    expect(after).toContain("start https://s new-Named d1 Firefox");
    expect(after).toContain("round false");
    expect(t.sync.summary()).toMatchObject({ state: "synced" });
    t.sync.detach(V);
  });

  it("an Upload whose round failed is still linked, and the runner keeps trying", async () => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    t.state.rounds.push(failed("offline", true));
    await t.sync.upload(V, "Named");
    expect(t.state.remote).toEqual({ server: "https://s", vault_id: "new-Named" });
    t.sync.detach(V);
  });

  it("links to a server vault once its first request got through, else refuses with what differs", async () => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    t.state.rounds.push(failed("filesDiffer", false, false, ["a.md"]));
    const refused = await t.sync.link(V, "sv2").catch((e: unknown) => e);
    expect(refused).toMatchObject({ code: "filesDiffer", paths: ["a.md"] });
    expect(t.state.remote).toBeNull();
    t.state.rounds.push(failed("offline", true));
    await expect(t.sync.link(V, "sv2")).rejects.toMatchObject({ code: "unavailable" });
    expect(t.state.remote).toBeNull();
    t.state.rounds.push(failed("offline", true, true));
    await t.sync.link(V, "sv2");
    expect(t.state.remote).toEqual({ server: "https://s", vault_id: "sv2" });
    await expect(t.sync.link(V, "sv3")).rejects.toMatchObject({ code: "connected" });
    t.sync.detach(V);
  });

  it.each([
    ["signedOut", "signedOut"],
    ["accessLost", "accessLost"],
    ["readOnly", "refused"],
    ["failed", "internal"],
  ])("words a link's %s as %s", async (code, worded) => {
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    t.state.rounds.push(failed(code));
    await expect(t.sync.link(V, "sv2")).rejects.toMatchObject({ code: worded });
    t.sync.detach(V);
  });

  it("R-3.6.169: words a link's round past the storage quota as that limit, never as read-only", async () => {
    // As the binding fails it (crates/vault-wasm/src/sync.rs `failure_code`, task app-sync/43).
    const t = setup({ remote: null });
    t.sync.attach(V, t.mounted);
    await settle();
    t.state.rounds.push(failed("quota"));
    const refused = await t.sync.link(V, "sv2").catch((e: unknown) => e);
    expect(refused).toMatchObject({ code: "refused", field: "quota", serverCode: "quota_exceeded" });
    t.sync.detach(V);
  });

  it("R-3.6.169: shows a linked vault's quota status as the binding gave it and honours the binding's retry: false", async () => {
    // Only the runner's side: the binding marks a quota round as not retried (`retry: e.is_retried()`
    // in crates/vault-wasm/src/bindings/web_sync.rs); that a quota round is never retried is proven by
    // `r_3_6_169_a_round_past_the_quota_fails_with_the_quota_code` in crates/vault-wasm/src/sync.rs.
    const linked = setup();
    linked.state.rounds.push({ ...failed("quota", false, true), status: { state: "error", code: "quota", message: "quota_exceeded", server: "https://s" } });
    linked.sync.attach(V, linked.mounted);
    await settle();
    expect(linked.sync.summary()).toMatchObject({ state: "error", code: "quota" });
    await vi.advanceTimersByTimeAsync(BACKOFF_MS[1]);
    expect(linked.log.filter((l) => l === "round false")).toHaveLength(1);
    linked.sync.detach(V);
  });

  it("needs this browser signed in to connect or open", async () => {
    const t = setup({ remote: null, session: null });
    t.sync.attach(V, t.mounted);
    await settle();
    await expect(t.sync.link(V, "sv2")).rejects.toMatchObject({ code: "notSignedIn" });
    await expect(t.sync.open("sv9")).rejects.toMatchObject({ code: "notSignedIn" });
    await expect(t.sync.upload("nope" as VaultId)).rejects.toMatchObject({ code: "notFound" });
  });

  it("opens a server vault of the account by its name there, and refuses one it is not a member of", async () => {
    const t = setup();
    expect(await t.sync.open("sv9")).toBe("server:sv9");
    expect(t.opened).toEqual(["sv9 Shared d1"]);
    await expect(t.sync.open("sv0")).rejects.toMatchObject({ code: "accessLost" });
  });

  // The product owner, 2026-12-26: Open from server didn't know a server vault already open.
  it("opens a server vault open in this browser already as that vault, never downloading it again", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    expect([...(await t.sync.opened())]).toEqual([["sv1", V]]);
    expect(await t.sync.open("sv1")).toBe(V);
    expect(t.opened).toEqual([]);
    // Another server's vault is not this one's.
    t.state.remote = { server: "https://elsewhere", vault_id: "sv9" };
    expect([...(await t.sync.opened())]).toEqual([]);
    t.sync.detach(V);
  });

  // Review app-ui-core#1: two open vaults may sync with one server vault; each one's own link
  // names its server vault (Settings → People's invites), where `opened` keeps only the first.
  it("names each open vault's server vault by its own link, two on one server vault too", async () => {
    const t = setup();
    const second = vault();
    const W = "browser-2" as VaultId;
    t.sync.attach(V, t.mounted);
    t.sync.attach(W, second.mounted);
    await settle();
    expect([...(await t.sync.opened())]).toEqual([["sv1", V]]);
    expect(await t.sync.serverVaultOf(V)).toBe("sv1");
    expect(await t.sync.serverVaultOf(W)).toBe("sv1");
    // Another server's vault syncs with none of this one's.
    second.state.remote = { server: "https://elsewhere", vault_id: "sv9" };
    expect(await t.sync.serverVaultOf(W)).toBeNull();
    t.sync.detach(V);
    t.sync.detach(W);
  });

  // The product owner, 2026-12-26: a New vault on the web "same as desktop" (R-3.12.12).
  it("sets a New vault up in the folder of its new server vault, its remote written first, then rounds it", async () => {
    const t = setup({ remote: null });
    expect(await t.sync.create("sv9", "Garden", { statuses: ["To do"], locale: "de-CH", starters: true })).toBe(V);
    expect(t.opened).toEqual(["set up sv9 Garden de-CH true"]);
    const set = t.log.indexOf("setRemote https://s sv9 true");
    expect(set).toBeGreaterThanOrEqual(0);
    expect(t.log.indexOf("round true")).toBeGreaterThan(set);
    t.sync.detach(V);
  });

  it("words a download that failed as the accounts UI reads it", async () => {
    const t = setup();
    t.sync.bind({ emit: () => undefined, report: () => undefined }, {
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- as the binding rejects
      openFromServer: () => Promise.reject({ code: "unavailable", message: "no answer", sync: "offline" }),
      setUpServerVault: () => Promise.reject(new Error("unused")),
    });
    await expect(t.sync.open("sv9")).rejects.toMatchObject({ code: "unavailable", message: "no answer" });
    t.sync.bind({ emit: () => undefined, report: () => undefined }, { openFromServer: () => Promise.reject(new Error("quota")), setUpServerVault: () => Promise.reject(new Error("unused")) });
    await expect(t.sync.open("sv9")).rejects.toThrow("quota");
  });

  it("disconnects a vault: its sync stops, every file stays", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    await t.sync.disconnect(V);
    expect(t.log).toContain("disconnect");
    await settle();
    expect(t.sync.summary()).toMatchObject({ state: "local" });
    await expect(t.sync.disconnect(V)).rejects.toMatchObject({ code: "notConnected" });
    t.sync.detach(V);
  });

  it("disconnects only after a round in flight ended, under the vault's lock", async () => {
    const t = setup();
    let answer: () => void = () => undefined;
    t.state.roundHeld = new Promise<void>((resolve) => {
      answer = resolve;
    });
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.log).toContain("round false");
    const done = t.sync.disconnect(V);
    await settle();
    expect(t.log).not.toContain("disconnect");
    answer();
    await done;
    // The round's state is saved and flushed first; the disconnect then removes it.
    expect(t.log.indexOf("round ended")).toBeLessThan(t.log.indexOf("disconnect"));
    expect(t.log.slice(t.log.indexOf("disconnect") - 2)).toEqual(expect.arrayContaining(["refresh", "write", "disconnect", "flush"]));
    expect(t.state.remote).toBeNull();
    t.sync.detach(V);
  });
});

describe("who is who in a vault on the server (app-sync §3.6, §Q7)", () => {
  it("names the account's member and the devices, and keeps them for when the server is away", async () => {
    const t = setup();
    t.sync.attach(V, t.mounted);
    await settle();
    const people = { me: "sam", names: { "user:u1": "sam", "user:u2": "mia", "device:d1": "Firefox" } };
    expect(await t.sync.people(V)).toEqual(people);
    t.server.unreachable(true);
    expect(await t.sync.people(V)).toEqual(people);
    t.sync.detach(V);
    const local = setup({ remote: null });
    local.sync.attach(V, local.mounted);
    expect(await local.sync.people(V)).toEqual(NO_SYNC_PEOPLE);
    const out = setup({ session: null });
    out.sync.attach(V, out.mounted);
    expect(await out.sync.people(V)).toEqual(NO_SYNC_PEOPLE);
  });
});

describe("the one indicator (R-3.4.35)", () => {
  it("shows the most urgent vault: error, access lost, signed out, offline, syncing, synced, local", async () => {
    const make = (status: SyncStatus) => {
      const t = setup();
      t.state.rounds.push({ ...ok(), status });
      return t;
    };
    const server = fakeServer();
    const sync = createWebSync(server, http, pageLocker());
    sync.bind({ emit: () => undefined, report: () => undefined }, { openFromServer: () => Promise.reject(new Error("no")), setUpServerVault: () => Promise.reject(new Error("no")) });
    const order: SyncStatus[] = [
      { state: "synced" },
      { state: "offline", pending: 0 },
      { state: "offline", pending: 0, reason: "signedOut" },
      { state: "offline", pending: 0, reason: "accessLost" },
      { state: "error", message: "x" },
    ];
    for (const [i, status] of order.entries()) {
      const t = make(status);
      sync.attach(`v${String(i)}` as VaultId, t.mounted);
      await settle();
      expect(sync.summary()).toMatchObject({ state: status.state, vault: `v${String(i)}` });
    }
    expect(sync.summary().vaults).toHaveLength(order.length);
  });
});

describe("R-3.6.176: where live co-editing connects (the live hub follows these targets)", () => {
  it("names a vault that syncs with this server, as its server vault and user, and drops it on detach and sign-out", async () => {
    const t = setup();
    let heard = 0;
    const stop = t.sync.onTargets(() => {
      heard += 1;
    });
    expect(t.sync.liveTargets().size).toBe(0);
    t.sync.attach(V, t.mounted);
    await settle();
    expect([...t.sync.liveTargets()]).toEqual([[V, { serverVault: "sv1", userId: "u1" }]]);
    expect(heard).toBe(1);
    t.sync.detach(V);
    expect(t.sync.liveTargets().size).toBe(0);
    expect(heard).toBe(2);
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.sync.liveTargets().size).toBe(1);
    const before = heard;
    // Signed out: no live stream keeps going with the old session.
    t.server.set(null);
    await settle();
    expect(t.sync.liveTargets().size).toBe(0);
    expect(heard).toBeGreaterThan(before);
    stop();
    t.sync.detach(V);
  });

  it("never names a folder linked to another server", async () => {
    const t = setup({ remote: { server: "https://elsewhere.example", vault_id: "sv1" } });
    let heard = 0;
    const stop = t.sync.onTargets(() => {
      heard += 1;
    });
    t.sync.attach(V, t.mounted);
    await settle();
    expect(t.sync.liveTargets().size).toBe(0);
    expect(heard).toBe(0);
    stop();
    t.sync.detach(V);
  });
});
