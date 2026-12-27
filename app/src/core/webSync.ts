// SPDX-License-Identifier: AGPL-3.0-or-later
// The web app's sync loop (R-3.12.8 to R-3.12.12; docs/proposals/app-sync.md §3.3, §3.4, §3.6,
// §3.13): one runner per open vault on the server that serves the app, as the desktop shell's
// SyncRunner does natively. A round runs at start, on each announcement of the vault's event
// stream, 1 s after a local edit, on window focus, at least every 5 minutes, and after a failure
// that retrying can fix with backoff from 1 s to 60 s; a stream silent for 30 s is opened again.
// Each round (and each confirmed claim) holds the vault's Web Lock, so the tabs of one browser
// take turns, and takes in what another tab wrote first (R-3.12.11). The round itself is
// vault-wasm's (`syncRound`, vault-core's one implementation), on the mirror beside the client's
// queue; what it wrote is flushed through the queue after it (R-3.12.2, R-3.12.6).
import { fetchHttp, withSyncLock, type SyncHttp } from "@vault-wasm/js/src/http";
import { defaultLocker, type Locker } from "@vault-wasm/js/src/storage";
import { AccountsFailure, NO_SYNC_PEOPLE, type SyncPeople } from "../platform/accounts";
import { CoreError, toCoreError } from "./errors";
import { urgency } from "./syncUrgency";
import type { WebServer, WebSession } from "./webServer";
import type { ApplyResult, CoreEvent, NewVault, NotePath, Op, SyncStatus, SyncSummary, VaultId, VaultSyncStatus } from "./types";

/** A local edit waits this long for more before its round (R-3.4.26). */
export const DEBOUNCE_MS = 1000;
/** The safety round's interval, should a stream stall unnoticed (app-sync §3.3). */
export const SAFETY_MS = 5 * 60_000;
/** A stream that hears nothing for this long is opened again: twice the server's keep-alive (R-3.4.26). */
export const SILENCE_MS = 30_000;
/** The first and the longest wait before a retry (R-3.4.26). */
export const BACKOFF_MS = [1000, 60_000] as const;

/** The `WebVault` sync calls (crates/vault-wasm/src/bindings/web_sync.rs). */
export interface SyncVaultLike {
  summary(): unknown;
  syncRemote(): unknown;
  /** `name`: an Upload's name typed, which names the vault too (the product owner, 2026-12-26). */
  syncSetRemote(server: string, vaultId: string, fresh: boolean, name?: string): unknown;
  syncDisconnect(): unknown;
  syncStart(http: unknown, server: string, vaultId: string, device: string, label: string): unknown;
  syncStop(): unknown;
  syncRound(link: boolean): Promise<unknown>;
  syncStatus(): unknown;
  syncEvents(): Promise<{ next(): Promise<unknown> }>;
  syncClaim(op: unknown, handle: string | null): Promise<unknown>;
}

/** The client queue's calls the sync needs (vault-wasm/js `VaultClient`). */
export interface SyncClientLike {
  read<T>(f: (v: SyncVaultLike) => T): Promise<T>;
  write<T>(f: (v: SyncVaultLike) => T): Promise<{ result: T; conflicts: readonly string[] }>;
  refresh(): Promise<{ changed: string[] }>;
  flush(): Promise<{ conflicts: string[] }>;
}

/** A mounted vault, as the core hands it to the sync. */
export interface Mounted {
  readonly vault: SyncVaultLike;
  readonly client: SyncClientLike;
  /** What names its storage across tabs: the Web Lock's name. */
  readonly lock: string;
}

/** `{server, vault_id}` (vault-core `Remote`). */
interface Remote {
  readonly server: string;
  readonly vault_id: string;
}

/** A round's outcome (`SyncRound`). */
interface Round {
  readonly status: SyncStatus;
  readonly changed: readonly string[];
  readonly error: { readonly code: string; readonly message: string; readonly retry: boolean; readonly reached: boolean; readonly paths: readonly string[] } | null;
  readonly trace: string;
}

function remoteOf(raw: unknown): Remote | null {
  if (typeof raw !== "object" || raw === null) return null;
  const { server, vault_id } = raw as Record<string, unknown>;
  return typeof server === "string" && typeof vault_id === "string" ? { server, vault_id } : null;
}

