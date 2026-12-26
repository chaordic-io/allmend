// SPDX-License-Identifier: AGPL-3.0-or-later
// The fake core's folders (test-only): what `listFolders` answers and what the notes, folder and
// project ops do to it, as session::api describes them. It moves paths around; it never parses
// markdown (E12). A name is used as given (the real core makes it portable).
import { CoreError } from "../core/errors";
import type { FileKind, FileSummary, FolderEntry, NotePath, NoteSummary, Op, ProjectSummary, VaultId } from "../core/types";
import { parentOf } from "../shell/notes/tree";

export interface FolderState {
  /** What `listFolders` lists. */
  folders: FolderEntry[];
  projects: ProjectSummary[];
  /** Folders `listFolders` leaves out without a root: views/ and attachments. */
  hiddenFolders: string[];
  /** What `listViews` lists; `create_view` adds to it (R-3.10.23). */
  views: NoteSummary[];
  /** Vault files that are not notes, by path: each folder's `files` (R-3.10.14) and the file ops' subject. */
  files: Record<string, Uint8Array>;
  /** Which notes link to each file, by its path; a file op carries the entry along. */
  linkedFrom: Record<string, NotePath[]>;
}

const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
/** A folder's name; the root is named after its vault (R-3.10.14), here the vault's id. */
const folderName = (vault: VaultId, path: string) => (path === "" ? vault : nameOf(path));
const join = (folder: string, name: string) => (folder === "" ? name : `${folder}/${name}`);
const under = (path: string, folder: string) => folder === "" || path === folder || path.startsWith(`${folder}/`);
const byPath = (a: { path: string }, b: { path: string }) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0);

/** A folder entry from its path and its notes (test data): a file name without `.md`, or `[file name, title]`. */
export function folder(vault: VaultId, path: string, notes: readonly (string | readonly [string, string])[] = [], folders: readonly string[] = []): FolderEntry {
  return {
    vault,
    path,
    name: folderName(vault, path),
    folders: [...folders],
    notes: notes.map((n) => {
      const [file, title] = typeof n === "string" ? [n, n] : n;
      return { vault, path: join(path, `${file}.md`) as NotePath, title };
    }),
    files: [],
  };
}

const IMAGES = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp", "ico", "heic", "heif"];

/** A file's kind by extension, as session `file_kind` gives it (R-3.10.14). */
function kindOf(path: string): FileKind {
  const name = nameOf(path);
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
  return ext === "pdf" ? "pdf" : IMAGES.includes(ext) ? "image" : "other";
}

/** The folders as the core lists them: each with its files (`state.files`), and every folder
 * holding a file in the tree, hidden ones (a segment starting with `.`) left out (R-3.10.14). */
export function listFolders(state: FolderState, vault: VaultId, root: string | undefined): FolderEntry[] {
  const shown = (path: string) => (root === undefined ? !state.hiddenFolders.some((h) => under(path, h)) : under(path, root));
  const byFolder = new Map<string, FolderEntry>();
  for (const f of state.folders) if (f.vault === vault) byFolder.set(f.path, { ...f, files: [] });
  const ensure = (path: string): FolderEntry => {
    const found = byFolder.get(path);
    if (found !== undefined) return found;
    const made: FolderEntry = { vault, path, name: folderName(vault, path), folders: [], notes: [], files: [] };
    byFolder.set(path, made);
    if (path !== "") {
      const parent = ensure(parentOf(path));
      byFolder.set(parent.path, { ...parent, folders: [...parent.folders, path].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase())) });
    }
    return made;
  };
  for (const [path, bytes] of Object.entries(state.files)) {
    if (path.split("/").some((s) => s.startsWith("."))) continue;
    const at = ensure(parentOf(path));
    const file: FileSummary = { path: path as NotePath, name: nameOf(path), kind: kindOf(path), size: bytes.length };
    byFolder.set(at.path, { ...at, files: [...at.files, file].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())) });
  }
  return [...byFolder.values()]
    .filter((f) => shown(f.path))
    .map((f) => (root === undefined ? { ...f, folders: f.folders.filter((c) => !state.hiddenFolders.includes(c)) } : f))
    .sort(byPath);
}

