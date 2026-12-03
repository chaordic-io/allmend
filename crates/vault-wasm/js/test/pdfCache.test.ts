// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.2.48: the web build's PDF text cache in IndexedDB.
import { IDBFactory } from "fake-indexeddb";
import { describe, expect, it } from "vitest";
import { idbPdfCache, type CachedPdf } from "../src/pdfCache";

const entry = (state: CachedPdf["state"]): CachedPdf => ({ state, next: 1, pages: 0 });

describe("the PDF text cache", () => {
  it("keeps entries by content hash, each vault's apart, and drops what no PDF refers to", async () => {
    const factory = new IDBFactory();
    const a = idbPdfCache("vault-a", factory);
    const b = idbPdfCache("vault-b", factory);
    expect(await a.get("h1")).toBeUndefined();
    await a.put("h1", entry("partial"));
    await a.put("h2", entry("done"));
    await b.put("h1", entry("encrypted"));
    expect(await a.get("h1")).toEqual(entry("partial"));
    await a.put("h1", entry("done"));
    expect(await a.get("h1")).toEqual(entry("done"));
    await a.retain(new Set(["h2"]));
    expect(await a.get("h1")).toBeUndefined();
    expect(await a.get("h2")).toEqual(entry("done"));
    expect(await b.get("h1")).toEqual(entry("encrypted"));
    await a.clear();
    expect(await a.get("h2")).toBeUndefined();
    expect(await b.get("h1")).toEqual(entry("encrypted"));
    // Read back by a new connection, as after a reload.
    expect(await idbPdfCache("vault-b", factory).get("h1")).toEqual(entry("encrypted"));
  });
});
