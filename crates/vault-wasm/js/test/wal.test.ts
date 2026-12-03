// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.6: the IndexedDB write-ahead copy.
import { IDBFactory } from "fake-indexeddb";
import { describe, expect, it } from "vitest";
import { IdbWal, MemoryWal, intentsOf } from "../src/wal";

describe.each([
  ["IndexedDB", () => new IdbWal("v1", new IDBFactory())],
  ["memory", () => new MemoryWal()],
])("%s write-ahead log", (_name, make) => {
  it("saves, loads and clears", async () => {
    const wal = make();
    expect(await wal.load()).toEqual([]);
    const intents = [{ path: "a.md", base: null, text: "x" }];
    await wal.save(intents);
    expect(await wal.load()).toEqual(intents);
    await wal.save([{ path: "b.md", base: "b", text: null }]);
    expect(await wal.load()).toEqual([{ path: "b.md", base: "b", text: null }]);
    await wal.clear();
    expect(await wal.load()).toEqual([]);
  });
});

describe("IdbWal", () => {
  it("keeps vaults apart and survives reopening the database", async () => {
    const factory = new IDBFactory();
    await new IdbWal("v1", factory).save([{ path: "a.md", base: null, text: "1" }]);
    await new IdbWal("v2", factory).save([{ path: "a.md", base: null, text: "2" }]);
    expect(await new IdbWal("v1", factory).load()).toEqual([{ path: "a.md", base: null, text: "1" }]);
    expect(await new IdbWal("v2", factory).load()).toEqual([{ path: "a.md", base: null, text: "2" }]);
  });
});

describe("the stored record's format", () => {
  it("reads the versioned record and the older bare array, and refuses an unknown version", () => {
    const intents = [{ path: "a.md", base: null, text: "1" }];
    expect(intentsOf({ version: 1, intents })).toEqual(intents);
    expect(intentsOf(intents)).toEqual(intents);
    expect(intentsOf(undefined)).toEqual([]);
    expect(() => intentsOf({ version: 2, intents })).toThrow("unknown format");
  });
});