/** `record` without the entry for `key`. */
const without = <T>(record: Record<string, T>, key: string): Record<string, T> => Object.fromEntries(Object.entries(record).filter(([k]) => k !== key));

/** Whether `path` is taken by a note or a file, letter case ignored. */
function taken(state: FolderState, vault: VaultId, path: string): boolean {
  const key = path.toLowerCase();
  return Object.keys(state.files).some((p) => p.toLowerCase() === key) || state.folders.some((f) => f.vault === vault && f.notes.some((n) => n.path.toLowerCase() === key));
}

/** Moves the file `from` to `to`, as session `rename_file`/`move_file` do (R-3.10.25): a taken
 * target is `conflict`; the links the core would rewrite follow it (`linkedFrom`). */
function moveFile(state: FolderState, vault: VaultId, from: string, to: string): void {
  const bytes = state.files[from];
  if (bytes === undefined) throw new CoreError("notFound", `no file ${from}`);
  if (to.toLowerCase().endsWith(".md")) throw new CoreError("invalid", "a file never becomes a note", "name");
  if (to !== from && to.toLowerCase() !== from.toLowerCase() && taken(state, vault, to)) throw new CoreError("conflict", `${to} already exists`);
  state.files = { ...without(state.files, from), [to]: bytes };
  const links = state.linkedFrom[from];
  if (links !== undefined) state.linkedFrom = { ...without(state.linkedFrom, from), [to]: links };
}

/** Adds a file to a folder as session `add_file` does (R-3.10.26): a taken name is `conflict`. */
export function addFile(state: FolderState, vault: VaultId, folder: string, name: string, bytes: Uint8Array): NotePath {
  if (name.toLowerCase().endsWith(".md")) throw new CoreError("invalid", "notes are made as notes", "file_name");
  // As session/file_ops.rs: a hidden name is refused with the same field.
  if (name.startsWith(".")) throw new CoreError("invalid", "starts with a dot, which would hide the file", "file_name");
  const path = join(folder, name);
  if (taken(state, vault, path)) throw new CoreError("conflict", `${path} already exists`);
  state.files = { ...state.files, [path]: bytes.slice() };
  return path as NotePath;
}

function entry(state: FolderState, vault: VaultId, path: string): FolderEntry {
  const found = state.folders.find((f) => f.vault === vault && f.path === path);
  if (found !== undefined) return found;
  const made: FolderEntry = { vault, path, name: folderName(vault, path), folders: [], notes: [], files: [] };
  state.folders.push(made);
  if (path !== "") {
    const parent = entry(state, vault, parentOf(path));
    replace(state, { ...parent, folders: [...parent.folders, path].sort() });
  }
  return made;
}

function replace(state: FolderState, next: FolderEntry): void {
  state.folders = state.folders.map((f) => (f.vault === next.vault && f.path === next.path ? next : f));
}

function addNote(state: FolderState, vault: VaultId, path: NotePath, title: string): void {
  const f = entry(state, vault, parentOf(path));
  if (f.notes.some((n) => n.path === path)) throw new CoreError("conflict", `${path} exists`);
  // By file name, as the tree shows them (R-3.6.41).
  const notes: NoteSummary[] = [...f.notes, { vault, path, title }].sort((a, b) => nameOf(a.path).localeCompare(nameOf(b.path)));
  replace(state, { ...entry(state, vault, parentOf(path)), notes });
}

function removeNote(state: FolderState, vault: VaultId, path: string): NoteSummary {
  const f = state.folders.find((e) => e.vault === vault && e.notes.some((n) => n.path === path));
  const note = f?.notes.find((n) => n.path === path);
  if (f === undefined || note === undefined) throw new CoreError("notFound", `${path} is not a note`);
  replace(state, { ...f, notes: f.notes.filter((n) => n.path !== path) });
  return note;
}

