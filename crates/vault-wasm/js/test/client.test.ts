// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.4: the client runs one call at a time and flushes after every write.
// R-3.12.6: it stores the write-ahead copy before flushing and replays it after a reopen.
import { describe, expect, it } from "vitest";
import type { Listing } from "../../pkg/vault_wasm";
import { VaultClient, conflictsOf, type WebVaultLike } from "../src/client";
import { MemoryWal } from "../src/wal";

class Fake implements WebVaultLike {
  pending = false;
  log: string[] = [];
  conflicts: string[] = [];
  failFlush = false;
  replayed: unknown = null;
  hasPending(): boolean {
    return this.pending;
  }
  walEntries() {
    return this.pending ? [{ path: "a.md", base: "a", text: "b" }] : [];
  }
  replay(intents: unknown) {
    this.replayed = intents;
    this.pending = true;
    return ["a.md"];
  }
  async flush() {
    this.log.push("flush");
    await Promise.resolve();
    if (this.failFlush) throw new Error("tab closed");
    this.pending = false;
    return { written: 1, conflicts: this.conflicts };
  }
  /** Resolves the walk `listFolder` started; until then it is still walking. */
  walked: () => void = () => undefined;
  holdWalk = false;
  async listFolder() {
    this.log.push("list");
    if (this.holdWalk) await new Promise<void>((resolve) => (this.walked = resolve));
    return {} as Listing;
  }
  async refreshFrom(_listing: Listing) {
    this.log.push("refresh");
    return { changed: ["a.md"], folders_changed: true };
  }
}

describe("VaultClient (R-3.12.4)", () => {
  it("flushes after a write and reports conflicts", async () => {
    const v = new Fake();
    v.conflicts = ["a.md"];
    const c = new VaultClient(v);
    const w = await c.write((f) => {
      f.pending = true;
      f.log.push("write");
      return 7;
    });
    expect(w).toEqual({ result: 7, conflicts: ["a.md"] });
    expect(v.log).toEqual(["write", "flush"]);
    const nothing = await c.write(() => 1);
    expect(nothing.conflicts).toEqual([]);
  });

  it("flushes what a failed write did, then rethrows", async () => {
    const v = new Fake();
    const c = new VaultClient(v);
    await expect(
      c.write((f) => {
        f.pending = true;
        throw new Error("boom");
      }),
    ).rejects.toThrow("boom");
    expect(v.log).toEqual(["flush"]);
    await expect(
      c.write(() => {
        throw new Error("again");
      }),
    ).rejects.toThrow("again");
  });

  it("runs calls in order, even after a failure", async () => {
    const v = new Fake();
    const c = new VaultClient(v);
    const order: string[] = [];
    const a = c.read(() => order.push("a"));
    const b = c
      .write(() => {
        throw new Error("x");
      })
      .catch(() => order.push("b failed"));
    // No refresh here: by decision 2026-12-09-a-web-refresh-walks-the-folder-beside-reads a
    // refresh walks the folder before it enters the queue, so it is no longer ordered with calls
    // asked at the same time (the test below covers where it runs).
    const f = c.flush().then(() => order.push("flush"));
    await Promise.all([a, b, f]);
    expect(order).toEqual(["a", "b failed", "flush"]);
  });

  it("walks the folder for a refresh beside the queue, then takes the walk in its turn (R-3.6.154)", async () => {
    // Decision 2026-12-09-a-web-refresh-walks-the-folder-beside-reads: a read asked while the
    // walk of a large vault runs is answered at once, not after the walk.
    const v = new Fake();
    v.holdWalk = true;
    const c = new VaultClient(v);
    const order: string[] = [];
    const r = c.refresh().then(() => order.push("refresh"));
    await Promise.resolve();
    await c.read(() => order.push("read"));
    expect(order).toEqual(["read"]);
    v.walked();
    await r;
    expect(order).toEqual(["read", "refresh"]);
    expect(v.log).toEqual(["list", "refresh"]);
  });
});

describe("conflicts found by flushes outside a plain write (R-3.12.2)", () => {
  it("count as changed on refresh", async () => {
    const v = new Fake();
    v.pending = true;
    v.conflicts = ["b.md", "a.md"];
    // R-3.10.15: whether empty folders changed is passed on.
    expect(await new VaultClient(v).refresh()).toEqual({ changed: ["a.md", "b.md"], foldersChanged: true });
  });

  it("are carried on a failed write's error", async () => {
    const v = new Fake();
    v.conflicts = ["b.md"];
    const error = await new VaultClient(v)
      .write((f) => {
        f.pending = true;
        throw { code: "invalid", message: "no" };
      })
      .catch((e: unknown) => e);
    expect(error).toEqual({ code: "invalid", message: "no", conflicts: ["b.md"] });
    expect(conflictsOf(error)).toEqual(["b.md"]);
    expect(conflictsOf(new Error("plain"))).toEqual([]);
    expect(conflictsOf(null)).toEqual([]);
  });

  it("are returned by recover with the replayed notes", async () => {
    const wal = new MemoryWal();
    await wal.save([{ path: "a.md", base: "a", text: "b" }]);
    const v = new Fake();
    v.conflicts = ["a.md", "c.md"];
    expect(await new VaultClient(v, wal).recover()).toEqual(["a.md", { path: "c.md", conflicts: [] }]);
  });
});

describe("write-ahead copy (R-3.12.6)", () => {
  it("is saved before the flush and cleared after it", async () => {
    const v = new Fake();
    const wal = new MemoryWal();
    let seen: unknown[] = [];
    const flush = v.flush.bind(v);
    v.flush = async () => {
      seen = await wal.load();
      return flush();
    };
    const c = new VaultClient(v, wal);
    await c.write((f) => (f.pending = true));
    expect(seen).toEqual([{ path: "a.md", base: "a", text: "b" }]);
    expect(wal.intents).toEqual([]);
  });

  it("survives a flush cut short and is replayed by recover", async () => {
    const v = new Fake();
    const wal = new MemoryWal();
    const c = new VaultClient(v, wal);
    v.failFlush = true;
    await expect(c.write((f) => (f.pending = true))).rejects.toThrow("tab closed");
    expect(wal.intents).toHaveLength(1);
    // The next open: a fresh vault, the same log.
    const reopened = new Fake();
    const c2 = new VaultClient(reopened, wal);
    expect(await c2.recover()).toEqual(["a.md"]);
    expect(reopened.replayed).toEqual([{ path: "a.md", base: "a", text: "b" }]);
    expect(wal.intents).toEqual([]);
    expect(await new VaultClient(new Fake(), new MemoryWal()).recover()).toEqual([]);
  });

  it("refresh writes pending changes first", async () => {
    const v = new Fake();
    v.pending = true;
    await new VaultClient(v).refresh();
    // "list" first: decision 2026-12-09-a-web-refresh-walks-the-folder-beside-reads walks the
    // folder before the refresh enters the queue; the flush still runs before the walk is applied.
    expect(v.log).toEqual(["list", "flush", "refresh"]);
  });
});
