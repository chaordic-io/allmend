// SPDX-License-Identifier: AGPL-3.0-or-later
import type { FlushReport, Listing, RefreshReport } from "../../pkg/vault_wasm";
import { MemoryWal, type NoteIntent, type WriteAheadLog } from "./wal";

// A thin client over a `WebVault` (the wasm export): serialises calls, stores the write-ahead copy
// of a write's changes, then flushes them to the browser storage before the write resolves
// (R-3.12.4, R-3.12.6). Reads are synchronous
// in the core; they still go through the queue so that they never see a half-flushed state.

/**
 * The subset of the generated `WebVault` this client drives; the report and intent shapes are
 * the generated ones (declared next to the Rust types, checked against them by a Rust test).
 */
export interface WebVaultLike {
  flush(): Promise<FlushReport>;
  listFolder(): Promise<Listing>;
  refreshFrom(listing: Listing): Promise<RefreshReport>;
  hasPending(): boolean;
  walEntries(): NoteIntent[];
  replay(intents: unknown): unknown;
}

/**
 * The conflicts a failed flush found before it failed, which the core carries on its error as
 * `conflicts` (bindings.rs `with_conflicts`); a failed write's error carries its flush's too.
 */
export function conflictsOf(error: unknown): string[] {
  const list = typeof error === "object" && error !== null ? (error as { conflicts?: unknown }).conflicts : undefined;
  return Array.isArray(list) ? list.filter((p): p is string => typeof p === "string") : [];
}

/** `error` with `conflicts` added to what it carries, so the caller can report them (R-3.12.2). */
function withConflicts(error: unknown, conflicts: readonly string[]): unknown {
  if (conflicts.length > 0 && typeof error === "object" && error !== null) {
    (error as { conflicts?: string[] }).conflicts = [...new Set([...conflictsOf(error), ...conflicts])];
  }
  return error;
}

const union = (a: readonly string[], b: readonly string[]): string[] => [...new Set([...a, ...b])];

/** What a write resolves to: its own result plus the flush's conflicts. */
export interface Written<T> {
  readonly result: T;
  /** Notes changed outside this tab whose stored version was kept (R-3.12.2). */
  readonly conflicts: readonly string[];
}

export class VaultClient<V extends WebVaultLike> {
  readonly vault: V;
  private readonly wal: WriteAheadLog;
  private tail: Promise<unknown> = Promise.resolve();

  constructor(vault: V, wal: WriteAheadLog = new MemoryWal()) {
    this.vault = vault;
    this.wal = wal;
  }

  /**
   * After opening: replays what the write-ahead copy holds from a flush that did not complete,
   * writes it, and clears the copy (R-3.12.6). Resolves to the notes replayed, followed by the
   * notes the flush found changed outside the tab (R-3.12.2), each as `{ path, conflicts: [] }`.
   */
  recover(): Promise<unknown> {
    return this.queue(async () => {
      const intents = await this.wal.load();
      if (intents.length === 0) return [];
      const replayed = this.vault.replay(intents) as unknown[];
      const conflicts = await this.flushDurably();
      const named = new Set(replayed.map((r) => (typeof r === "object" && r !== null ? (r as { path?: unknown }).path : r)));
      return [...replayed, ...conflicts.filter((p) => !named.has(p)).map((path) => ({ path, conflicts: [] }))];
    });
  }

  private queue<T>(f: () => Promise<T>): Promise<T> {
    const next = this.tail.then(f, f);
    this.tail = next.catch(() => undefined);
    return next;
  }

  /** Runs a read on the session. */
  read<T>(f: (v: V) => T): Promise<T> {
    return this.queue(() => Promise.resolve().then(() => f(this.vault)));
  }

  /** Stores the write-ahead copy, flushes, and clears the copy once nothing is pending. */
  private async flushDurably(): Promise<string[]> {
    if (!this.vault.hasPending()) return [];
    await this.wal.save(this.vault.walEntries());
    const report = await this.vault.flush();
    if (!this.vault.hasPending()) await this.wal.clear();
    return report.conflicts;
  }

  /**
   * Runs a write on the session and flushes it; a failed write still flushes what it did, and
   * its error carries that flush's conflicts as `conflicts` ({@link conflictsOf}).
   */
  write<T>(f: (v: V) => T): Promise<Written<T>> {
    return this.queue(async () => {
      let result: T;
      try {
        result = f(this.vault);
      } catch (e) {
        throw withConflicts(e, await this.flushDurably());
      }
      return { result, conflicts: await this.flushDurably() };
    });
  }

  /** Writes pending changes now (also after a write that threw). */
  flush(): Promise<{ conflicts: string[] }> {
    return this.queue(async () => ({ conflicts: await this.flushDurably() }));
  }

  /**
   * Takes in changes made outside this tab; call it on focus and on a timer. The notes a flush
   * of pending changes found changed outside the tab count as changed too (R-3.12.2).
   * `foldersChanged`: empty folders were made or removed outside the tab (R-3.10.15).
   */
  async refresh(): Promise<{ changed: string[]; foldersChanged: boolean }> {
    // The walk of the storage, the slow part with a large vault, runs beside the queue, so the
    // reads and writes queued meanwhile don't wait for it (R-3.6.154). A walk made while this tab
    // wrote is not used: the core walks again in the queue (bindings.rs `refresh_from`).
    const listing = await this.vault.listFolder();
    return this.queue(async () => {
      const conflicts = await this.flushDurably();
      const { changed, folders_changed } = await this.vault.refreshFrom(listing);
      return { changed: union(changed, conflicts), foldersChanged: folders_changed };
    });
  }
}
