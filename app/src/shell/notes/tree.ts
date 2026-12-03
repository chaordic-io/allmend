// SPDX-License-Identifier: AGPL-3.0-or-later
// The notes tree's shape (06 "Notes tree"): the core's folder listing (`listFolders`) as rows to
// draw, with the folders a device keeps open and the filter typed above the tree. Pure: the
// component in ./NotesTree.tsx draws the rows and sends the writes to the core.
import type { FileKind, FolderEntry, NotePath } from "../../core/types";
import { matchesWords } from "../commands";

/** One drawn row: a folder (with its disclosure) or a note, at its depth below the tree's root. */
export type TreeRow =
  | {
      readonly kind: "folder";
      readonly path: string;
      readonly name: string;
      readonly depth: number;
      readonly expanded: boolean;
      readonly parent: string | null;
      /** The folder's `index.md`, which a click on the folder opens; it has no row of its own. */
      readonly index: NotePath | null;
    }
  | { readonly kind: "note"; readonly path: NotePath; readonly name: string; readonly depth: number; readonly parent: string | null }
  /** A file that is not a note (R-3.6.62), shown by its file name with its extension. */
  | {
      readonly kind: "file";
      readonly path: NotePath;
      readonly name: string;
      readonly depth: number;
      readonly parent: string | null;
      readonly fileKind: FileKind;
      readonly size: number;
    };

/** How the tree compares shown names when it puts a folder's notes and files together: ignoring
 * case, as the core sorts each of them (R-3.10.14). */
const folded = (name: string) => name.normalize("NFC").toLowerCase();

/** The parent folder of a vault path (`""` for one at the root). */
export function parentOf(path: string): string {
  const at = path.lastIndexOf("/");
  return at < 0 ? "" : path.slice(0, at);
}

/** A path inside `folder` (`""` the root). */
export function joinPath(folder: string, name: string): string {
  return folder === "" ? name : `${folder}/${name}`;
}

/** The file name of a path, without `.md` for a note. */
export function fileStem(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  return name.toLowerCase().endsWith(".md") ? name.slice(0, -3) : name;
}

/** True when `path` is `folder` or inside it. */
export function isWithin(path: string, folder: string): boolean {
  return folder === "" || path === folder || path.startsWith(`${folder}/`);
}

/** A folder's `index.md` (the name matched ignoring ASCII case, as the core matches it). */
export function indexNote(entry: FolderEntry): NotePath | null {
  return entry.notes.find((n) => n.path.slice(n.path.lastIndexOf("/") + 1).toLowerCase() === "index.md")?.path ?? null;
}

/**
 * The rows to draw below `root` (the vault's root `""`, or a project's folder): folders first,
 * then notes and files together, each in the core's order (folders alphabetical, notes and files
 * by file name, R-3.6.62). A file is shown by its file name with its extension. A note is shown
 * by its file name without `.md`, not its title: the two change independently (R-3.6.41,
 * docs/decisions/2026-11-27-file-names-and-headings-change-independently.md). A folder's content
 * is drawn when it is expanded. With a filter, only notes whose shown name matches every word
 * (ignoring case and accents), folders whose name matches, and the folders above them are drawn,
 * all open. A folder's `index.md` is not drawn below it: a click on the folder opens it (R-3.6.41,
 * assumed 2026-11-27); the tree's own root has no row, so its `index.md` is drawn as a note.
 */
