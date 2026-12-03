// SPDX-License-Identifier: AGPL-3.0-or-later
// The write-ahead copy (docs/SPEC.md 3.12, R-3.12.6): the notes a write changed, stored durably
// before the flush starts, so a flush cut short (a crash, a closed tab) is replayed at the next
// open (E13). The entries are the core's `NoteIntent`s: a note's text before and after.

import type { NoteIntent } from "../../pkg/vault_wasm";

/** A note change that may not have reached the storage (`NoteIntent` in vault-core). */
export type { NoteIntent };

/** Where the write-ahead copy of one vault is kept. */
export interface WriteAheadLog {
  /** The stored intents (empty when the last flush completed). */
  load(): Promise<NoteIntent[]>;
  /** Replaces the stored intents; resolves once they are durable. */
  save(intents: readonly NoteIntent[]): Promise<void>;
  /** Forgets them, after a flush completed. */
  clear(): Promise<void>;
}

/** In memory: for tests. */
export class MemoryWal implements WriteAheadLog {
  intents: NoteIntent[] = [];

  async load(): Promise<NoteIntent[]> {
    return [...this.intents];
  }

  async save(intents: readonly NoteIntent[]): Promise<void> {
    this.intents = [...intents];
  }

  async clear(): Promise<void> {
    this.intents = [];
  }
}

const STORE = "wal";

/**
 * The record's format: `{ version, intents }`. Version 0 is the bare array written before the
 * record had a version; both hold `NoteIntent`s of the same shape. A record of a version this
 * code does not know (written by a newer app) is refused rather than misread or dropped.
 */
const VERSION = 1;

interface WalRecord {
  readonly version: number;
  readonly intents: NoteIntent[];
}

/** The intents a stored record holds. */
export function intentsOf(value: unknown): NoteIntent[] {
  if (value === undefined || value === null) return [];
  if (Array.isArray(value)) return value as NoteIntent[];
  const record = value as Partial<WalRecord>;
  if (record.version === VERSION && Array.isArray(record.intents)) return record.intents;
  throw new Error(`the write-ahead copy has an unknown format (version ${String(record.version)})`);
}

/** An IndexedDB request as a promise (the write-ahead copy's, the PDF cache's). */
export function request<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error ?? new Error("IndexedDB request failed"));
  });
}

function done(tx: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("IndexedDB transaction failed"));
    tx.onabort = () => reject(tx.error ?? new Error("IndexedDB transaction aborted"));
  });
}

/** In IndexedDB, one record per vault, written with durability `strict`. */
export class IdbWal implements WriteAheadLog {
  private readonly db: Promise<IDBDatabase>;
  private readonly key: string;

  constructor(vaultId: string, factory: IDBFactory = indexedDB, dbName = "vault-wal") {
    this.key = vaultId;
    const open = factory.open(dbName, 1);
    open.onupgradeneeded = () => {
      open.result.createObjectStore(STORE);
    };
    this.db = request(open);
  }

  private async tx(mode: IDBTransactionMode): Promise<{ tx: IDBTransaction; store: IDBObjectStore }> {
    const db = await this.db;
    const tx = db.transaction(STORE, mode, { durability: "strict" });
    return { tx, store: tx.objectStore(STORE) };
  }

  async load(): Promise<NoteIntent[]> {
    const { store } = await this.tx("readonly");
    const value: unknown = await request(store.get(this.key));
    return intentsOf(value);
  }

  async save(intents: readonly NoteIntent[]): Promise<void> {
    const { tx, store } = await this.tx("readwrite");
    const record: WalRecord = { version: VERSION, intents: [...intents] };
    store.put(record, this.key);
    await done(tx);
  }

  async clear(): Promise<void> {
    const { tx, store } = await this.tx("readwrite");
    store.delete(this.key);
    await done(tx);
  }
}
