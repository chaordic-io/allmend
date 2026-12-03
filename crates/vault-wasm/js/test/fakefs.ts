// SPDX-License-Identifier: AGPL-3.0-or-later
// A fake of the File System Access / OPFS handles, enough for DirectoryStorage: folders, files,
// swap-file writes that replace the file on close, NotFoundError like the browsers.

type Entry = FakeDir | FakeFile;

let tick = 0;

export class FakeFile {
  readonly kind = "file";
  readonly name: string;
  data = new Uint8Array();
  modified = 0;
  /** Writes that throw, to test abort. */
  failWrites = false;
  /** Bumped each time the file is replaced: a snapshot taken before reads as `staleError`. */
  generation = 0;
  /** What a stale snapshot's read fails with: NotReadableError, or NotFoundError as in WebKit. */
  staleError: "NotReadableError" | "NotFoundError" = "NotReadableError";
  /** Runs between a snapshot and the read of its bytes: another program replacing the file then. */
  beforeRead: (() => void) | null = null;

  constructor(name: string) {
    this.name = name;
  }

  /** Replaces the file's bytes, as another program writing it does. */
  replace(data: Uint8Array): void {
    this.data = data.slice();
    this.modified = ++tick;
    this.generation += 1;
  }

  getFile(): Promise<{ size: number; lastModified: number; arrayBuffer(): Promise<ArrayBuffer> }> {
    const copy = this.data.slice();
    const taken = this.generation;
    return Promise.resolve({
      size: copy.length,
      lastModified: this.modified,
      // As the browsers' File: a snapshot of a file replaced since fails to read.
      arrayBuffer: () => {
        this.beforeRead?.();
        return this.generation === taken ? Promise.resolve(copy.buffer) : Promise.reject(new DOMException("the file changed", this.staleError));
      },
    });
  }

  createWritable(options: { keepExistingData: boolean }) {
    let swap = options.keepExistingData ? this.data.slice() : new Uint8Array();
    let aborted = false;
    return Promise.resolve({
      write: (chunk: Uint8Array | { type: "write"; position: number; data: Uint8Array }) => {
        if (this.failWrites) return Promise.reject(new Error("disk full"));
        const { position, data } = chunk instanceof Uint8Array ? { position: swap.length, data: chunk } : chunk;
        const out = new Uint8Array(Math.max(swap.length, position + data.length));
        out.set(swap);
        out.set(data, position);
        swap = out;
        return Promise.resolve();
      },
      close: () => {
        if (!aborted) {
          this.data = swap;
          this.modified = ++tick;
          this.generation += 1;
        }
        return Promise.resolve();
      },
      abort: () => {
        aborted = true;
        return Promise.resolve();
      },
    });
  }
}

function notFound(name: string): DOMException {
  return new DOMException(`${name} not found`, "NotFoundError");
}

export class FakeDir {
  readonly kind = "directory";
  readonly name: string;
  readonly children = new Map<string, Entry>();

  constructor(name = "") {
    this.name = name;
  }

  getDirectoryHandle(name: string, options?: { create?: boolean }): Promise<FakeDir> {
    const e = this.children.get(name);
    if (e instanceof FakeDir) return Promise.resolve(e);
    if (e) return Promise.reject(new DOMException("a file", "TypeMismatchError"));
    if (!options?.create) return Promise.reject(notFound(name));
    const d = new FakeDir(name);
    this.children.set(name, d);
    return Promise.resolve(d);
  }

  getFileHandle(name: string, options?: { create?: boolean }): Promise<FakeFile> {
    const e = this.children.get(name);
    if (e instanceof FakeFile) return Promise.resolve(e);
    if (e) return Promise.reject(new DOMException("a folder", "TypeMismatchError"));
    if (!options?.create) return Promise.reject(notFound(name));
    const f = new FakeFile(name);
    this.children.set(name, f);
    return Promise.resolve(f);
  }

  removeEntry(name: string, options?: { recursive?: boolean }): Promise<void> {
    const e = this.children.get(name);
    if (!e) return Promise.reject(notFound(name));
    // Like the browsers: a folder that holds anything goes only with `recursive`.
    if (e instanceof FakeDir && e.children.size > 0 && !options?.recursive) {
      return Promise.reject(new DOMException(`${name} is not empty`, "InvalidModificationError"));
    }
    this.children.delete(name);
    return Promise.resolve();
  }

  async *entries(): AsyncIterableIterator<[string, Entry]> {
    for (const pair of this.children) yield pair;
  }

  /** Test helper: the file at a path, if any. */
  at(path: string): FakeFile | undefined {
    let dir: FakeDir = this;
    const segments = path.split("/");
    const name = segments.pop() ?? "";
    for (const s of segments) {
      const next = dir.children.get(s);
      if (!(next instanceof FakeDir)) return undefined;
      dir = next;
    }
    const f = dir.children.get(name);
    return f instanceof FakeFile ? f : undefined;
  }
}