export function treeRows(entries: readonly FolderEntry[], root: string, expanded: ReadonlySet<string>, filter: string, locale: string): TreeRow[] {
  const byPath = new Map(entries.map((e) => [e.path, e]));
  /** The notes drawn as rows in a folder: all but its `index.md`, except at the root. */
  const shown = (entry: FolderEntry) => {
    const index = entry.path === root ? null : indexNote(entry);
    return entry.notes.filter((n) => n.path !== index);
  };
  const filtering = filter.trim() !== "";
  const rows: TreeRow[] = [];
  // With a filter: does the folder, or anything below it, match?
  const memo = new Map<string, boolean>();
  const matches = (path: string): boolean => {
    const known = memo.get(path);
    if (known !== undefined) return known;
    const entry = byPath.get(path);
    const found =
      entry !== undefined &&
      ((path !== root && matchesWords(entry.name, filter, locale)) ||
        shown(entry).some((n) => matchesWords(fileStem(n.path), filter, locale)) ||
        entry.files.some((file) => matchesWords(file.name, filter, locale)) ||
        entry.folders.some(matches));
    memo.set(path, found);
    return found;
  };
  const walk = (path: string, depth: number, parent: string | null, seen: ReadonlySet<string>) => {
    const entry = byPath.get(path);
    if (entry === undefined) return;
    // The core lists a tree; a folder listed below itself is drawn once.
    const inside = new Set(seen).add(path);
    const folderMatches = filtering && path !== root && matchesWords(entry.name, filter, locale);
    for (const child of entry.folders) {
      const childEntry = byPath.get(child);
      if (inside.has(child) || childEntry === undefined) continue;
      if (filtering && !matches(child)) continue;
      const open = filtering || expanded.has(child);
      rows.push({ kind: "folder", path: child, name: childEntry.name, depth, expanded: open, parent, index: indexNote(childEntry) });
      if (open) walk(child, depth + 1, child, inside);
    }
    // Notes and files together by shown name (R-3.6.62, assumed 2026-11-28), each list already
    // in the core's order: merged, notes first on a tie.
    const notes: TreeRow[] = shown(entry).map((note) => ({ kind: "note", path: note.path, name: fileStem(note.path), depth, parent }));
    const files: TreeRow[] = entry.files.map((file) => ({ kind: "file", path: file.path, name: file.name, depth, parent, fileKind: file.kind, size: file.size }));
    let n = 0;
    let f = 0;
    while (n < notes.length || f < files.length) {
      const note = notes[n];
      const file = files[f];
      const takeNote = file === undefined || (note !== undefined && folded(note.name) <= folded(file.name));
      const row = takeNote ? note : file;
      if (takeNote) n += 1;
      else f += 1;
      if (row === undefined) continue;
      if (filtering && !folderMatches && !matchesWords(row.name, filter, locale)) continue;
      rows.push(row);
    }
  };
  walk(root, 0, null, new Set());
  return rows;
}

/**
 * The listing without the folders in `hidden` and everything in them (R-3.6.60: the project
 * folders of done and archived projects, unless the Notes menu shows them). Plain folders, and the
 * tree's own root, always stay.
 */
export function withoutFolders(entries: readonly FolderEntry[], hidden: ReadonlySet<string>, root = ""): FolderEntry[] {
  if (hidden.size === 0) return [...entries];
  const gone = (path: string) => path !== root && [...hidden].some((folder) => folder !== "" && isWithin(path, folder));
  return entries.filter((e) => !gone(e.path)).map((e) => (e.folders.some(gone) ? { ...e, folders: e.folders.filter((f) => !gone(f)) } : e));
}

/** Every folder in the listing, the root first, for "Move to…". */
export function folderPaths(entries: readonly FolderEntry[]): string[] {
  return [...new Set(["", ...entries.map((e) => e.path)])].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

/** Where a move of `path` to `folder` would be refused before asking the core: into itself or where it is. */
export function canMove(kind: "folder" | "note" | "file", path: string, folder: string): boolean {
  if (parentOf(path) === folder) return false;
  return kind !== "folder" || !isWithin(folder, path);
}

// The folders a device keeps open, per vault and tree (R-3.6.x "Notes tree"): in localStorage,
// which may be missing or refuse (a private window); the tree then starts closed.
const KEY = "notes-tree-open";

export function loadExpanded(id: string): Set<string> {
  try {
    const raw = window.localStorage.getItem(`${KEY}:${id}`);
    const value: unknown = raw === null ? [] : JSON.parse(raw);
    return new Set(Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : []);
  } catch {
    return new Set();
  }
}

export function saveExpanded(id: string, open: ReadonlySet<string>): void {
  try {
    window.localStorage.setItem(`${KEY}:${id}`, JSON.stringify([...open].sort()));
  } catch {
    // Not kept on this device; the tree still works.
  }
}

/** A folder renamed or moved: the open folders below it stay open under the new path. */
export function renameExpanded(open: ReadonlySet<string>, from: string, to: string): Set<string> {
  return new Set([...open].map((p) => (isWithin(p, from) && from !== "" ? `${to}${p.slice(from.length)}` : p)));
}
