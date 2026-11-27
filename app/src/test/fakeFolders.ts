// The fake core's folders (test-only): what `listFolders` answers and what the notes, folder and
// project ops do to it, as session::api describes them. It moves paths around; it never parses
// markdown (E12). A name is used as given (the real core makes it portable).
import { CoreError } from "../core/errors";
import type { FolderEntry, NotePath, NoteSummary, Op, ProjectSummary, VaultId } from "../core/types";

export interface FolderState {
  /** What `listFolders` lists. */
  folders: FolderEntry[];
  projects: ProjectSummary[];
  /** Folders `listFolders` leaves out without a root: the projects folder, views/, attachments. */
  hiddenFolders: string[];
}

const parentOf = (path: string) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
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
  };
}

export function listFolders(state: FolderState, vault: VaultId, root: string | undefined): FolderEntry[] {
  return state.folders
    .filter((f) => f.vault === vault)
    .filter((f) => (root === undefined ? !state.hiddenFolders.some((h) => under(f.path, h)) : under(f.path, root)))
    .map((f) => (root === undefined ? { ...f, folders: f.folders.filter((c) => !state.hiddenFolders.includes(c)) } : f))
    .sort(byPath);
}

function entry(state: FolderState, vault: VaultId, path: string): FolderEntry {
  const found = state.folders.find((f) => f.vault === vault && f.path === path);
  if (found !== undefined) return found;
  const made: FolderEntry = { vault, path, name: folderName(vault, path), folders: [], notes: [] };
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
  const notes: NoteSummary[] = [...f.notes, { vault, path, title }].sort((a, b) => a.title.localeCompare(b.title));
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
      const folderPath = `projects/${op.name}`;
      if (state.folders.some((f) => f.vault === vault && f.path === folderPath) || state.projects.some((p) => p.vault === vault && p.title === op.name))
        throw new CoreError("invalid", `${op.name} exists`, "name");
      const index = `${folderPath}/index.md` as NotePath;
      addNote(state, vault, index, op.name);
      state.projects.push({ vault, key: op.name.toLowerCase().replace(/\s+/g, "-"), title: op.name, path: index, open_tasks: 0, folder: folderPath, index });
      return { created: index, changes: [change()], files: [index] };
    }
  if (op.kind === "create_note") {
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
      // R-3.1.7: the title is the note's `# ` heading, which `rename_note` leaves alone;
      // `rename_note_as` rewrites it to the typed name (R-3.6.42; every note here has one).
      addNote(state, vault, to, op.kind === "rename_note_as" && op.name.trim() !== "" ? op.name.trim() : note.title);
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
      return { created: op.kind === "rename_folder" ? null : (to as NotePath), changes: files.map(() => change()), files };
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
