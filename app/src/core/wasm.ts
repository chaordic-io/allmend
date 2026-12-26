// SPDX-License-Identifier: AGPL-3.0-or-later
// The CoreApi for the web build: vault-core compiled to WASM (crates/vault-wasm, SPEC 3.12),
// driven through its `VaultClient`, with the vault in a folder the user picked (Chromium-based
// browsers) or in the browser's own storage (OPFS). The WASM module (several MB) loads only when a
// vault opens. The UI never parses markdown; every call is the core's (E12).
// The client and its write-ahead log are small and in the main bundle anyway (conflictsOf is used
// up front); only the WASM glue and binary are loaded lazily.
import { conflictsOf, VaultClient, type WebVaultLike as ClientVault } from "@vault-wasm/js/src/client";
import { folderIdOf, openOpfs, VAULT_DIR, type VaultStorage } from "@vault-wasm/js/src/storage";
import { IdbWal } from "@vault-wasm/js/src/wal";
import type { CoreApi } from "./api";
import { idbPdfCache } from "@vault-wasm/js/src/pdfCache";
import { browserPdfWorker, PDF_LIMITS, pdfPass, type HashMemo, type PdfCache, type PdfEntry, type PdfLimits, type PdfWorker } from "./pdfScan";
import { CoreError, toCoreError } from "./errors";
import type { CoreEvent, NewVault, NotePath, PdfSkipReason, VaultId, VaultScope, VaultSummary } from "./types";
import { BROWSER_VAULT, downloadUnfinished, markDownload, peekFolder, rememberServerVault, rememberVault, rememberedServerVaults, rememberedVault, serverVaultKey, serverVaultOf, takeFolder } from "./webStorage";
import type { SyncHttp } from "@vault-wasm/js/src/http";
import type { SyncVaultLike, WebSync } from "./webSync";
import type { WebSession } from "./webServer";

/** The file a vault's folder has (R-3.3.3): a picked folder without it is a plain folder (R-3.6.149). */
const VAULT_CONFIG = `${VAULT_DIR}/config.toml`;
/** A vault's remote (R-3.3.62): the file a download from the server writes last (vault-wasm `download`). */
const VAULT_REMOTE = `${VAULT_DIR}/local/remote.json`;

/** How often the web client takes in changes made outside this tab (R-3.12.2). */
export const REFRESH_MS = 3000;

/** What the web core needs from vault-wasm; the real module is imported lazily. */
export interface WasmModule {
  openVault(id: string, storage: unknown, options: unknown): Promise<WebVaultLike>;
  openOpfs(id: string): Promise<unknown>;
  /**
   * Downloads the server vault `vaultId` (named `name`) into `storage`, which holds nothing yet,
   * and opens it as `id` with its sync started (R-3.12.12; vault-wasm `openFromServer`).
   */
  openFromServer?(id: string, storage: unknown, http: SyncHttp, server: string, vaultId: string, name: string, device: string, label: string): Promise<WebVaultLike>;
  /** The id a picked folder is known by on this device, kept in the folder (R-3.12.6). */
  folderId(storage: unknown): Promise<string>;
  /** A `VaultClient` whose write-ahead copy lives in IndexedDB under `walId` (R-3.12.6). */
  createClient(vault: WebVaultLike, walId: string): ClientLike;
  /** The core's rules for combining open vaults (vault_core::session::merge, as on desktop). */
  merge: CoreMerge;
  /** vault-wasm's `parseNote` (R-3.6.49): needs no vault. */
  parseNote(path: string, text: string): unknown;
  /** vault-wasm's `procedureCheck` (R-3.10.52): needs no vault. */
  procedureCheck(path: string, text: string): unknown;
  /** vault-wasm's `editProcedure` (R-3.10.53): needs no vault. */
  editProcedure(text: string, line: number, op: unknown): unknown;
  /** vault-wasm's `editTable` (R-3.1.69): needs no vault. */
  editTable(text: string, tableLine: number, op: unknown): unknown;
  /** vault-wasm's `newTable` (R-3.1.69): needs no vault. */
  newTable(columns: number, rows: number): string;
  /** vault-wasm's `captureDateOrder` (R-3.7.12): needs no vault. */
  captureDateOrder(locale: string): unknown;
  /** vault-wasm's `contextText` (R-3.6.85): needs no vault. */
  contextText(text: string): unknown;
  /** Reading PDFs (R-3.2.48); absent, PDFs are not read in this build. */
  readonly pdf?: PdfSupport;
}

/** What the web build reads PDFs with (R-3.2.48): the core's entry rules, a worker, a cache. */
export interface PdfSupport {
  contentHash(bytes: Uint8Array): string;
  entryNew(): PdfEntry;
  entryApply(entry: PdfEntry, line: string): PdfEntry;
  entrySkip(entry: PdfEntry, reason: PdfSkipReason, opened: boolean): PdfEntry;
  /** Whether a cached entry is of this extractor and cache version. */
  entryCurrent(entry: unknown): boolean;
  worker(): PdfWorker;
  /** The cache of a vault, by what identifies its storage across visits. */
  cache(walId: string): PdfCache;
  readonly limits?: PdfLimits;
  /** How long an idle scan waits before it looks again unwoken (ms). */
  readonly idleMs?: number;
}