/** Whether the server addresses `a` and `b` name the same origin (scheme, host and port). */
function sameOrigin(a: string, b: string): boolean {
  try {
    return new URL(a).origin === new URL(b).origin;
  } catch {
    return false;
  }
}

/** What the core gives the sync: its events and its error report. */
export interface SyncHost {
  emit(event: CoreEvent): void;
  report(error: unknown, operation: string): void;
}

/** Where a vault's live co-editing goes (R-3.6.176): its server vault, and who this browser is. */
export interface LiveTarget {
  readonly serverVault: string;
  readonly userId: string;
}

/** One open vault's sync. */
class Runner {
  status: SyncStatus = { state: "local" };
  /** Set while the vault syncs with this server: where its live co-editing goes. */
  target: LiveTarget | null = null;
  private stopped = false;
  /** Read through a call: a wait can stop the runner meanwhile, which a narrowed field would hide. */
  private halted(): boolean {
    return this.stopped;
  }
  private running: Promise<void> | null = null;
  private again = false;
  private failures = 0;
  private timers = new Set<ReturnType<typeof setTimeout>>();
  private debounce: ReturnType<typeof setTimeout> | null = null;
  private safety: ReturnType<typeof setInterval> | null = null;
  private readonly http: SyncHttp;
  private readonly id: VaultId;
  private readonly mounted: Mounted;
  private readonly hub: Hub;

  constructor(id: VaultId, mounted: Mounted, hub: Hub) {
    this.id = id;
    this.mounted = mounted;
    this.hub = hub;
    this.http = hub.makeHttp();
  }

  private show(status: SyncStatus) {
    this.status = status;
    if (!this.stopped) this.hub.host.emit({ kind: "syncStatus", vault: this.id, status });
  }

  /** Shows the vault's own idea of its state: local, or signed out with the edits that wait. */
  async showOwn(): Promise<void> {
    this.show((await this.mounted.client.read((v) => v.syncStatus())) as SyncStatus);
  }

  async start(): Promise<void> {
    const remote = remoteOf(await this.mounted.client.read((v) => v.syncRemote()));
    // The web app syncs only with the server that serves it (R-3.12.8): a folder another app
    // linked to another server shows its own state, and this server hears nothing of it.
    if (remote === null || this.stopped || !sameOrigin(remote.server, this.hub.server.origin)) {
      await this.showOwn();
      return;
    }
    let session: WebSession | null;
    try {
      session = await this.hub.server.session();
    } catch {
      // Not known while the server is out of reach: tried again on the next trigger.
      this.show({ state: "offline", pending: 0, server: remote.server });
      this.retry(() => void this.start());
      return;
    }
    if (session === null || this.halted()) {
      await this.showOwn();
      return;
    }
    this.mounted.vault.syncStart(this.http, remote.server, remote.vault_id, session.deviceId, session.deviceName);
    this.target = { serverVault: remote.vault_id, userId: session.userId };
    this.hub.targetsChanged();
    this.safety = setInterval(() => void this.round(), SAFETY_MS);
    void this.round();
    void this.listen();
  }

  stop(): void {
    this.stopped = true;
    if (this.target !== null) {
      this.target = null;
      this.hub.targetsChanged();
    }
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
    if (this.debounce !== null) clearTimeout(this.debounce);
    if (this.safety !== null) clearInterval(this.safety);
    this.http.cancelStreams();
    this.mounted.vault.syncStop();
  }

  /** A local edit: a round after the debounce; signed out, the waiting count follows. */
  localChanged(): void {
    if (this.stopped) return;
    if (this.safety === null) {
      void this.showOwn();
      return;
    }
    if (this.debounce !== null) clearTimeout(this.debounce);
    this.debounce = setTimeout(() => {
      this.debounce = null;
      void this.round();
    }, DEBOUNCE_MS);
  }

  /** A round now, unless the sync is not running; one asked while one runs follows it. */
  round(): Promise<void> {
    if (this.stopped || this.safety === null) return Promise.resolve();
    if (this.running !== null) {
      this.again = true;
      return this.running;
    }
    this.running = this.runRound().finally(() => {
      this.running = null;
      if (this.again && !this.stopped) {
        this.again = false;
        void this.round();
      }
    });
    return this.running;
  }

