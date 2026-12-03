// SPDX-License-Identifier: AGPL-3.0-or-later
import type { CachedPdf as PdfEntry, PdfCache } from "@vault-wasm/js/src/pdfCache";

import type { PdfSkipReason } from "./types";

// The web build's reading of PDFs (R-3.2.48; docs/proposals/pdf-search.md §3.7 a): the core's
// own extractor, compiled to its own small WASM module (crates/pdf-wasm), runs in a worker that
// is terminated at the limits, so a page that hangs or allocates without end never holds the
// tab. Notes are searched first; PDFs are read after, smallest first, and searchable as each
// one is read. The text read is kept in IndexedDB by the PDF's content hash, so a reload reads
// no PDF again. The state of each PDF (what a line means, a page skipped, too large) is the
// core's (`pdfEntryApply`, `pdfEntrySkip`, `pdfEntryCurrent`); this file only runs the worker and
// its timers.

/** A cache entry as the core shapes it (vault-core pdf::cache::CacheEntry); opaque here but for these fields. */
export type { PdfEntry };

/** What the scan needs of one open vault and of the core. */
export interface PdfScanVault {
  /** Every PDF (`len` in bytes). */
  plan(): Promise<{ readonly items: readonly { readonly path: string; readonly len: number }[] }>;
  readFile(path: string): Promise<Uint8Array>;
  /** The core's content hash of the bytes (the cache's key). */
  hash(bytes: Uint8Array): Promise<string>;
  /** Every PDF's hash; answers those still to read, smallest first, one per content. */
  record(hashed: readonly { readonly path: string; readonly hash: string; readonly len: number }[]): Promise<readonly { readonly path: string; readonly hash: string }[]>;
  takeIn(hash: string, entry: PdfEntry): Promise<void>;
  setScanning(scanning: boolean): Promise<void>;
  entryNew(): Promise<PdfEntry>;
  apply(entry: PdfEntry, line: string): Promise<PdfEntry>;
  /** The extractor ended without its last line: the core's rule for the page or the document. */
  skip(entry: PdfEntry, reason: PdfSkipReason, opened: boolean): Promise<PdfEntry>;
  /** Whether a cached entry is of this extractor and cache version (else the PDF is read again). */
  current(entry: unknown): Promise<boolean>;
}

/** The cache of what was read, by content hash (crates/vault-wasm/js/src/pdfCache.ts in IndexedDB). */
export type { PdfCache };

/** What a worker reports: a protocol line, or that it failed (a trap: memory or a crash). */
export type WorkerMessage = { readonly line: string } | { readonly error: string };

/** The worker reading one PDF from `start`; the scan terminates it at a limit. */
export interface PdfWorker {
  start(bytes: Uint8Array, start: number, onMessage: (message: WorkerMessage) => void): void;
  terminate(): void;
}

/** The limits (R-3.2.48; §Q2 a): per file per pass, per page with no progress, to open. */
export interface PdfLimits {
  readonly fileMs: number;
  readonly pageMs: number;
  readonly openMs: number;
}

export const PDF_LIMITS: PdfLimits = { fileMs: 30_000, pageMs: 10_000, openMs: 60_000 };

const isFinal = (e: PdfEntry) => e.state !== "partial";
const isLast = (line: string) => line.startsWith('{"done"') || line.startsWith('{"state"');
/** A trap of the worker's WASM: out of its memory, else a crash. */
export const reasonOf = (error: string): Extract<PdfSkipReason, "memory" | "crash"> => (/memory|allocation|out of bounds|grow/i.test(error) ? "memory" : "crash");

type Turn = { readonly kind: "again" } | { readonly kind: "end"; readonly outOfTime: boolean } | { readonly kind: "stopped" };

/**
 * Reads `bytes` into `entry` from its next page within the limits, a new worker after each page
 * skipped, until its state is final, its time for this pass is up (`outOfTime`), or `stopped()`.
 */
