// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { pdfPass, reasonOf, readPdf, type HashMemo, type PdfCache, type PdfEntry, type PdfScanVault, type PdfWorker, type WorkerMessage } from "./pdfScan";

// R-3.2.48 (docs/proposals/pdf-search.md §3.7 a, §5): the web build's scan runs the extractor in
// a worker it terminates at the limits; what each line means is the core's (here a stand-in that
// keeps the same rules: a page read moves `next` on, a skip moves past its page).

interface Entry extends PdfEntry {
  readonly read: readonly number[];
  readonly skipped: readonly { readonly page: number; readonly reason: string }[];
}

const fresh = (): Entry => ({ state: "partial", next: 1, pages: 0, read: [], skipped: [] });

function apply(e: Entry, line: string): Entry {
  const v = JSON.parse(line) as { open?: boolean; done?: boolean; pages?: number; page?: number; state?: string };
  if (v.open === true) return { ...e, pages: v.pages ?? 0 };
  if (v.done === true) return { ...e, state: "done", next: (v.pages ?? 0) + 1 };
  if (v.state === "encrypted" || v.state === "unreadable") return { ...e, state: v.state };
  if (v.page !== undefined && v.page >= e.next) return { ...e, read: [...e.read, v.page], next: v.page + 1 };
  return e;
}

function skip(e: Entry, reason: string, opened: boolean): Entry {
  if (!opened) return { ...e, state: reason === "crash" ? "unreadable" : "too-large" };
  const skipped = [...e.skipped, { page: e.next, reason }];
  const next = e.next + 1;
  return { ...e, skipped, next, state: e.pages > 0 && next > e.pages ? "done" : e.state };
}

/** A vault of PDFs (path → bytes); the hash is the bytes as text. An entry is current unless it says `stale`. */
function vault(files: Record<string, string>) {
  const takenIn: { hash: string; entry: Entry }[] = [];
  const scanning: boolean[] = [];
  const v: PdfScanVault & { takenIn: typeof takenIn; scanning: boolean[] } = {
    takenIn,
    scanning,
    plan: () => Promise.resolve({ items: Object.entries(files).map(([path, text]) => ({ path, len: text.length })) }),
    readFile: (path) => Promise.resolve(new TextEncoder().encode(files[path])),
    hash: (bytes) => Promise.resolve(new TextDecoder().decode(bytes)),
    record: (hashed) => Promise.resolve([...hashed].sort((a, b) => a.len - b.len || (a.path < b.path ? -1 : 1))),
    takeIn: (hash, entry) => {
      takenIn.push({ hash, entry: entry as Entry });
      return Promise.resolve();
    },
    setScanning: (s) => {
      scanning.push(s);
      return Promise.resolve();
    },
    entryNew: () => Promise.resolve(fresh()),
    apply: (entry, line) => Promise.resolve(apply(entry as Entry, line)),
    skip: (entry, reason, opened) => Promise.resolve(skip(entry as Entry, reason, opened)),
    current: (entry) => Promise.resolve(!(entry as { stale?: boolean }).stale),
  };
  return v;
}

/**
 * A worker following a script per page of `pages`: `hang` sends nothing more, `trap` fails with
 * `error`, otherwise the page's line after `delay` ms. Counts the workers started.
 */
function scripted(pages: number, script: Record<number, "hang" | "trap" | "memory">, delay = 1, open: "ok" | "hang" | "encrypted" | "trap" | "memory" = "ok") {
  const started: number[] = [];
  const make = (): PdfWorker => {
    let live = true;
    return {
      start(_bytes, start, on: (m: WorkerMessage) => void) {
        started.push(start);
        const steps: (WorkerMessage | "stop")[] = [];
        if (open === "hang") steps.push("stop");
        else if (open === "encrypted") steps.push({ line: '{"state":"encrypted"}' }, "stop");
        else if (open === "trap") steps.push({ error: "RuntimeError: unreachable" }, "stop");
        else if (open === "memory") steps.push({ error: "RangeError: WebAssembly.Memory.grow(): Maximum memory size exceeded" }, "stop");
        else steps.push({ line: JSON.stringify({ open: true, pages }) });
        for (let p = start; p <= pages; p += 1) {
          const rule = script[p];
          if (rule === "hang") {
            steps.push("stop");
            break;
          }
          if (rule === "trap") {
            steps.push({ error: "RuntimeError: unreachable" }, "stop");
            break;
          }
          if (rule === "memory") {
            steps.push({ error: "RangeError: WebAssembly.Memory.grow(): Maximum memory size exceeded" }, "stop");
            break;
          }
          steps.push({ line: JSON.stringify({ page: p, text: `page ${String(p)}` }) });
        }
        steps.push({ line: JSON.stringify({ done: true, pages }) });
        const next = () => {
          const step = steps.shift();
          if (!live || step === undefined || step === "stop") return;
          on(step);
          setTimeout(next, delay);
        };
        setTimeout(next, delay);
      },
      terminate() {
        live = false;
      },
    };
  };
  return { make, started };
}