  private async runRound(): Promise<void> {
    const { server, skipped, tooLarge, lastSync } = this.status;
    this.show({ state: "syncing", ...(server === undefined ? {} : { server }), ...(skipped === undefined ? {} : { skipped }), ...(tooLarge === undefined ? {} : { tooLarge }), ...(lastSync === undefined ? {} : { lastSync }) });
    let round: Round;
    try {
      round = await this.hub.locked(this.mounted, () => this.mounted.vault.syncRound(false) as Promise<Round>);
    } catch (error) {
      // The round could not run at all (the storage failed): the vault's own state, reported.
      this.hub.host.report(error, "syncRound");
      await this.showOwn();
      return;
    }
    if (round.changed.length > 0) this.hub.host.emit({ kind: "vaultChanged", vault: this.id, paths: round.changed as NotePath[] });
    this.show(round.status);
    if (round.error === null) {
      this.failures = 0;
      return;
    }
    if (round.error.code === "signedOut") {
      // The server no longer takes this browser's cookie: every vault of it shows signed out (R-3.4.32).
      this.hub.server.forget();
      return;
    }
    if (round.error.retry) this.retry(() => void this.round());
  }

  private retry(again: () => void): void {
    const [first, longest] = BACKOFF_MS;
    const wait = Math.min(longest, first * 2 ** this.failures);
    this.failures += 1;
    const t = setTimeout(() => {
      this.timers.delete(t);
      if (!this.stopped) again();
    }, wait);
    this.timers.add(t);
  }

  private sleep(ms: number): Promise<void> {
    return new Promise((resolve) => {
      const t = setTimeout(() => {
        this.timers.delete(t);
        resolve();
      }, ms);
      this.timers.add(t);
    });
  }

  /** Follows the vault's event stream (R-3.9.7) until stopped, opening it again when it ends. */
  private async listen(): Promise<void> {
    let quiet = 0;
    while (!this.stopped) {
      try {
        const events = await this.mounted.vault.syncEvents();
        quiet = 0;
        for (;;) {
          const silence = setTimeout(() => {
            this.http.cancelStreams();
          }, SILENCE_MS);
          const event = (await events.next().finally(() => {
            clearTimeout(silence);
          })) as { kind: string } | null;
          if (event === null || this.halted()) break;
          // `head` on opening catches up what happened while it was closed; a keep-alive only says it is alive.
          if (event.kind !== "keepAlive") void this.round();
        }
      } catch {
        // Offline or refused: the rounds say how; the stream is tried again after a wait.
        quiet += 1;
      }
      if (!this.halted()) await this.sleep(Math.min(BACKOFF_MS[1], BACKOFF_MS[0] * 2 ** quiet));
    }
  }
}

/** What the core binds into the hub: opening a server vault into the browser's storage. */
export interface CoreSide {
  /** Downloads the server vault `vaultId` named `name` and opens it; its id. */
  openFromServer(vaultId: string, name: string, session: WebSession, http: SyncHttp): Promise<VaultId>;
  /**
   * Sets up a new vault named `name` as every new vault is (`created`), in the browser folder the
   * server vault `vaultId` syncs into, and opens it, not syncing yet; its id (R-3.12.12).
   */
  setUpServerVault(vaultId: string, name: string, created: NewVault): Promise<VaultId>;
}

