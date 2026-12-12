// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.12.1: the directory adapter (picked folder and OPFS) and the memory adapter behave alike.
import { describe, expect, it } from "vitest";
import {
  DirectoryStorage,
  MemoryStorage,
  StorageError,
  canKeepFiles,
  canPickFolder,
  folderIdOf,
  pageLocker,
  webLocker,
  READ_TRIES,
  type VaultStorage,
} from "../src/storage";
import { FakeDir, FakeFile } from "./fakefs";

const text = (s: string) => new TextEncoder().encode(s);
const str = (b: Uint8Array | null) => (b === null ? null : new TextDecoder().decode(b));

function directory(): { storage: DirectoryStorage; root: FakeDir } {
  const root = new FakeDir();
  return { storage: new DirectoryStorage(root as unknown as FileSystemDirectoryHandle, "v1", pageLocker()), root };
}

const adapters: [string, () => VaultStorage][] = [
  ["directory (folder or OPFS)", () => directory().storage],
  ["memory", () => new MemoryStorage()],
];

describe.each(adapters)("%s storage (R-3.12.1)", (_name, make) => {
  it("reads, writes, lists and creates folders", async () => {
    const s = make();
    expect(await s.read("a.md")).toBeNull();
    await s.write("notes/deep/a.md", text("hello"));
    await s.write(".allmend/local/history/log.jsonl", text("1\n"));
    expect(str(await s.read("notes/deep/a.md"))).toBe("hello");
    await s.write("notes/deep/a.md", text("hi"));
    expect(str(await s.read("notes/deep/a.md"))).toBe("hi");
    const listed = await s.list();
    expect(listed.map((f) => f.path)).toEqual([".allmend/local/history/log.jsonl", "notes/deep/a.md"]);
    expect(listed[1]?.size).toBe(2);
    expect(await s.read("notes/missing/a.md")).toBeNull();
  });

  it("makes, lists and removes empty folders; a folder the vault empties goes (R-3.3.1)", async () => {
    const s = make();
    expect(await s.emptyFolders()).toEqual([]);
    await s.createFolder("a/b");
    await s.createFolder("a/b");
    await s.createFolder(".allmend/local/x");
    expect(await s.emptyFolders()).toEqual(["a", "a/b"]);
    expect(await s.list()).toEqual([]);
    await s.write("a/n.md", text("n"));
    expect(await s.emptyFolders()).toEqual(["a/b"]);
    await expect(s.createFolder("a/n.md")).rejects.toThrow(/a file is there/);
    await expect(s.createFolder("a/n.md/c")).rejects.toThrow(/a file is there/);
    // Only a folder that holds nothing is removed; a missing one is fine.
    await s.removeFolder("a");
    expect(str(await s.read("a/n.md"))).toBe("n");
    await s.removeFolder("a/b");
    await s.removeFolder("a/b");
    expect(await s.emptyFolders()).toEqual([]);
    // Moving the last file out removes the folders it leaves empty; a made one in it stays.
    await s.createFolder("kept");
    await s.createFolder("p/q");
    await s.write("p/q/x.md", text("x"));
    await s.write("t/y.md", text("y"));
    await s.createFolder("t/e");
    await s.rename("p/q/x.md", "x.md");
    await s.remove("t/y.md");
    expect(await s.emptyFolders()).toEqual(["kept", "t", "t/e"]);
  });

  it("scans files and empty folders in one walk, as list and emptyFolders report them", async () => {
    const s = make();
    await s.write("n/a.md", text("a"));
    await s.write(".allmend/local/history/log.jsonl", text("1\n"));
    await s.createFolder("n/e/f");
    await s.createFolder(".allmend/local/x");
    await s.createFolder("kept");
    const scan = await s.scan();
    expect(scan.emptyFolders).toEqual(["kept", "n/e", "n/e/f"]);
    expect(scan).toEqual({ files: await s.list(), emptyFolders: await s.emptyFolders() });
    expect(scan.files.map((f) => f.path)).toEqual([".allmend/local/history/log.jsonl", "n/a.md"]);
  });

  it("keeps the vault's own folders when their last file goes (R-3.3.5)", async () => {
    const s = make();
    await s.createFolder(".allmend/views");
    await s.write(".allmend/views/a.md", text("a"));
    await s.write(".allmend/views/b.md", text("b"));
    await s.remove(".allmend/views/a.md");
    await s.rename(".allmend/views/b.md", "b.md");
    expect(await s.emptyFolders()).toEqual([".allmend", ".allmend/views"]);
  });

  it("appends, renames and removes", async () => {
    const s = make();
    await s.append("log", text("a"));
    await s.append("log", text("b"));
    expect(str(await s.read("log"))).toBe("ab");
    await s.write("x.md", text("x"));
    await s.rename("x.md", "dir/y.md");
    expect(await s.read("x.md")).toBeNull();
    expect(str(await s.read("dir/y.md"))).toBe("x");
    await expect(s.rename("missing.md", "z.md")).rejects.toBeInstanceOf(StorageError);
    await expect(s.rename("dir/y.md", "log")).rejects.toThrow(/already exists/);
    await s.remove("dir/y.md");
    expect(await s.read("dir/y.md")).toBeNull();
    await expect(s.remove("dir/y.md")).rejects.toThrow(/does not exist/);
    await expect(s.write("../escape", text("x"))).rejects.toThrow(/not a vault path/);
  });

  it("serialises holders of the lock", async () => {
    const s = make();
    const order: string[] = [];
    const first = await s.acquire();
    const second = s.acquire().then(async (release) => {
      order.push("second");
      await release();
    });
    await Promise.resolve();
    order.push("first");
    await first();
    await second;
    expect(order).toEqual(["first", "second"]);
  });
});

