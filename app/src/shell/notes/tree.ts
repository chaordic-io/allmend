// The notes tree's shape (06 "Notes tree"): the core's folder listing (`listFolders`) as rows to
// draw, with the folders a device keeps open and the filter typed above the tree. Pure: the
// component in ./NotesTree.tsx draws the rows and sends the writes to the core.
import type { FolderEntry, NotePath } from "../../core/types";
import { matchesWords } from "../commands";

/** One drawn row: a folder (with its disclosure) or a note, at its depth below the tree's root. */
export type TreeRow =
  | { readonly kind: "folder"; readonly path: string; readonly name: string; readonly depth: number; readonly expanded: boolean; readonly parent: string | null }
  | { readonly kind: "note"; readonly path: NotePath; readonly name: string; readonly depth: number; readonly parent: string | null };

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

/**
 * The rows to draw below `root` (the vault's root `""`, or a project's folder): folders first,
 * then notes, each in the core's order (folders alphabetical, notes by title). A folder's content
 * is drawn when it is expanded. With a filter, only notes whose title matches every word (ignoring
 * case and accents), folders whose name matches, and the folders above them are drawn, all open.
 */
export function treeRows(entries: readonly FolderEntry[], root: string, expanded: ReadonlySet<string>, filter: string, locale: string): TreeRow[] {
  const byPath = new Map(entries.map((e) => [e.path, e]));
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
      ((path !== root && matchesWords(entry.name, filter, locale)) || entry.notes.some((n) => matchesWords(n.title, filter, locale)) || entry.folders.some(matches));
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
      if (inside.has(child) || !byPath.has(child)) continue;
      if (filtering && !matches(child)) continue;
      const open = filtering || expanded.has(child);
      rows.push({ kind: "folder", path: child, name: byPath.get(child)?.name ?? fileStem(child), depth, expanded: open, parent });
      if (open) walk(child, depth + 1, child, inside);
    }
    for (const note of entry.notes) {
      if (filtering && !folderMatches && !matchesWords(note.title, filter, locale)) continue;
      rows.push({ kind: "note", path: note.path, name: note.title, depth, parent });
    }
  };
  walk(root, 0, null, new Set());
  return rows;
}

/** Every folder in the listing, the root first, for "Move to…". */
export function folderPaths(entries: readonly FolderEntry[]): string[] {
  return [...new Set(["", ...entries.map((e) => e.path)])].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

/** Where a move of `path` to `folder` would be refused before asking the core: into itself or where it is. */
export function canMove(kind: "folder" | "note", path: string, folder: string): boolean {
  if (parentOf(path) === folder) return false;
  return kind === "note" || !isWithin(folder, path);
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