/** vault-wasm's `mergeTaskResults`, `mergeAssignees`, `mergeHistory` and `mergeSearchResults`. */
export interface CoreMerge {
  /** Each open vault's answer as JSON text (`queryTasksText`) with its id, in the order the vaults were opened. */
  taskResults(vaults: readonly VaultId[], texts: readonly string[]): unknown;
  assignees(lists: readonly (readonly string[])[]): string[];
  history(lists: readonly (readonly unknown[])[], limit: number | undefined): unknown[];
  /** Each open vault's ranked search answer, merged by score and cut to `limit` (null: 20). */
  searchResults(results: readonly unknown[], limit: number | null): unknown;
}

/** The WebVault methods the adapter calls (crates/vault-wasm/pkg/vault_wasm.d.ts). */
export interface WebVaultLike extends SyncVaultLike {
  /** The open conflicts (R-3.6.24). */
  conflicts(): unknown;
  summary(): unknown;
  /** `status`: the list's status toggle (R-3.6.45), or null for the query's own. */
  queryTasks(query: unknown, status: string | null, assign: unknown): unknown;
  /** `queryTasks`'s answer as JSON text, for the merge across vaults. */
  queryTasksText(query: unknown, status: string | null, assign: unknown): string;
  getTask(task: unknown): unknown;
  getTaskContext(task: unknown, options: unknown): unknown;
  listProjects(): unknown;
  /** `limit`: the first that many, in path order. */
  listNotes(limit?: number | null): unknown;
  listViews(): unknown;
  listAssignees(): unknown;
  listAgents(): unknown;
  agentActivity(): unknown;
  agentReads(filter: unknown): unknown;
  setAgent(name: string, change: unknown): unknown;
  people(): unknown;
  peopleFile(): unknown;
  defaultPersonHandle(name: string): unknown;
  addPerson(name: string, handle: string | null): unknown;
  setPerson(handle: string, name: string): unknown;
  removePerson(handle: string): unknown;
  setAsideMembersFile(): unknown;
  registerAgent(name: string, label: string | null): unknown;
  readNote(note: string): unknown;
  backlinks(note: string): unknown;
  graph(request: unknown): unknown;
  noteHealth(request: unknown): unknown;
  stats(request: unknown): unknown;
  resolveLink(from: string, link: unknown): unknown;
  linkFor(from: string, to: unknown, text: string | null, inTableCell: boolean): unknown;
  linkStates(from: string, links: unknown): unknown;
  linkPreview(from: string, link: unknown): unknown;
  embed(from: string, link: unknown): unknown;
  bookmarks(): unknown;
  templates(): unknown;
  procedures(): unknown;
  offeredProcedures(project: string | null): unknown;
  previewRun(request: unknown): unknown;
  templateText(template: string, into: string | null): unknown;
  addAttachment(note: string, fileName: string, bytes: Uint8Array): unknown;
  attachToTask(task: unknown, fileName: string, bytes: Uint8Array): unknown;
  addFile(folder: string, fileName: string, bytes: Uint8Array): unknown;
  readFile(path: string): unknown;
  listAttachments(note: string | null): unknown;
  fileInfo(path: string): unknown;
  suggest(text: string, kinds: unknown, from: string | null, limit?: number): unknown;
  search(request: unknown): unknown;
  searchIndexStatus(locale: string | null): unknown;
  readPdfsAgain(): unknown;
  pdfPlan(): unknown;
  pdfRecord(hashed: unknown, retry: boolean): unknown;
  pdfTakeIn(hash: string, entry: unknown): unknown;
  setPdfScanning(scanning: boolean): unknown;
  history(filter: unknown): unknown;
  historyUnreviewedCount(): number;
  noteVersions(note: string, limit: number | null): unknown;
  readVersion(note: string, change: string): unknown;
  restoreVersion(note: string, change: string, expected: string | null): unknown;
  deletedNotes(since: string | null): unknown;
  undoSince(request: unknown, dryRun: boolean): unknown;
  undoChanges(changes: unknown, dryRun: boolean): unknown;
  /** `dateOrder`: `"dmy"`, `"mdy"`, `"ymd"` or null for the locale's order (R-3.7.12). */
  capturePreview(text: string, ignored: unknown, locale: string, dateOrder?: string | null): unknown;
  titleProject(task: unknown, title: string): unknown;
  applyOps(ops: unknown): unknown;
  undo(change: string): unknown;
  restore(change: string): unknown;
  capture(request: unknown): unknown;
  listFolders(root: string | null): unknown;
  flush(): Promise<unknown>;
  refresh(): Promise<unknown>;
  hasPending(): boolean;
  walEntries(): unknown;
  replay(intents: unknown): unknown;
}

/** vault-wasm/js `VaultClient`, as used here. */
export interface ClientLike {
  read<T>(f: (v: WebVaultLike) => T): Promise<T>;
  write<T>(f: (v: WebVaultLike) => T): Promise<{ result: T; conflicts: readonly string[] }>;
  /** `foldersChanged`: empty folders were made or removed outside the tab (R-3.10.15). */
  refresh(): Promise<{ changed: string[]; foldersChanged: boolean }>;
  /** Writes what is pending now: what a sync round wrote beside the queue (R-3.12.11). */
  flush(): Promise<{ conflicts: string[] }>;
  /** Replays a flush that didn't complete: the notes replayed, with any conflicts. */
  recover(): Promise<unknown>;
}