/** The web app's sync for every open vault, shared by the core and the accounts in Settings. */
export interface WebSync {
  readonly server: WebServer;
  /** Called by the core once, with its events and its server-vault opener. */
  bind(host: SyncHost, core: CoreSide): void;
  attach(id: VaultId, mounted: Mounted): void;
  detach(id: VaultId): void;
  summary(): SyncSummary;
  localChanged(id: VaultId): void;
  /** A round of every vault now (the window got the focus). */
  roundAll(): void;
  /** `ops` through the server when they hold a claim and the vault is on a server (R-3.4.30); null when the session applies them. */
  claim(id: VaultId, ops: readonly Op[]): Promise<ApplyResult | null>;
  /** Uploads the vault as a new server vault named `name`, else as the vault is named. */
  upload(id: VaultId, name?: string): Promise<void>;
  link(id: VaultId, serverVault: string): Promise<void>;
  /** Opens the server vault: the open vault that syncs with it already, else downloaded into the browser's storage. */
  open(serverVault: string): Promise<VaultId>;
  /** New vault: set up (`created`) and named `name` in the browser folder of the new server vault `serverVault`, then syncing with it. */
  create(serverVault: string, name: string, created: NewVault): Promise<VaultId>;
  /** The open vaults that sync with this server, by the server vault each syncs with. */
  opened(): Promise<ReadonlyMap<string, VaultId>>;
  /** The server vault the open vault `id` syncs with on this server; null when it syncs with none (or with another server). A failed read of its link rejects. */
  serverVaultOf(id: VaultId): Promise<string | null>;
  disconnect(id: VaultId): Promise<void>;
  people(id: VaultId): Promise<SyncPeople>;
  /** Where each vault that syncs with this server sends its live co-editing. */
  liveTargets(): ReadonlyMap<VaultId, LiveTarget>;
  /** Hears when a vault starts or stops syncing with this server. */
  onTargets(listener: () => void): () => void;
}

class Hub implements WebSync {
  host: SyncHost = { emit: () => undefined, report: () => undefined };
  private core: CoreSide | null = null;
  private readonly runners = new Map<VaultId, Runner>();
  private readonly mounted = new Map<VaultId, Mounted>();
  private readonly known = new Map<VaultId, SyncPeople>();
  private readonly targetListeners = new Set<() => void>();

  readonly server: WebServer;
  readonly makeHttp: () => SyncHttp;
  private readonly locker: Locker;

  constructor(server: WebServer, makeHttp: () => SyncHttp, locker: Locker) {
    this.server = server;
    this.makeHttp = makeHttp;
    this.locker = locker;
    server.onChange(() => {
      // Signed in or out: every vault starts over, syncing or showing its edits waiting.
      this.known.clear();
      for (const id of [...this.mounted.keys()]) this.restart(id);
    });
  }

  bind(host: SyncHost, core: CoreSide): void {
    this.host = host;
    this.core = core;
  }

  /** Runs `f` holding the vault's Web Lock, after taking in what another tab wrote, and flushes what it wrote (R-3.12.11). */
  locked<T>(mounted: Mounted, f: () => Promise<T>): Promise<T> {
    return withSyncLock(
      mounted.lock,
      async () => {
        await mounted.client.refresh();
        try {
          return await f();
        } finally {
          await mounted.client.flush();
        }
      },
      this.locker,
    );
  }

  private restart(id: VaultId): void {
    this.runners.get(id)?.stop();
    const mounted = this.mounted.get(id);
    if (mounted === undefined) return;
    const runner = new Runner(id, mounted, this);
    this.runners.set(id, runner);
    runner.start().catch((error: unknown) => {
      this.host.report(error, "syncStart");
    });
  }

  attach(id: VaultId, mounted: Mounted): void {
    this.mounted.set(id, mounted);
    this.restart(id);
  }

  detach(id: VaultId): void {
    this.runners.get(id)?.stop();
    this.runners.delete(id);
    this.mounted.delete(id);
    this.known.delete(id);
  }

  liveTargets(): ReadonlyMap<VaultId, LiveTarget> {
    const targets = new Map<VaultId, LiveTarget>();
    for (const [id, runner] of this.runners) if (runner.target !== null) targets.set(id, runner.target);
    return targets;
  }

  onTargets(listener: () => void): () => void {
    this.targetListeners.add(listener);
    return () => {
      this.targetListeners.delete(listener);
    };
  }

  targetsChanged(): void {
    for (const listener of [...this.targetListeners]) listener();
  }

  summary(): SyncSummary {
    const vaults: VaultSyncStatus[] = [...this.runners].map(([vault, runner]) => ({ ...runner.status, vault }));
    let top: VaultSyncStatus | null = null;
    for (const v of vaults) if (top === null || urgency(v) > urgency(top)) top = v;
    if (top === null || top.state === "local") return { state: "local", vaults };
    const { vault, ...status } = top;
    return { ...status, vault, vaults };
  }

  localChanged(id: VaultId): void {
    this.runners.get(id)?.localChanged();
  }

  roundAll(): void {
    for (const runner of this.runners.values()) void runner.round();
  }