/** The cache in memory (crates/vault-wasm/js tests the IndexedDB one). */
function memoryCache(): PdfCache {
  const m = new Map<string, PdfEntry>();
  return {
    get: (h) => Promise.resolve(m.get(h)),
    put: (h, e) => {
      m.set(h, e);
      return Promise.resolve();
    },
    retain: (keep) => {
      for (const k of [...m.keys()]) if (!keep.has(k)) m.delete(k);
      return Promise.resolve();
    },
    clear: () => {
      m.clear();
      return Promise.resolve();
    },
  };
}

const quick = { fileMs: 5000, pageMs: 150, openMs: 300 };
const never = () => false;

describe("R-3.2.48: the web build's worker under the limits", () => {
  it("reads every page and ends done", async () => {
    const v = vault({});
    const w = scripted(4, {});
    const out = await readPdf(v, new Uint8Array(), fresh(), w.make, quick, never);
    expect(out.entry).toMatchObject({ state: "done", read: [1, 2, 3, 4] });
    expect(w.started).toEqual([1]);
  });

  it("skips a page with no progress for time, a trap for memory or as a crash, and resumes after each in a new worker", async () => {
    const v = vault({});
    const w = scripted(6, { 2: "hang", 4: "memory", 5: "trap" });
    const out = await readPdf(v, new Uint8Array(), fresh(), w.make, quick, never);
    const entry = out.entry as Entry;
    expect(entry.read).toEqual([1, 3, 6]);
    expect(entry.skipped).toEqual([
      { page: 2, reason: "time" },
      { page: 4, reason: "memory" },
      { page: 5, reason: "crash" },
    ]);
    expect(entry.state).toBe("done");
    expect(w.started).toEqual([1, 3, 5, 6]);
  });

  it("keeps the pages read when the file's time is up, and the next pass resumes at the next page", async () => {
    const v = vault({});
    const w = scripted(200, {}, 10);
    const out = await readPdf(v, new Uint8Array(), fresh(), w.make, { ...quick, fileMs: 120 }, never);
    expect(out.outOfTime).toBe(true);
    const entry = out.entry as Entry;
    expect(entry.state).toBe("partial");
    expect(entry.read.length).toBeGreaterThan(0);
    expect(entry.read.length).toBeLessThan(200);
    expect(entry.skipped).toEqual([]);
    const next = entry.next;
    const again = await readPdf(v, new Uint8Array(), entry, scripted(200, {}, 0).make, quick, never);
    expect((again.entry as Entry).read).toEqual(Array.from({ length: 200 }, (_, i) => i + 1));
    expect(next).toBe(entry.read.length + 1);
  });

  it("a document that doesn't open in time is too large; an encrypted one ends at once", async () => {
    const v = vault({});
    const late = await readPdf(v, new Uint8Array(), fresh(), scripted(3, {}, 1, "hang").make, quick, never);
    expect(late.entry.state).toBe("too-large");
    const locked = await readPdf(v, new Uint8Array(), fresh(), scripted(3, {}, 1, "encrypted").make, quick, never);
    expect(locked.entry.state).toBe("encrypted");
  });

  it("a trap before the document opens hands the core the reason with opened false: a crash, a memory trap", async () => {
    const v = vault({});
    const calls: [string, boolean][] = [];
    v.skip = (entry, reason, opened) => {
      calls.push([reason, opened]);
      return Promise.resolve(skip(entry as Entry, reason, opened));
    };
    const crashed = await readPdf(v, new Uint8Array(), fresh(), scripted(3, {}, 1, "trap").make, quick, never);
    expect(crashed.entry.state).toBe("unreadable");
    const big = await readPdf(v, new Uint8Array(), fresh(), scripted(3, {}, 1, "memory").make, quick, never);
    expect(big.entry.state).toBe("too-large");
    // One call each, the core's rule decides the state; no line of its own is made up here.
    expect(calls).toEqual([
      ["crash", false],
      ["memory", false],
    ]);
  });

  it("stops when told to, killing the worker", async () => {
    const v = vault({});
    let stop = false;
    setTimeout(() => {
      stop = true;
    }, 30);
    const out = await readPdf(v, new Uint8Array(), fresh(), scripted(1000, {}, 5).make, quick, () => stop);
    expect(out.stopped).toBe(true);
  });

  it("tells memory traps from other crashes", () => {
    expect(reasonOf("RangeError: WebAssembly.Memory.grow(): Maximum memory size exceeded")).toBe("memory");
    expect(reasonOf("RuntimeError: memory access out of bounds")).toBe("memory");
    expect(reasonOf("RuntimeError: unreachable")).toBe("crash");
  });
});

