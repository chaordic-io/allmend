// The browser storage a vault lives in (docs/SPEC.md 3.12, R-3.12.1): one interface, implemented
// over a directory handle. In Chromium-based browsers the handle is a folder the user picked
// (File System Access API); everywhere else it is the origin's private file system (OPFS). Both
// are `FileSystemDirectoryHandle`s, so one implementation serves both.
//
// Paths are vault paths: relative, `/`-separated. The adapter does no format logic (E12); the
// core decides what to write, and checks notes before overwriting them (R-3.12.2).

/** A file in a listing. `modified` is milliseconds since 1970. */
export interface StoredFile {
  readonly path: string;
  readonly size: number;
  readonly modified: number;
}

/** What `vault-wasm` needs from the browser storage (`VaultStorageLike` in its .d.ts). */
export interface VaultStorage {
  /** Every file, recursively, with its size and modification time. */
  list(): Promise<StoredFile[]>;
  /** A file's bytes, or null when it does not exist. */
  read(path: string): Promise<Uint8Array | null>;
  /** Replaces (or creates) a file, creating folders as needed. */
  write(path: string, data: Uint8Array): Promise<void>;
  /** Appends to a file (creating it). */
  append(path: string, data: Uint8Array): Promise<void>;
  /** Renames a file; fails when the target exists. */
  rename(from: string, to: string): Promise<void>;
  /** Removes a file; fails when it does not exist. */
  remove(path: string): Promise<void>;
  /** Takes the vault's write lock; resolves to the function that releases it. */
  acquire(): Promise<() => Promise<void>>;
}

/** Why a storage call failed, with the path. */
export class StorageError extends Error {
  readonly path: string;

  constructor(message: string, path: string) {
    super(`${message}: ${path}`);
    this.name = "StorageError";
    this.path = path;
  }
}

function parts(path: string): { folders: string[]; name: string } {
  const segments = path.split("/");
  const name = segments.pop() ?? "";
  if (name === "" || segments.some((s) => s === "" || s === "." || s === "..")) {
    throw new StorageError("not a vault path", path);
  }
  return { folders: segments, name };
}

function isNotFound(e: unknown): boolean {
  return e instanceof DOMException && (e.name === "NotFoundError" || e.name === "TypeMismatchError");
}

/** A lock shared by every tab of this origin when the Web Locks API exists, else per page. */
export type Locker = (name: string) => Promise<() => Promise<void>>;

/** The Web Locks API (`navigator.locks`): held until the returned release is called. */
export function webLocker(locks: LockManager): Locker {
  return (name) =>
    new Promise((granted, refused) => {
      locks
        .request(name, () => new Promise<void>((done) => granted(async () => done())))
        .catch(refused);
    });
}

/** A lock within this page only, for browsers without Web Locks. */
export function pageLocker(): Locker {
  const tails = new Map<string, Promise<void>>();
  return async (name) => {
    const before = tails.get(name) ?? Promise.resolve();
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    tails.set(name, before.then(() => held));
    await before;
    return async () => release();
  };
}

/** The best lock this browser offers. */
export function defaultLocker(): Locker {
  const locks = (globalThis.navigator as Navigator | undefined)?.locks;
  return locks ? webLocker(locks) : pageLocker();
}

/** A `VaultStorage` over a directory handle: a picked folder or OPFS. */
export class DirectoryStorage implements VaultStorage {
  private readonly root: FileSystemDirectoryHandle;
  private readonly lockName: string;
  private readonly locker: Locker;

  /** `lockName` names the vault's lock across tabs (use the vault id). */
  constructor(root: FileSystemDirectoryHandle, lockName: string, locker: Locker = defaultLocker()) {
    this.root = root;
    this.lockName = `vault:${lockName}`;
    this.locker = locker;
  }

  /** The folder's own name, as the user sees it. */
  get name(): string {
    return this.root.name;
  }