  private get(id: VaultId): Mounted {
    const mounted = this.mounted.get(id);
    if (mounted === undefined) throw new AccountsFailure("notFound", `no open vault ${id}`);
    return mounted;
  }

  private async remote(id: VaultId): Promise<Remote | null> {
    return remoteOf(await this.get(id).client.read((v) => v.syncRemote()));
  }

  async claim(id: VaultId, ops: readonly Op[]): Promise<ApplyResult | null> {
    const isClaim = (op: Op) => op.kind === "claim_task" || op.kind === "release_claim";
    const mounted = this.mounted.get(id);
    if (!ops.some(isClaim) || mounted === undefined || (await this.remote(id)) === null) return null;
    const [op] = ops;
    if (ops.length !== 1 || op === undefined) throw new CoreError("invalid", "in a vault on a sync server, a claim or release is confirmed alone: send it as the only op");
    const { me } = await this.people(id);
    try {
      const done = (await this.locked(mounted, () => mounted.vault.syncClaim(op, me))) as ApplyResult;
      this.host.emit({ kind: "vaultChanged", vault: id, paths: done.files.map((f) => f.path) });
      return done;
    } catch (raw) {
      throw toCoreError(raw);
    }
  }

  private async session(): Promise<WebSession> {
    const session = await this.server.session();
    if (session === null) throw new AccountsFailure("notSignedIn", "this browser is not signed in to its server");
    return session;
  }

  /** The first round of a link, after which the runner keeps it going; the refusal as the UI words it. */
  private async firstRound(id: VaultId, mounted: Mounted, remote: Remote, fresh: boolean, name?: string): Promise<void> {
    const session = await this.session();
    this.runners.get(id)?.stop();
    if (fresh) await mounted.client.write((v) => (name === undefined ? v.syncSetRemote(remote.server, remote.vault_id, true) : v.syncSetRemote(remote.server, remote.vault_id, true, name)));
    let refused: Round["error"];
    try {
      mounted.vault.syncStart(this.makeHttp(), remote.server, remote.vault_id, session.deviceId, session.deviceName);
      const round = await this.locked(mounted, () => mounted.vault.syncRound(true) as Promise<Round>);
      const error = round.error;
      // Linked once its first request got through (R-3.4.34); an Upload's remote is written already.
      refused = error !== null && !fresh && !error.reached ? error : null;
      if (refused === null && !fresh) await mounted.client.write((v) => v.syncSetRemote(remote.server, remote.vault_id, false));
      if (round.changed.length > 0) this.host.emit({ kind: "vaultChanged", vault: id, paths: round.changed as NotePath[] });
    } finally {
      // Whatever became of the round (the storage or the lock may fail), the runner goes on: an
      // Upload's remote is written already, and its vault must not sit unsynced until a reload.
      mounted.vault.syncStop();
      this.restart(id);
    }
    if (refused === null) return;
    if (refused.code === "filesDiffer") throw new AccountsFailure("filesDiffer", refused.message, { paths: refused.paths });
    throw failureOf(refused.code, refused.message);
  }

  async upload(id: VaultId, name?: string): Promise<void> {
    const mounted = this.get(id);
    if ((await this.remote(id)) !== null) throw new AccountsFailure("connected", "the vault already syncs with a server");
    const named = name ?? ((await mounted.client.read((v) => v.summary())) as { name: string }).name;
    const vaultId = await this.server.createVault(named);
    // The remote is written first: the new server vault never stays behind unlinked (as the desktop's Upload).
    // A name typed names the vault too, at once (R-3.4.34; the product owner, 2026-12-26).
    await this.firstRound(id, mounted, { server: this.server.origin, vault_id: vaultId }, true, name);
  }

  async link(id: VaultId, serverVault: string): Promise<void> {
    const mounted = this.get(id);
    if ((await this.remote(id)) !== null) throw new AccountsFailure("connected", "the vault already syncs with a server");
    await this.firstRound(id, mounted, { server: this.server.origin, vault_id: serverVault }, false);
  }

  async serverVaultOf(id: VaultId): Promise<string | null> {
    // The vault's own link: two open vaults may sync with one server vault, where `opened`
    // names only the first (app-ui-core#1).
    const remote = await this.remote(id);
    return remote !== null && sameOrigin(remote.server, this.server.origin) ? remote.vault_id : null;
  }