describe("directory storage specifics", () => {
  it("keeps the old content when a write fails", async () => {
    const { storage, root } = directory();
    await storage.write("a.md", text("old"));
    const file = root.at("a.md");
    if (!file) throw new Error("no file");
    file.failWrites = true;
    await expect(storage.write("a.md", text("new"))).rejects.toThrow(/disk full/);
    await expect(storage.append("a.md", text("more"))).rejects.toThrow(/disk full/);
    file.failWrites = false;
    expect(str(await storage.read("a.md"))).toBe("old");
  });

  // The e2e helper hit NotReadableError on 2026-11-28 (.agents/STATUS.md): getFile() took a
  // snapshot, the app's write replaced the file, and arrayBuffer() then failed. WebKit (and
  // Chromium at times) fails such a read with NotFoundError instead: a probe of 150 000 swaps
  // under a reader saw the name present every time and three snapshot reads fail so (2026-11-29).
  it.each(["NotReadableError", "NotFoundError"] as const)("reads a file again when another program replaces it while it is read (%s)", async (staleError) => {
    const { storage, root } = directory();
    await storage.write("a.md", text("old"));
    const file = root.at("a.md");
    if (!file) throw new Error("no file");
    file.staleError = staleError;
    let replaced = 0;
    file.beforeRead = () => {
      if (replaced === 0) file.replace(text("new"));
      replaced += 1;
    };
    expect(str(await storage.read("a.md"))).toBe("new");
    expect(replaced).toBe(2);
  });

  it("reads a file removed while it was read as missing", async () => {
    const { storage, root } = directory();
    await storage.write("a.md", text("old"));
    const file = root.at("a.md");
    if (!file) throw new Error("no file");
    file.staleError = "NotFoundError";
    file.beforeRead = () => {
      file.replace(text(""));
      root.children.delete("a.md");
    };
    expect(await storage.read("a.md")).toBeNull();
  });

  it("gives up after a bounded number of tries, and never retries another error", async () => {
    const { storage, root } = directory();
    await storage.write("a.md", text("old"));
    const file = root.at("a.md");
    if (!file) throw new Error("no file");
    let reads = 0;
    file.beforeRead = () => {
      reads += 1;
      file.replace(text(`v${String(reads)}`));
    };
    await expect(storage.read("a.md")).rejects.toMatchObject({ name: "NotReadableError" });
    expect(reads).toBe(READ_TRIES);
    reads = 0;
    file.beforeRead = () => {
      reads += 1;
      throw new DOMException("no", "NotAllowedError");
    };
    await expect(storage.read("a.md")).rejects.toMatchObject({ name: "NotAllowedError" });
    expect(reads).toBe(1);
  });

  it("reports a file where a folder is expected as missing", async () => {
    const { storage } = directory();
    await storage.write("a", text("file"));
    expect(await storage.read("a/b.md")).toBeNull();
  });

  it("uses the Web Locks API when the browser has it", async () => {
    const granted: string[] = [];
    const locks = {
      request: (name: string, cb: () => Promise<void>) => {
        granted.push(name);
        return cb();
      },
    } as unknown as LockManager;
    const release = await webLocker(locks)("vault:v1");
    expect(granted).toEqual(["vault:v1"]);
    await release();
  });

  it("knows whether a folder can be picked", () => {
    expect(canPickFolder()).toBe(false);
  });
});