function removeFolder(state: FolderState, vault: VaultId, path: string): FolderEntry[] {
  const gone = state.folders.filter((f) => f.vault === vault && under(f.path, path) && path !== "");
  if (gone.length === 0) throw new CoreError("notFound", `${path} is not a folder`);
  state.folders = state.folders.filter((f) => !gone.includes(f));
  const parent = state.folders.find((f) => f.vault === vault && f.path === parentOf(path));
  if (parent !== undefined) replace(state, { ...parent, folders: parent.folders.filter((c) => c !== path) });
  return gone;
}

const moved = (path: string, from: string, to: string) => `${to}${path.slice(from.length)}`;

/** Applies one notes, folder or project op; null for any other op. `files` holds the path each
 * change wrote, in the same order as `changes` (for a rename, the new path, as session::api's
 * `ApplyResult.files` does). */
export function applyFolderOp(state: FolderState, vault: VaultId, op: Op, change: () => string): { created: NotePath | null; changes: string[]; files: NotePath[] } | null {
  if (op.kind === "create_project") {
      // In the folder asked for, the vault's root by default, marked (R-3.3.58, R-3.6.43).
      const folderPath = join(op.folder, op.name);
      if (state.folders.some((f) => f.vault === vault && f.path === folderPath) || state.projects.some((p) => p.vault === vault && p.title === op.name))
        throw new CoreError("invalid", `${op.name} exists`, "name");
      const index = `${folderPath}/index.md` as NotePath;
      addNote(state, vault, index, op.name);
      state.projects.push({ vault, key: op.key ?? op.name.toLowerCase().replace(/\s+/g, "-"), title: op.name, path: index, open_tasks: 0, status: "active", folder: folderPath, index });
      return { created: index, changes: [change()], files: [index] };
    }
  if (op.kind === "mark_project" || op.kind === "unmark_project") {
      // R-3.10.22: the marker in the folder's index.md, which Mark creates when missing.
      const f = state.folders.find((e) => e.vault === vault && e.path === op.folder);
      if (f === undefined || op.folder === "") throw new CoreError(f === undefined ? "notFound" : "invalid", `${op.folder} is not a folder`);
      const isProject = state.projects.some((p) => p.vault === vault && p.folder === op.folder);
      if (isProject === (op.kind === "mark_project")) throw new CoreError("invalid", `${op.folder} ${isProject ? "is a project already" : "is not a project"}`);
      const index = `${op.folder}/index.md` as NotePath;
      if (op.kind === "unmark_project") {
        state.projects = state.projects.filter((p) => !(p.vault === vault && p.folder === op.folder));
        return { created: null, changes: [change()], files: [index] };
      }
      const created = f.notes.some((n) => n.path === index) ? null : index;
      if (created !== null) addNote(state, vault, created, f.name);
      state.projects.push({ vault, key: f.name.toLowerCase().replace(/\s+/g, "-"), title: f.name, path: index, open_tasks: 0, status: "active", folder: op.folder, index });
      return { created, changes: [change()], files: [index] };
    }
  if (op.kind === "create_view") {
    // R-3.10.23: `views/<name>.md`; a taken name (letter case ignored) is `conflict`. The fake
    // checks no query: a test that wants it refused uses `failNext`.
    if (op.name.trim() === "") throw new CoreError("invalid", "a view needs a name", "name");
    const path = `views/${op.name.trim()}.md` as NotePath;
    if (state.views.some((v) => v.vault === vault && v.path.toLowerCase() === path.toLowerCase())) throw new CoreError("conflict", `${path} exists`);
    state.views = [...state.views, { vault, path, title: op.name.trim() }].sort(byPath);
    return { created: path, changes: [change()], files: [path] };
  }
  // `create_procedure` names its note as `create_note` does (R-3.1.90); the fake writes no example.
  if (op.kind === "create_note" || op.kind === "create_procedure") {
      let path = join(op.folder, `${op.name}.md`);
      for (let n = 2; state.folders.some((f) => f.vault === vault && f.notes.some((x) => x.path === path)); n += 1) path = join(op.folder, `${op.name} ${String(n)}.md`);
      addNote(state, vault, path as NotePath, nameOf(path).replace(/\.md$/, ""));
      return { created: path as NotePath, changes: [change()], files: [path as NotePath] };
    }
  if (op.kind === "create_folder") {
      if (state.folders.some((f) => f.vault === vault && f.path === op.path)) throw new CoreError("invalid", `${op.path} exists`, "path");
      const index = `${op.path}/index.md` as NotePath;
      addNote(state, vault, index, nameOf(op.path));
      return { created: index, changes: [change()], files: [index] };
    }
  if (op.kind === "rename_note" || op.kind === "rename_note_as") {
      const to = (op.kind === "rename_note" ? op.to : join(parentOf(op.path), `${op.name}.md`)) as NotePath;
      const note = removeNote(state, vault, op.path);
      // R-3.1.7: the title is the note's `# ` heading, which neither rename touches (R-3.6.42,
      // docs/decisions/2026-11-27-file-names-and-headings-change-independently.md).
      addNote(state, vault, to, note.title);
      return { created: to, changes: [change()], files: [to] };
    }
  if (op.kind === "move_note") {
      const note = removeNote(state, vault, op.path);
      const to = join(op.folder, nameOf(op.path)) as NotePath;
      addNote(state, vault, to, note.title);
      return { created: to, changes: [change()], files: [to] };
    }
  if (op.kind === "rename_folder" || op.kind === "rename_folder_as") {
      const to = op.kind === "rename_folder" ? op.to : join(parentOf(op.from), op.name);
      if (state.folders.some((f) => f.vault === vault && f.path === to)) throw new CoreError("invalid", `${to} exists`, "to");
      const gone = removeFolder(state, vault, op.from);
      for (const f of gone) {
        const path = moved(f.path, op.from, to);
        entry(state, vault, path);
        for (const n of f.notes) addNote(state, vault, moved(n.path, op.from, to) as NotePath, n.title);
      }
      const files = gone.flatMap((f) => f.notes.map((n) => moved(n.path, op.from, to) as NotePath));
      // A project in the folder goes with it, its key kept (R-3.10.16): the core writes the key
      // into its index.md first, so the project is renamed, not lost.
      state.projects = state.projects.map((p) =>
        p.vault === vault && under(p.folder, op.from) ? { ...p, folder: moved(p.folder, op.from, to), path: moved(p.path, op.from, to) as NotePath, index: p.index === null ? null : (moved(p.index, op.from, to) as NotePath) } : p,
      );
      return { created: op.kind === "rename_folder" ? null : (to as NotePath), changes: files.map(() => change()), files };
    }
  if (op.kind === "rename_file" || op.kind === "move_file") {
    const to = op.kind === "rename_file" ? join(parentOf(op.path), op.name) : join(op.folder, nameOf(op.path));
    if (to === op.path) return { created: to as NotePath, changes: [], files: [] };
    moveFile(state, vault, op.path, to);
    return { created: to as NotePath, changes: [change()], files: [to as NotePath] };
  }
  if (op.kind === "delete_file") {
    if (state.files[op.path] === undefined) throw new CoreError("notFound", `no file ${op.path}`);
    state.files = without(state.files, op.path);
    return { created: null, changes: [change()], files: [op.path] };
  }
  if (op.kind === "delete_note") {
    removeNote(state, vault, op.path);
    return { created: null, changes: [change()], files: [op.path] };
  }
  if (op.kind === "delete_folder") {
      const gone = removeFolder(state, vault, op.path);
      const files = gone.flatMap((f) => f.notes.map((n) => n.path));
      return { created: null, changes: files.map(() => change()), files };
    }
  return null;
}