  async opened(): Promise<ReadonlyMap<string, VaultId>> {
    const found = new Map<string, VaultId>();
    for (const id of this.mounted.keys()) {
      const remote = await this.remote(id).catch(() => null);
      if (remote !== null && sameOrigin(remote.server, this.server.origin) && !found.has(remote.vault_id)) found.set(remote.vault_id, id);
    }
    return found;
  }

  async open(serverVault: string): Promise<VaultId> {
    if (this.core === null) throw new AccountsFailure("internal", "the core is not bound");
    // Open in this browser already (its own folder, or the browser vault linked to it): that
    // one, never a second copy of the same server vault (the product owner, 2026-12-26).
    const already = (await this.opened()).get(serverVault);
    if (already !== undefined) return already;
    const session = await this.session();
    const listed = (await this.server.vaults()).find((v) => v.id === serverVault);
    if (listed === undefined) throw new AccountsFailure("accessLost", "the account has no such vault on the server");
    try {
      return await this.core.openFromServer(serverVault, listed.name, session, this.makeHttp());
    } catch (raw) {
      const code = typeof raw === "object" && raw !== null ? (raw as { sync?: unknown }).sync : undefined;
      const said = (raw as { message?: unknown }).message;
      throw typeof code === "string" ? failureOf(code, typeof said === "string" ? said : code) : raw;
    }
  }

  async create(serverVault: string, name: string, created: NewVault): Promise<VaultId> {
    if (this.core === null) throw new AccountsFailure("internal", "the core is not bound");
    const id = await this.core.setUpServerVault(serverVault, name, created);
    // As an Upload: the remote first, so the new server vault never stays behind unlinked, then
    // its first round pushes the files the vault was set up with.
    await this.firstRound(id, this.get(id), { server: this.server.origin, vault_id: serverVault }, true);
    return id;
  }

  async disconnect(id: VaultId): Promise<void> {
    const mounted = this.get(id);
    if ((await this.remote(id)) === null) throw new AccountsFailure("notConnected", "the vault syncs with no server");
    this.runners.get(id)?.stop();
    // Under the vault's lock, after any round in flight: one that ended later would save its
    // sync state again after the disconnect removed it.
    try {
      await this.locked(mounted, () => mounted.client.write((v) => v.syncDisconnect()));
    } finally {
      this.restart(id);
    }
  }

  async people(id: VaultId): Promise<SyncPeople> {
    const remote = await this.remote(id);
    if (remote === null) return NO_SYNC_PEOPLE;
    try {
      const session = await this.server.session();
      if (session === null) return this.known.get(id) ?? NO_SYNC_PEOPLE;
      const [members, devices] = await Promise.all([this.server.members(remote.vault_id), this.server.devices()]);
      const names: Record<string, string> = {};
      let me: string | null = null;
      for (const m of members) {
        names[`user:${m.userId}`] = m.handle;
        if (m.userId === session.userId) me = m.handle;
      }
      for (const d of devices) names[`device:${d.id}`] = d.name;
      const people = { me, names };
      this.known.set(id, people);
      return people;
    } catch {
      // Out of reach: the names last heard, never a refusal (as the desktop's).
      return this.known.get(id) ?? NO_SYNC_PEOPLE;
    }
  }
}

/** A failed round's code as the accounts UI words it. */
function failureOf(code: string, message: string): AccountsFailure {
  switch (code) {
    case "signedOut":
      return new AccountsFailure("signedOut", message);
    case "accessLost":
      return new AccountsFailure("accessLost", message);
    case "offline":
      return new AccountsFailure("unavailable", message);
    case "readOnly":
      return new AccountsFailure("refused", message);
    case "quota":
      // Past a quota of the account that owns the vault (R-3.8.21): said as that limit, as the
      // desktop shell's refusal (R-3.6.169), never as read-only or access lost.
      return new AccountsFailure("refused", message, { field: "quota", serverCode: "quota_exceeded" });
    default:
      return new AccountsFailure("internal", message);
  }
}

/** The web app's sync with `server`; `http` makes each vault's port to it, `locker` its tabs' lock. */
export function createWebSync(server: WebServer, http: () => SyncHttp = () => fetchHttp(), locker: Locker = defaultLocker()): WebSync {
  return new Hub(server, http, locker);
}