async function loadModule(): Promise<WasmModule> {
  const glue = await import("@vault-wasm/pkg/vault_wasm.js");
  await glue.default();
  return {
    openVault: (id, store, options) => glue.openVault(id, store as never, options) as Promise<WebVaultLike>,
    openOpfs: (id) => openOpfs(id),
    openFromServer: (id, store, http, server, vaultId, name, device, label) => glue.openFromServer(id, store as never, http, server, vaultId, name, device, label) as Promise<WebVaultLike>,
    folderId: (storage) => folderIdOf(storage as VaultStorage),
    createClient: (vault, id) => new VaultClient(vault as unknown as ClientVault, new IdbWal(id)) as unknown as ClientLike,
    merge: {
      taskResults: (vaults, texts) => glue.mergeTaskResults([...vaults], [...texts]) as unknown,
      assignees: (lists) => glue.mergeAssignees(lists) as string[],
      history: (lists, limit) => glue.mergeHistory(lists, limit) as unknown[],
      searchResults: (results, limit) => glue.mergeSearchResults(results, limit) as unknown,
    },
    parseNote: (path, text) => glue.parseNote(path, text) as unknown,
    procedureCheck: (path, text) => glue.procedureCheck(path, text) as unknown,
    editProcedure: (text, line, op) => glue.editProcedure(text, line, op) as unknown,
    editTable: (text, tableLine, op) => glue.editTable(text, tableLine, op) as unknown,
    newTable: (columns, rows) => glue.newTable(columns, rows),
    captureDateOrder: (locale) => glue.captureDateOrder(locale) as unknown,
    contextText: (text) => glue.contextText(text) as unknown,
    pdf: {
      contentHash: (bytes) => glue.contentHash(bytes),
      entryNew: () => glue.pdfEntryNew() as PdfEntry,
      entryApply: (entry, line) => glue.pdfEntryApply(entry, line) as PdfEntry,
      entrySkip: (entry, reason, opened) => glue.pdfEntrySkip(entry, reason, opened) as PdfEntry,
      entryCurrent: (entry) => glue.pdfEntryCurrent(entry),
      worker: browserPdfWorker,
      cache: (walId) => idbPdfCache(walId),
    },
  };
}

interface Open {
  readonly summary: VaultSummary;
  readonly client: ClientLike;
  /** The write-ahead copy's key: what identifies the storage across picks and visits. */
  readonly walId: string;
  /** The PDF scan (R-3.2.48): stopped when the vault closes, woken when files change. */
  readonly pdfs?: { stopped: boolean; wake: () => void; cancel: () => void; cache: PdfCache; memo: HashMemo };
}

/** A new vault's timezone: UTC, as `allmend init` writes it; what the app shows follows the device's zone (R-3.6.32). */
const NEW_VAULT_TIMEZONE = "UTC";

/** The device's time zone, as the browser has it now. */
const deviceZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;

/** What the web core is told besides how to load vault-wasm. */
export interface WasmCoreOptions {
  /** Gets every failure no caller sees (a refresh on the timer or on focus), so an internal one reaches the platform's error report (R-3.6.35). */
  readonly report?: (error: unknown, operation: string) => void;
  /** The device's time zone now (R-3.6.32). */
  readonly zone?: () => string;
  /** The sync with the server that serves the app (R-3.12.8); none: every vault stays in the browser. */
  readonly sync?: WebSync;
}

/** The browser-storage folder a server vault is downloaded into. */
const opfsOf = (vaultId: string) => `server-${vaultId}`;