  private async folder(folders: readonly string[], create: boolean): Promise<FileSystemDirectoryHandle | null> {
    let dir = this.root;
    for (const f of folders) {
      try {
        dir = await dir.getDirectoryHandle(f, { create });
      } catch (e) {
        if (!create && isNotFound(e)) return null;
        throw e;
      }
    }
    return dir;
  }

  private async file(path: string, create: boolean): Promise<FileSystemFileHandle | null> {
    const { folders, name } = parts(path);
    const dir = await this.folder(folders, create);
    if (!dir) return null;
    try {
      return await dir.getFileHandle(name, { create });
    } catch (e) {
      if (!create && isNotFound(e)) return null;
      throw e;
    }
  }

  async list(): Promise<StoredFile[]> {
    const out: StoredFile[] = [];
    // Each folder's files are stat'ed together and sub-folders walked together, not one call
    // after another: refresh lists the vault every few seconds, and the browser's calls are
    // slow one by one (R-3.2.28: 10,000 notes).
    const walk = async (dir: FileSystemDirectoryHandle, prefix: string): Promise<void> => {
      const files: [string, FileSystemFileHandle][] = [];
      const folders: [string, FileSystemDirectoryHandle][] = [];
      for await (const [name, handle] of dir.entries()) {
        if (handle.kind === "directory") folders.push([prefix + name, handle as FileSystemDirectoryHandle]);
        else files.push([prefix + name, handle as FileSystemFileHandle]);
      }
      const stats = await Promise.all(files.map(async ([path, handle]) => {
        const file = await handle.getFile();
        return { path, size: file.size, modified: file.lastModified };
      }));
      out.push(...stats);
      await Promise.all(folders.map(([path, handle]) => walk(handle, `${path}/`)));
    };
    await walk(this.root, "");
    return out.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  }

  async read(path: string): Promise<Uint8Array | null> {
    const handle = await this.file(path, false);
    if (!handle) return null;
    return new Uint8Array(await (await handle.getFile()).arrayBuffer());
  }

  async write(path: string, data: Uint8Array): Promise<void> {
    const handle = await this.file(path, true);
    if (!handle) throw new StorageError("cannot create", path);
    // createWritable writes to a swap file and replaces the file on close (atomic per file).
    const out = await handle.createWritable({ keepExistingData: false });
    try {
      await out.write(data as Uint8Array<ArrayBuffer>);
      await out.close();
    } catch (e) {
      await out.abort();
      throw e;
    }
  }

  async append(path: string, data: Uint8Array): Promise<void> {
    const handle = await this.file(path, true);
    if (!handle) throw new StorageError("cannot create", path);
    const size = (await handle.getFile()).size;
    const out = await handle.createWritable({ keepExistingData: true });
    try {
      await out.write({ type: "write", position: size, data: data as Uint8Array<ArrayBuffer> });
      await out.close();
    } catch (e) {
      await out.abort();
      throw e;
    }
  }

  async rename(from: string, to: string): Promise<void> {
    if ((await this.file(to, false)) !== null) throw new StorageError("already exists", to);
    const data = await this.read(from);
    if (data === null) throw new StorageError("does not exist", from);
    // No portable move between folders: copy, then remove (the copy is complete first).
    await this.write(to, data);
    await this.remove(from);
  }

  async remove(path: string): Promise<void> {
    const { folders, name } = parts(path);
    const dir = await this.folder(folders, false);
    if (!dir || (await this.file(path, false)) === null) throw new StorageError("does not exist", path);
    await dir.removeEntry(name);
  }

  acquire(): Promise<() => Promise<void>> {
    return this.locker(this.lockName);
  }
}

/** A `VaultStorage` in memory: for tests and for a vault that is not stored. */
export class MemoryStorage implements VaultStorage {
  readonly files = new Map<string, { data: Uint8Array; modified: number }>();
  private readonly locker: Locker = pageLocker();
  private clock = 0;

  private touch(path: string, data: Uint8Array): void {
    parts(path);
    this.clock += 1;
    this.files.set(path, { data, modified: this.clock });
  }