describe("R-3.12.7: whether the browser's own storage can keep a vault", () => {
  const manager = (getDirectory: () => Promise<unknown>) => ({ getDirectory }) as unknown as Pick<StorageManager, "getDirectory">;

  it("says yes when a probe file can be written, and leaves nothing behind", async () => {
    const root = new FakeDir();
    expect(await canKeepFiles(manager(() => Promise.resolve(root)))).toBe(true);
    expect([...root.children.keys()]).toEqual([]);
  });

  it("says no when the browser refuses its private file system, as in a private window", async () => {
    const refused = () => Promise.reject(new DOMException("The operation failed for an unknown transient reason", "UnknownError"));
    expect(await canKeepFiles(manager(refused))).toBe(false);
  });

  it("says no when a file can't be written", async () => {
    const root = new FakeDir();
    root.getDirectoryHandle = () => Promise.reject(new DOMException("quota", "QuotaExceededError"));
    expect(await canKeepFiles(manager(() => Promise.resolve(root)))).toBe(false);
  });

  it("says no when the browser has no private file system at all", async () => {
    expect(await canKeepFiles(null)).toBe(false);
    expect(await canKeepFiles({} as Pick<StorageManager, "getDirectory">)).toBe(false);
  });
});

describe("directory listing (R-3.2.28)", () => {
  it("stats a folder's files together, not one after another", async () => {
    const { storage, root } = directory();
    for (let i = 0; i < 2000; i++) await storage.write(`n/${String(i)}.md`, text("x"));
    let inFlight = 0;
    let most = 0;
    for (const entry of (root.children.get("n") as FakeDir).children.values()) {
      const file = entry as FakeFile;
      const real = file.getFile.bind(file);
      file.getFile = async () => {
        inFlight += 1;
        most = Math.max(most, inFlight);
        await new Promise((r) => setTimeout(r, 1));
        inFlight -= 1;
        return real();
      };
    }
    const started = Date.now();
    const listed = await storage.list();
    expect(listed).toHaveLength(2000);
    expect(most).toBeGreaterThan(100);
    // Not a budget: 2,000 reads of 1 ms each run in parallel, not one after another, with a wide margin.
    expect(Date.now() - started).toBeLessThan(1000);
  });
});

describe("a picked folder's id (R-3.12.6)", () => {
  it("is made once, kept in the folder, and differs between folders", async () => {
    const a = directory();
    const b = directory();
    let n = 0;
    const make = () => `id-${String(++n)}`;
    expect(await folderIdOf(a.storage, make)).toBe("id-1");
    expect(await folderIdOf(a.storage, make)).toBe("id-1");
    expect(await folderIdOf(b.storage, make)).toBe("id-2");
    expect(str(await a.storage.read(".allmend/local/web-folder-id"))).toBe("id-1\n");
    expect(typeof (await folderIdOf(new MemoryStorage()))).toBe("string");
    expect(new DirectoryStorage({ name: "Notes" } as unknown as FileSystemDirectoryHandle, "x", pageLocker()).name).toBe("Notes");
  });
});