export async function readPdf(
  vault: PdfScanVault,
  bytes: Uint8Array,
  first: PdfEntry,
  worker: () => PdfWorker,
  limits: PdfLimits,
  stopped: () => boolean,
): Promise<{ readonly entry: PdfEntry; readonly outOfTime: boolean; readonly stopped: boolean }> {
  let entry = first;
  let deadline: number | null = null;
  for (;;) {
    if (isFinal(entry)) return { entry, outOfTime: false, stopped: false };
    const turn = await new Promise<{ turn: Turn; entry: PdfEntry }>((resolve) => {
      const w = worker();
      let opened = false;
      let last = Date.now();
      const began = last;
      let current = entry;
      let queue = Promise.resolve();
      let ended = false;
      const end = (turn: Turn) => {
        if (ended) return;
        ended = true;
        clearInterval(timer);
        w.terminate();
        void queue.then(() => {
          resolve({ turn, entry: current });
        });
      };
      const timer = setInterval(() => {
        const now = Date.now();
        if (stopped()) {
          end({ kind: "stopped" });
        } else if (deadline !== null && now >= deadline) {
          end({ kind: "end", outOfTime: true });
        } else if (!opened && now - began >= limits.openMs) {
          queue = queue.then(async () => {
            current = await vault.skip(current, "time", false);
          });
          end({ kind: "end", outOfTime: false });
        } else if (opened && now - last >= limits.pageMs) {
          queue = queue.then(async () => {
            current = await vault.skip(current, "time", true);
          });
          end({ kind: "again" });
        }
      }, Math.min(100, limits.pageMs));
      w.start(bytes, entry.next, (message) => {
        if (ended) return;
        if ("error" in message) {
          const reason = reasonOf(message.error);
          const wasOpen = opened;
          queue = queue.then(async () => {
            current = await vault.skip(current, reason, wasOpen);
          });
          end(wasOpen ? { kind: "again" } : { kind: "end", outOfTime: false });
          return;
        }
        last = Date.now();
        if (message.line.startsWith('{"open"')) {
          opened = true;
          deadline ??= last + limits.fileMs;
        }
        const line = message.line;
        queue = queue.then(async () => {
          current = await vault.apply(current, line);
        });
        if (isLast(line)) end({ kind: "end", outOfTime: false });
      });
    });
    entry = turn.entry;
    if (turn.turn.kind === "stopped") return { entry, outOfTime: false, stopped: true };
    if (turn.turn.kind === "end") return { entry, outOfTime: turn.turn.outOfTime, stopped: false };
  }
}

/**
 * The hashes a pass took, by path, with the size they were taken at: the web build keeps no file
 * stamps, so a PDF is hashed again only when its size changed or the refresh reported it changed
 * (the caller drops its entry then).
 */
export type HashMemo = Map<string, { readonly len: number; readonly hash: string }>;

/**
 * One pass over a vault's PDFs (R-3.2.48): `idle` when nothing was left to read. `cancelled()`
 * says what this pass reads is no longer wanted ("Read PDFs again"): the worker is ended, nothing
 * it read is kept, and the pass answers `worked` so the next one starts at once from what is
 * wanted now.
 */
export async function pdfPass(
  vault: PdfScanVault,
  cache: PdfCache,
  worker: () => PdfWorker,
  limits: PdfLimits,
  stopped: () => boolean,
  memo: HashMemo = new Map(),
  cancelled: () => boolean = () => false,
): Promise<"idle" | "worked" | "stopped"> {
  const plan = await vault.plan();
  const hashed: { path: string; hash: string; len: number }[] = [];
  const listed = new Set(plan.items.map((i) => i.path));
  for (const path of [...memo.keys()]) if (!listed.has(path)) memo.delete(path);
  for (const item of plan.items) {
    if (stopped()) return "stopped";
    const known = memo.get(item.path);
    if (known?.len === item.len) {
      hashed.push({ path: item.path, hash: known.hash, len: item.len });
      continue;
    }
    try {
      const hash = await vault.hash(await vault.readFile(item.path));
      memo.set(item.path, { len: item.len, hash });
      hashed.push({ path: item.path, hash, len: item.len });
    } catch {
      // Gone or unreadable now: the next pass sees it again.
    }
  }
  const jobs = await vault.record(hashed);
  await cache.retain(new Set(hashed.map((h) => h.hash)));
  if (jobs.length === 0) return "idle";
  let read = false;
  await vault.setScanning(true);
  try {
    for (const job of jobs) {
      if (stopped()) return "stopped";
      if (cancelled()) return "worked";
      const stored = await cache.get(job.hash);
      // Another extractor's or cache version's entry, or one that no longer parses: read again.
      const cached = stored !== undefined && (await vault.current(stored)) ? stored : undefined;
      if (cached !== undefined) await vault.takeIn(job.hash, cached);
      if (cached !== undefined && isFinal(cached)) continue;
      let bytes: Uint8Array;
      try {
        bytes = await vault.readFile(job.path);
      } catch {
        continue;
      }
      const outcome = await readPdf(vault, bytes, cached ?? (await vault.entryNew()), worker, limits, () => stopped() || cancelled());
      if (cancelled()) return "worked";
      await cache.put(job.hash, outcome.entry);
      if (cancelled()) return "worked";
      await vault.takeIn(job.hash, outcome.entry);
      read = true;
      if (outcome.stopped) return "stopped";
    }
  } finally {
    await vault.setScanning(false);
  }
  return read ? "worked" : "idle";
}

/** The real worker: crates/pdf-wasm in a module worker (./pdfWorker.ts). */
export function browserPdfWorker(): PdfWorker {
  let w: Worker | null = null;
  return {
    start(bytes, start, onMessage) {
      w = new Worker(new URL("./pdfWorker.ts", import.meta.url), { type: "module" });
      w.onmessage = (event: MessageEvent<WorkerMessage>) => {
        onMessage(event.data);
      };
      w.onerror = (event) => {
        event.preventDefault();
        onMessage({ error: event.message });
      };
      w.postMessage({ bytes, start });
    },
    terminate() {
      w?.terminate();
      w = null;
    },
  };
}