  async list(): Promise<StoredFile[]> {
    return [...this.files.entries()]
      .map(([path, f]) => ({ path, size: f.data.length, modified: f.modified }))
      .sort((a, b) => (a.path < b.path ? -1 : 1));
  }

  async read(path: string): Promise<Uint8Array | null> {
    return this.files.get(path)?.data.slice() ?? null;
  }

  async write(path: string, data: Uint8Array): Promise<void> {
    this.touch(path, data.slice());
  }

  async append(path: string, data: Uint8Array): Promise<void> {
    const old = this.files.get(path)?.data ?? new Uint8Array();
    const both = new Uint8Array(old.length + data.length);
    both.set(old);
    both.set(data, old.length);
    this.touch(path, both);
  }

  async rename(from: string, to: string): Promise<void> {
    const f = this.files.get(from);
    if (!f) throw new StorageError("does not exist", from);
    if (this.files.has(to)) throw new StorageError("already exists", to);
    this.files.delete(from);
    this.touch(to, f.data);
  }

  async remove(path: string): Promise<void> {
    if (!this.files.delete(path)) throw new StorageError("does not exist", path);
  }

  acquire(): Promise<() => Promise<void>> {
    return this.locker("memory");
  }
}

/** Whether this browser can open a folder the user picks (File System Access API). */
export function canPickFolder(): boolean {
  return typeof (globalThis as { showDirectoryPicker?: unknown }).showDirectoryPicker === "function";
}

/** Asks the user for a folder and for read/write permission on it (Chromium-based browsers). */
export async function pickFolder(id: string): Promise<DirectoryStorage> {
  const picker = (globalThis as unknown as { showDirectoryPicker: (o: object) => Promise<FileSystemDirectoryHandle> })
    .showDirectoryPicker;
  const handle = await picker({ id, mode: "readwrite" });
  return new DirectoryStorage(handle, id);
}

/** Where a folder keeps the id this device's browser knows it by: device-local, never synced. */
export const FOLDER_ID_PATH = ".vault/local/web-folder-id";

/**
 * The id this browser knows a picked folder by (R-3.12.6): read from the folder, or made and
 * written there on first use. It keys the folder's write-ahead copy, so two folders never share
 * one, and the same folder finds its own again on the next visit, whatever order folders are
 * picked in.
 */
export async function folderIdOf(storage: VaultStorage, make: () => string = () => crypto.randomUUID()): Promise<string> {
  const stored = await storage.read(FOLDER_ID_PATH);
  const known = stored === null ? "" : new TextDecoder().decode(stored).trim();
  if (known !== "") return known;
  const id = make();
  await storage.write(FOLDER_ID_PATH, new TextEncoder().encode(`${id}\n`));
  return id;
}

/** The folder at the OPFS root that `canKeepFiles` writes to and removes again. */
const PROBE = "vault-probe";

/**
 * Whether the origin's private file system can keep a file (R-3.12.7). A private window may refuse
 * it (Safari does), and then the browser's own storage can't hold a vault. Creates, writes and
 * removes a probe file the way `DirectoryStorage` writes; any failure means no.
 */
export async function canKeepFiles(
  storage: Pick<StorageManager, "getDirectory"> | null = (globalThis.navigator.storage as StorageManager | undefined) ?? null,
): Promise<boolean> {
  if (typeof storage?.getDirectory !== "function") return false;
  try {
    const root = await storage.getDirectory();
    const dir = await root.getDirectoryHandle(PROBE, { create: true });
    const file = await dir.getFileHandle("probe", { create: true });
    const out = await file.createWritable({ keepExistingData: false });
    await out.write(new Uint8Array([1]));
    await out.close();
    await root.removeEntry(PROBE, { recursive: true });
    return true;
  } catch {
    return false;
  }
}

/** The vault `id` in the origin's private file system (OPFS), in a folder of its own. */
export async function openOpfs(id: string): Promise<DirectoryStorage> {
  const root = await navigator.storage.getDirectory();
  const dir = await root.getDirectoryHandle(`vault-${id}`, { create: true });
  return new DirectoryStorage(dir, id);
}