export function createWasmCore(load: () => Promise<WasmModule> = loadModule, { report = () => undefined, zone: currentZone = deviceZone, sync }: WasmCoreOptions = {}): CoreApi {
  const open = new Map<string, Open>();
  const listeners = new Set<(event: CoreEvent) => void>();
  let module: Promise<WasmModule> | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;

  const wasm = () => (module ??= load());
  const emit = (event: CoreEvent) => {
    for (const listener of listeners) listener(event);
  };
  const get = (vault: VaultId): Open => {
    const found = open.get(vault);
    if (found === undefined) throw new CoreError("notFound", `no open vault ${vault}`);
    return found;
  };
  const scoped = (scope: VaultScope): Open[] => (scope.kind === "all" ? [...open.values()] : [get(scope.vault)]);
  const call = async <T>(f: () => Promise<T>): Promise<T> => {
    try {
      return await f();
    } catch (raw: unknown) {
      throw toCoreError(raw);
    }
  };
  const read = <T>(vault: Open, f: (v: WebVaultLike) => unknown) => vault.client.read((v) => f(v) as T);
  const changed = (vault: Open, paths: readonly string[]) => {
    if (paths.length > 0) emit({ kind: "vaultChanged", vault: vault.summary.id, paths: paths as NotePath[] });
    // A PDF added, changed or removed: the scan hashes it again and looks again (R-3.2.48).
    const pdfs = paths.filter((p) => p.toLowerCase().endsWith(".pdf"));
    if (pdfs.length > 0 && vault.pdfs !== undefined) {
      for (const p of pdfs) vault.pdfs.memo.delete(p);
      vault.pdfs.wake();
    }
  };
  const write = async <T>(vault: Open, f: (v: WebVaultLike) => unknown): Promise<T> => {
    try {
      const { result, conflicts } = await vault.client.write((v) => f(v) as T);
      changed(vault, conflicts);
      // A local edit: the vault's next round follows it (R-3.4.26).
      sync?.localChanged(vault.summary.id);
      return result;
    } catch (error) {
      // A failed write (or its flush) can still have found notes changed outside the tab.
      changed(vault, conflictsOf(error));
      throw error;
    }
  };
  const each = <T>(scope: VaultScope, f: (v: WebVaultLike) => unknown) => Promise.all(scoped(scope).map((vault) => read<T>(vault, f)));
  const all = async <T>(scope: VaultScope, f: (v: WebVaultLike) => unknown) => (await each<readonly T[]>(scope, f)).flat();

  // Changes made in another tab, or to the folder by another program, come in on a timer and
  // when the window gets focus (R-3.12.2).
  // Each vault on its own: one whose refresh fails (a folder whose permission lapsed) never
  // keeps the others from taking in their changes. Every vault's failure goes to the report, so
  // an internal one is not hidden behind an expected one of another vault (R-3.6.35).
  // One refresh at a time: the client runs calls one after another, so a tick or focus that came
  // while one is running would queue another refresh ahead of the user's writes. It joins the
  // running one instead, and reports nothing of it twice.
  let refreshing: Promise<void> | null = null;
  const refreshAll = (): void => {
    refreshing ??= refreshEach()
      .then((failures) => {
        for (const failure of failures) report(failure, "refresh");
      })
      .finally(() => {
        refreshing = null;
      });
  };
  const refreshEach = async (): Promise<unknown[]> => {
    const outcomes = await Promise.allSettled(
      [...open.values()].map(async (vault) => {
        try {
          const outside = await vault.client.refresh();
          changed(vault, outside.changed);
          // Another program's edit in a picked folder, or another tab's: counted while signed
          // out, pushed by a round after the debounce, as the desktop's watcher does (R-3.12.1).
          if (outside.changed.length > 0) sync?.localChanged(vault.summary.id);
          // Folders made or removed in another tab change no note, but the notes tree lists them
          // (R-3.10.15): a change with no paths has every view re-list.
          if (outside.foldersChanged && outside.changed.length === 0) emit({ kind: "vaultChanged", vault: vault.summary.id, paths: [] });
        } catch (error) {
          changed(vault, conflictsOf(error));
          throw error;
        }
      }),
    );
    return outcomes.flatMap((o) => (o.status === "rejected" ? [o.reason as unknown] : []));
  };
  // The device's zone is checked with every refresh: today and overdue are the core's, in the
  // browser's zone at the time of asking, so a change means the lists are loaded again (R-3.6.32).
  let zone = currentZone();
  const checkZone = () => {
    const now = currentZone();
    if (now === zone) return;
    zone = now;
    emit({ kind: "timeZoneChanged" });
  };
  const tick = () => {
    checkZone();
    refreshAll();
  };
  const startRefresh = () => {
    if (timer !== null) return;
    timer = setInterval(tick, REFRESH_MS);
    window.addEventListener("focus", tick);
    // The window got the focus: every vault on the server syncs now (R-3.4.26).
    window.addEventListener("focus", () => sync?.roundAll());
  };

  // The vault's PDFs, read in a worker after the notes (R-3.2.48): passes until nothing is left
  // to read, then a look again on a timer or when files changed. Failures go to the report.
  const startPdfScan = (pdf: PdfSupport, client: ClientLike, walId: string): NonNullable<Open["pdfs"]> => {
    const vault = (f: (v: WebVaultLike) => unknown) => client.read((v) => f(v));
    const cache = pdf.cache(walId);
    let wakeUp: (() => void) | null = null;
    // Raised when what a running pass reads is no longer wanted: that pass ends and keeps nothing.
    let generation = 0;
    const state = {
      stopped: false,
      cache,
      memo: new Map() as HashMemo,
      wake: () => {
        wakeUp?.();
      },
      cancel: () => {
        generation += 1;
        wakeUp?.();
      },
    };
    const scanVault = {
      plan: () => vault((v) => v.pdfPlan()) as Promise<{ items: { path: string; len: number }[] }>,
      readFile: (path: string) => vault((v) => v.readFile(path)) as Promise<Uint8Array>,
      hash: (bytes: Uint8Array) => Promise.resolve(pdf.contentHash(bytes)),
      record: (hashed: readonly { path: string; hash: string; len: number }[]) => vault((v) => v.pdfRecord(hashed, false)) as Promise<{ path: string; hash: string }[]>,
      takeIn: async (hash: string, entry: PdfEntry) => {
        await vault((v) => v.pdfTakeIn(hash, entry));
      },
      setScanning: async (scanning: boolean) => {
        await vault((v) => v.setPdfScanning(scanning));
      },
      entryNew: () => Promise.resolve(pdf.entryNew()),
      apply: (entry: PdfEntry, line: string) => Promise.resolve(pdf.entryApply(entry, line)),
      skip: (entry: PdfEntry, reason: PdfSkipReason, opened: boolean) => Promise.resolve(pdf.entrySkip(entry, reason, opened)),
      current: (entry: unknown) => Promise.resolve(pdf.entryCurrent(entry)),
    };
    const loop = async () => {
      // A failure is reported once, not on every pass while it lasts (E9); a pass that works
      // again lets the next one be reported.
      let failing = false;
      while (!state.stopped) {
        let outcome: "idle" | "worked" | "stopped" = "idle";
        try {
          const pass = generation;
          outcome = await pdfPass(
            scanVault,
            cache,
            () => pdf.worker(),
            pdf.limits ?? PDF_LIMITS,
            () => state.stopped,
            state.memo,
            () => generation !== pass,
          );
          failing = false;
        } catch (error) {
          if (!failing) report(error, "pdfScan");
          failing = true;
        }
        if (outcome === "stopped") return;
        if (outcome === "idle") {
          await new Promise<void>((resolve) => {
            const timer = setTimeout(resolve, pdf.idleMs ?? 30_000);
            wakeUp = () => {
              clearTimeout(timer);
              resolve();
            };
          });
          wakeUp = null;
        }
      }
    };
    void loop();
    return state;
  };

  // `name`: what a server vault's folder set up as a new vault is named (its New vault's, R-3.12.12).
  const openStorage = async (key: string, created?: NewVault, name = "Vault"): Promise<VaultSummary> => {
    const m = await wasm();
    const server = serverVaultOf(key);
    const folder = key === BROWSER_VAULT ? { name: "Vault", storage: await m.openOpfs(BROWSER_VAULT) } : server !== null ? { name, storage: await m.openOpfs(opfsOf(server)) } : takeFolder(key);
    if (folder === undefined) throw new CoreError("notFound", `no picked folder ${key}`);
    // The write-ahead copy is keyed by what identifies the storage across visits: the browser
    // vault's fixed id, or the id kept in a picked folder, never the page's key for it, which
    // another folder can get on the next visit (R-3.12.6, E13).
    const walId = key === BROWSER_VAULT || server !== null ? key : `folder:${await m.folderId(folder.storage)}`;
    // The same folder picked again is the vault already open: a second session over the same
    // files would list every task twice and share one write-ahead copy (E13).
    const already = [...open.values()].find((o) => o.walId === walId);
    if (already !== undefined) return already.summary;
    const vault = await m.openVault(key, folder.storage, { init: { name: folder.name, timezone: NEW_VAULT_TIMEZONE, ...(created === undefined ? {} : { statuses: created.statuses, locale: created.locale, starters: created.starters }) } });
    return mount(m, key, walId, vault);
  };

  /** A vault opened in the module: its client, its PDF scan and its sync. */
  const mount = async (m: WasmModule, key: string, walId: string, vault: WebVaultLike): Promise<VaultSummary> => {
    const summary = vault.summary() as VaultSummary;
    const client = m.createClient(vault, walId);
    // A write the last visit didn't finish is replayed first; its notes count as changed.
    const replayed = (await client.recover()) as readonly { path: string; conflicts: readonly unknown[] }[];
    const pdfs = m.pdf === undefined ? undefined : startPdfScan(m.pdf, client, walId);
    open.set(summary.id, { summary, client, walId, ...(pdfs === undefined ? {} : { pdfs }) });
    if (replayed.length > 0) emit({ kind: "vaultChanged", vault: summary.id, paths: replayed.map((r) => r.path as NotePath) });
    rememberVault(key);
    const server = serverVaultOf(key);
    if (server !== null) rememberServerVault(server, true);
    startRefresh();
    sync?.attach(summary.id, { vault, lock: walId, client: syncClient(get(summary.id)) });
    return summary;
  };

  /** The client as the sync uses it: what it takes in and writes reaches the views as every write's does. */
  const syncClient = (vault: Open) => ({
    read: <T>(f: (v: SyncVaultLike) => T) => vault.client.read(f),
    write: async <T>(f: (v: SyncVaultLike) => T) => {
      const written = await vault.client.write(f);
      changed(vault, written.conflicts);
      return written;
    },
    refresh: async () => {
      const outside = await vault.client.refresh();
      changed(vault, outside.changed);
      return outside;
    },
    flush: async () => {
      const flushed = await vault.client.flush();
      changed(vault, flushed.conflicts);
      return flushed;
    },
  });

  // A server vault is downloaded into the browser's own storage, a folder of its own per server
  // vault, and opened from there on every visit (R-3.12.12).
  const openServerVault = async (vaultId: string, name: string, session: WebSession, http: SyncHttp): Promise<VaultId> => {
    const m = await wasm();
    const key = serverVaultKey(vaultId);
    const already = open.get(key);
    if (already !== undefined) return already.summary.id;
    const storage = await m.openOpfs(opfsOf(vaultId));
    const files = storage as VaultStorage;
    // Downloaded before, on this browser: opened as it is, and its sync catches up. Its remote is
    // the download's last write, so a mark a download left (one whose opening failed after it)
    // goes: a later disconnect must never read it as a download to clear and fetch again.
    if ((await files.read(VAULT_REMOTE)) !== null) {
      markDownload(vaultId, false);
      return (await openStorage(key)).id;
    }
    // A download marked as started and never finished (a full storage, a closed tab) left only
    // what it fetched from the server: that is fetched again whole. A folder with a config and no
    // remote that no download left is a vault disconnected here (R-3.12.12): its notes may exist
    // nowhere else, so it opens as it is and is never cleared (E13).
    const unfinished = downloadUnfinished(vaultId);
    if (!unfinished && (await files.read(VAULT_CONFIG)) !== null) return (await openStorage(key)).id;
    if (m.openFromServer === undefined || sync === undefined) throw new CoreError("unavailable", "this build has no sync");
    if (unfinished) for (const file of await files.list()) await files.remove(file.path);
    markDownload(vaultId, true);
    const vault = await m.openFromServer(key, storage, http, sync.server.origin, vaultId, name, session.deviceId, session.deviceName);
    // Finished once its remote is written, whether or not opening it then works.
    markDownload(vaultId, false);
    return (await mount(m, key, key, vault)).id;
  };
  // A New vault on the web (R-3.12.12): set up as every new vault is, in the folder its server
  // vault syncs into, so it opens again on the next visit as every server vault does.
  const setUpServerVault = async (vaultId: string, name: string, created: NewVault): Promise<VaultId> => (await openStorage(serverVaultKey(vaultId), created, name)).id;
  sync?.bind({ emit, report }, { openFromServer: openServerVault, setUpServerVault });

  return {
    listVaults: () =>
      call(async () => {
        // The browser-storage vault opens by itself once it has been used.
        if (open.size === 0 && rememberedVault() === BROWSER_VAULT) await openStorage(BROWSER_VAULT);
        // And the server vaults downloaded here before (R-3.12.12), each on its own.
        if (sync !== undefined) await Promise.all(rememberedServerVaults().filter((id) => !open.has(serverVaultKey(id))).map((id) => openStorage(serverVaultKey(id)).catch((error: unknown) => {
          report(error, "openServerVault");
        })));
        // Read again, not the summary of the open: Settings follows a config another device
        // or tab changed (`history_days`, R-3.6.116).
        return Promise.all([...open.values()].map((v) => read<VaultSummary>(v, (w) => w.summary())));
      }),
    openVault: (folder, created) => call(() => openStorage(folder, created)),
    closeVault: (vault) =>
      call(() => {
        const closing = get(vault);
        if (closing.pdfs !== undefined) {
          closing.pdfs.stopped = true;
          closing.pdfs.wake();
        }
        open.delete(vault);
        sync?.detach(vault);
        // Only closing the browser vault forgets it; closing a folder leaves it to reopen on the
        // next visit (R-3.6.29). A server vault closed stays in the browser and opens from it again.
        if (vault === BROWSER_VAULT) rememberVault(null);
        const server = serverVaultOf(vault);
        if (server !== null) rememberServerVault(server, false);
        return Promise.resolve();
      }),
    // The web remembers no folder that can be out of reach (R-3.6.29): none is unavailable.
    listUnavailableVaults: () => Promise.resolve([]),
    retryVault: (folder) => Promise.reject(new CoreError("notFound", `${folder} is not a remembered folder`)),
    forgetVault: (folder) => Promise.reject(new CoreError("notFound", `${folder} is not a remembered folder`)),
    // A picked folder is a vault when its `.allmend/config.toml` is there; the browser's own
    // storage is the one the user chose to keep a vault in, never a folder of theirs (R-3.6.149).
    folderKind: (folder) =>
      call(async () => {
        if (folder === BROWSER_VAULT) return "vault" as const;
        const picked = peekFolder(folder);
        if (picked === undefined) throw new CoreError("notFound", `no picked folder ${folder}`);
        const config = await (picked.storage as VaultStorage).read(VAULT_CONFIG);
        return config === null ? ("new" as const) : ("vault" as const);
      }),
    // The web remembers no closed folder: its picker can't open one again without asking (R-3.6.29).
    listRecentVaults: () => Promise.resolve([]),
    openRecentVault: (folder) => Promise.reject(new CoreError("notFound", `${folder} is not a recent vault`)),
    clearRecentVaults: () => Promise.resolve(),
    queryTasks: (scope, query, status, assign) =>
      call(async () => {
        const vaults = scoped(scope);
        const ids = vaults.map((vault) => vault.summary.id);
        // One vault's list that answered is the merge's answer as it is (its rows already in its
        // order, each with its group): it is not handed back into WebAssembly and out again,
        // which for a list of thousands of rows took tens of milliseconds (R-3.6.154).
        const [only] = vaults;
        if (vaults.length === 1 && only !== undefined) {
          const result = await read<unknown>(only, (w) => w.queryTasks(query, status ?? null, assign ?? null));
          if ((result as { ok?: boolean }).ok === true) return result as never;
          return (await wasm()).merge.taskResults(ids, [JSON.stringify(result)]) as never;
        }
        // Several: each vault's answer goes into the merge as JSON text, never as objects in
        // between; with each vault's id, so a vault whose query fails is named beside the others'
        // tasks (R-3.6.31). Five vaults of ~500 rows read back as objects took ~65 ms (R-3.6.154).
        const texts = await Promise.all(vaults.map((vault) => read<string>(vault, (w) => w.queryTasksText(query, status ?? null, assign ?? null))));
        return (await wasm()).merge.taskResults(ids, texts) as never;
      }),
    getTask: (task) => call(() => read(get(task.vault), (v) => v.getTask(task))),
    getTaskContext: (task, options) => call(() => read(get(task.vault), (v) => v.getTaskContext(task, options))),
    listProjects: (scope) => call(() => all(scope, (v) => v.listProjects())),
    listNotes: (scope, limit) =>
      call(async () => {
        const notes = await all<unknown>(scope, (v) => v.listNotes(limit ?? null));
        return (limit === undefined ? notes : notes.slice(0, limit)) as never;
      }),
    listViews: (scope) => call(() => all(scope, (v) => v.listViews())),
    listAssignees: (scope) => call(async () => (await wasm()).merge.assignees(await each<readonly string[]>(scope, (v) => v.listAssignees()))),
    listAgents: (scope) => call(() => all(scope, (v) => v.listAgents())),
    setAgent: (vault, name, change) =>
      call(async () => {
        await write(get(vault), (v) => v.setAgent(name, change));
      }),
    people: (scope) => call(() => all(scope, (v) => v.people())),
    peopleFile: (vault) => call(() => read(get(vault), (v) => v.peopleFile())),
    defaultPersonHandle: (vault, name) => call(() => read(get(vault), (v) => v.defaultPersonHandle(name))),
    addPerson: (vault, name, handle) => call(() => write(get(vault), (v) => v.addPerson(name, handle ?? null))),
    setPerson: (vault, handle, name) =>
      call(async () => {
        await write(get(vault), (v) => v.setPerson(handle, name));
      }),
    removePerson: (vault, handle) =>
      call(async () => {
        await write(get(vault), (v) => v.removePerson(handle));
      }),
    setAsideMembersFile: (vault) => call(() => write(get(vault), (v) => v.setAsideMembersFile())),
    registerAgent: (vault, name, label) => call(() => write(get(vault), (v) => v.registerAgent(name, label ?? null))),
    agentActivity: (scope) => call(() => all(scope, (v) => v.agentActivity())),
    agentReads: (scope, filter) => call(() => all(scope, (v) => v.agentReads(filter))),
    // The web runs no `allmend mcp`, so it keeps no read log (R-3.3.97): always off, nothing to forget.
    readsEnabled: () => Promise.resolve(false),
    setReadsEnabled: () => Promise.resolve(),
    forgetReads: () => Promise.resolve(0),
    readNote: (vault, path) => call(() => read(get(vault), (v) => v.readNote(path))),
    parseNote: (path, text) => call(async () => (await wasm()).parseNote(path, text) as never),
    procedureCheck: (path, text) => call(async () => (await wasm()).procedureCheck(path, text) as never),
    editProcedure: (text, line, op) => call(async () => (await wasm()).editProcedure(text, line, op) as never),
    editTable: (text, tableLine, op) => call(async () => (await wasm()).editTable(text, tableLine, op) as never),
    newTable: (columns, rows) => call(async () => (await wasm()).newTable(columns, rows)),
    backlinks: (vault, path) => call(() => read(get(vault), (v) => v.backlinks(path))),
    graph: (vault, request) => call(() => read(get(vault), (v) => v.graph(request))),
    noteHealth: (vault, request) => call(() => read(get(vault), (v) => v.noteHealth(request))),
    stats: (vault, request) => call(() => read(get(vault), (v) => v.stats(request))),
    resolveLink: (vault, from, link) => call(() => read(get(vault), (v) => v.resolveLink(from, link))),
    linkFor: (vault, from, to, text, inTableCell) => call(() => read(get(vault), (v) => v.linkFor(from, to, text, inTableCell))),
    linkStates: (vault, from, links) => call(() => read(get(vault), (v) => v.linkStates(from, links))),
    linkPreview: (vault, from, link) => call(() => read(get(vault), (v) => v.linkPreview(from, link))),
    embed: (vault, from, link) => call(() => read(get(vault), (v) => v.embed(from, link))),
    bookmarks: (vault) => call(() => read(get(vault), (v) => v.bookmarks())),
    templates: (vault) => call(() => read(get(vault), (v) => v.templates())),
    procedures: (vault) => call(() => read(get(vault), (v) => v.procedures())),
    offeredProcedures: (vault, project) => call(() => read(get(vault), (v) => v.offeredProcedures(project))),
    previewRun: (vault, request) => call(() => read(get(vault), (v) => v.previewRun(request))),
    templateText: (vault, template, into) => call(() => read(get(vault), (v) => v.templateText(template, into))),
    addAttachment: (vault, note, fileName, bytes) => call(() => write(get(vault), (v) => v.addAttachment(note, fileName, bytes))),
    attachToTask: (task, fileName, bytes) => call(() => write(get(task.vault), (v) => v.attachToTask(task, fileName, bytes))),
    addFile: (vault, folder, fileName, bytes) => call(() => write(get(vault), (v) => v.addFile(folder, fileName, bytes))),
    readFile: (vault, path) => call(() => read<Uint8Array>(get(vault), (v) => v.readFile(path))),
    listAttachments: (vault, note) => call(() => read(get(vault), (v) => v.listAttachments(note ?? null))),
    fileInfo: (vault, path) => call(() => read(get(vault), (v) => v.fileInfo(path))),
    suggest: (scope, text, kinds, from, limit) =>
      call(async () => {
        // `from` names a note of one vault, as on the desktop (core_suggest).
        if ((from ?? null) !== null && scope.kind !== "vault") throw new CoreError("invalid", "`from` names a note of one vault");
        // Each vault's first `limit`, and of their lists one after another the first `limit`.
        const hits = await all<unknown>(scope, (v) => v.suggest(text, kinds, from ?? null, limit));
        return (limit === undefined ? hits : hits.slice(0, limit)) as never;
      }),
    // Each vault's ranked hits, merged by score and cut to the limit by the core (merge::search_results).
    search: (scope, request) =>
      call(async () => (await wasm()).merge.searchResults(await each<unknown>(scope, (v) => v.search(request)), request.limit ?? null) as never),
    searchStatus: (scope, locale) => call(() => each(scope, (v) => v.searchIndexStatus(locale)) as never),
    readPdfsAgain: (vault) =>
      call(async () => {
        const o = get(vault);
        // The PDF being read now is read anew too: its pass ends and keeps nothing.
        o.pdfs?.cancel();
        const n = await read<number>(o, (v) => v.readPdfsAgain());
        await o.pdfs?.cache.clear();
        o.pdfs?.wake();
        return n;
      }),
    // A claim in a vault on a server counts once the server committed it (R-3.4.30).
    applyOps: (vault, ops) => call(async () => (await sync?.claim(vault, ops)) ?? write(get(vault), (v) => v.applyOps(ops))),
    undo: (vault, change) => call(() => write(get(vault), (v) => v.undo(change))),
    restore: (vault, change) => call(() => write(get(vault), (v) => v.restore(change))),
    capturePreview: (text, ignored, locale, vault, dateOrder) =>
      call(() => {
        // The vault whose projects a `#Name` matches (R-3.7.15); else the first open one.
        const first = vault === undefined ? open.values().next().value : get(vault);
        if (first === undefined) throw new CoreError("unavailable", "no vault is open");
        return read(first, (v) => v.capturePreview(text, ignored, locale, dateOrder ?? null));
      }),
    titleProject: (task, title) => call(() => read(get(task.vault), (v) => v.titleProject(task, title))),
    captureDateOrder: (locale) => call(async () => (await wasm()).captureDateOrder(locale) as never),
    contextText: (text) => call(async () => (await wasm()).contextText(text) as never),
    capture: (request) => call(() => write(get(request.vault), (v) => v.capture(request))),
    listFolders: (vault, root) => call(() => read(get(vault), (v) => v.listFolders(root ?? null))),
    history: (scope, filter) =>
      call(async () => {
        // Newest first by time, not by the text of `at` (R-3.10.7): the core's rule.
        const lists = await each<readonly unknown[]>(scope, (v) => v.history(filter));
        return (await wasm()).merge.history(lists, filter.limit ?? undefined) as never;
      }),
    historyUnreviewedCount: (scope) => call(async () => (await each<number>(scope, (v) => v.historyUnreviewedCount())).reduce((sum, n) => sum + n, 0)),
    noteVersions: (vault, path, limit) => call(() => read(get(vault), (v) => v.noteVersions(path, limit ?? null))),
    readVersion: (vault, path, change) => call(() => read(get(vault), (v) => v.readVersion(path, change))),
    restoreVersion: (vault, path, change, expected) => call(() => write(get(vault), (v) => v.restoreVersion(path, change, expected))),
    deletedNotes: (vault, since) => call(() => read(get(vault), (v) => v.deletedNotes(since ?? null))),
    undoSince: (vault, request, dryRun) => call(() => write(get(vault), (v) => v.undoSince(request, dryRun))),
    undoChanges: (vault, changes, dryRun) => call(() => write(get(vault), (v) => v.undoChanges(changes, dryRun))),
    acknowledge: () => Promise.reject(new CoreError("unavailable", "review mode is not in the core yet")),
    // The core lists them (Session::conflicts): callouts and conflict copies, a round's too (R-3.6.24).
    listConflicts: (scope) => call(() => all(scope, (v) => v.conflicts())),
    // The web's vault is in the browser, in no folder a sync tool or git reaches (R-3.6.141 to
    // R-3.6.143 are the desktop app's): no copies, no notice, nothing to set up.
    syncConflicts: () => Promise.resolve([]),
    resolveSyncConflict: () => Promise.reject(new CoreError("unavailable", "the browser's vault has no sync tool's conflicts")),
    syncNotice: () => Promise.resolve(null),
    dismissSyncNotice: () => Promise.resolve(),
    excludeFromDropbox: () => Promise.reject(new CoreError("unavailable", "the browser's vault is in no Dropbox folder")),
    gitMerge: () => Promise.reject(new CoreError("unavailable", "the browser's vault is in no git repository")),
    syncStatus: () => Promise.resolve(sync?.summary() ?? { state: "local" }),
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