describe("R-3.2.48: a pass over the web vault's PDFs", () => {
  it("reads the smallest first, keeps the text in the cache, takes it in, and reads nothing twice", async () => {
    const v = vault({ "big.pdf": "bbbbbbbb", "small.pdf": "ss" });
    const cache = memoryCache();
    const w = scripted(2, {});
    expect(await pdfPass(v, cache, w.make, quick, never)).toBe("worked");
    expect(v.takenIn.map((t) => t.hash)).toEqual(["ss", "bbbbbbbb"]);
    expect(v.scanning).toEqual([true, false]);
    expect(await cache.get("ss")).toMatchObject({ state: "done" });
    // The next pass finds both read: nothing more for the worker.
    const again = scripted(2, {});
    expect(await pdfPass(v, cache, again.make, quick, never)).toBe("idle");
    expect(again.started).toEqual([]);
  });

  it("stops between files when told to, and still says the scan ended", async () => {
    const v = vault({ "a.pdf": "aa", "b.pdf": "bbbb" });
    let stop = false;
    v.takeIn = () => {
      stop = true;
      return Promise.resolve();
    };
    const w = scripted(1, {});
    expect(await pdfPass(v, memoryCache(), w.make, quick, () => stop)).toBe("stopped");
    expect(w.started).toEqual([1]);
    expect(v.scanning).toEqual([true, false]);
  });

  it("reads again a cached entry of another extractor or cache version", async () => {
    const v = vault({ "a.pdf": "aa" });
    const cache = memoryCache();
    await cache.put("aa", { ...fresh(), state: "done", next: 2, pages: 1, read: [1], stale: true } as Entry);
    const w = scripted(1, {});
    expect(await pdfPass(v, cache, w.make, quick, never)).toBe("worked");
    expect(w.started).toEqual([1]);
    expect(v.takenIn).toHaveLength(1);
    expect(await cache.get("aa")).not.toHaveProperty("stale");
  });

  it("a pass cancelled while a PDF is read ends the worker and keeps nothing of it", async () => {
    const v = vault({ "a.pdf": "aa" });
    const cache = memoryCache();
    let cancelled = false;
    setTimeout(() => {
      cancelled = true;
    }, 40);
    const w = scripted(1000, {}, 5);
    expect(await pdfPass(v, cache, w.make, quick, never, new Map(), () => cancelled)).toBe("worked");
    expect(await cache.get("aa")).toBeUndefined();
    expect(v.takenIn).toEqual([]);
    expect(v.scanning).toEqual([true, false]);
  });

  it("hashes a PDF again only when its size changed or it was reported changed", async () => {
    const files: Record<string, string> = { "a.pdf": "aaaa" };
    const v = vault(files);
    const reads: string[] = [];
    v.readFile = (path) => {
      reads.push(path);
      return Promise.resolve(new TextEncoder().encode(files[path]));
    };
    const memo: HashMemo = new Map();
    const cache = memoryCache();
    await pdfPass(v, cache, scripted(1, {}).make, quick, never, memo);
    const first = reads.length;
    await pdfPass(v, cache, scripted(1, {}).make, quick, never, memo);
    expect(reads.length).toBe(first);
    files["a.pdf"] = "aaaaaa";
    await pdfPass(v, cache, scripted(1, {}).make, quick, never, memo);
    expect(reads.filter((p) => p === "a.pdf").length).toBeGreaterThan(first);
    expect(memo.get("a.pdf")).toEqual({ len: 6, hash: "aaaaaa" });
    delete files["a.pdf"];
    await pdfPass(v, cache, scripted(1, {}).make, quick, never, memo);
    expect(memo.size).toBe(0);
  });
});
