// SPDX-License-Identifier: AGPL-3.0-or-later
// The web build's PDF text cache (R-3.2.48; docs/proposals/pdf-search.md §3.7): what was read
// of each PDF, by its content hash, in IndexedDB beside the write-ahead copy, so a reload reads
// no PDF again. One store keyed by `<vault>|<content hash>`; a vault's entries are its own.

import { request } from "./wal";

/** A cache entry as the core shapes it (vault-core `pdf::cache::CacheEntry`). */
export interface CachedPdf {
  readonly state: "partial" | "done" | "encrypted" | "unreadable" | "too-large";
  readonly next: number;
  readonly pages: number;
}

/** The cache of one vault. */
export interface PdfCache {
  get(hash: string): Promise<CachedPdf | undefined>;
  put(hash: string, entry: CachedPdf): Promise<void>;
  /** Drops every entry not in `keep` (a PDF no longer in the vault). */
  retain(keep: ReadonlySet<string>): Promise<void>;
  /** Drops every entry ("Read PDFs again"). */
  clear(): Promise<void>;
}

const DB = "pdf-text";
const STORE = "entries";


/** The cache of the vault known as `vault` (what identifies its storage across visits). */
export function idbPdfCache(vault: string, factory: IDBFactory = indexedDB): PdfCache {
  const opened = factory.open(DB, 1);
  opened.onupgradeneeded = () => {
    opened.result.createObjectStore(STORE);
  };
  const db = request(opened);
  const prefix = `${vault}|`;
  const store = async (mode: IDBTransactionMode) => (await db).transaction(STORE, mode).objectStore(STORE);
  const keys = async () => ((await request((await store("readonly")).getAllKeys())) as string[]).filter((k) => k.startsWith(prefix));
  const drop = async (key: string) => {
    await request((await store("readwrite")).delete(key));
  };
  return {
    get: async (hash) => (await request((await store("readonly")).get(prefix + hash))) as CachedPdf | undefined,
    put: async (hash, entry) => {
      await request((await store("readwrite")).put(entry, prefix + hash));
    },
    retain: async (keep) => {
      for (const key of await keys()) if (!keep.has(key.slice(prefix.length))) await drop(key);
    },
    clear: async () => {
      for (const key of await keys()) await drop(key);
    },
  };
}
