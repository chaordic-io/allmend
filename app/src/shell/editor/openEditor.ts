// The open note editor's "save what isn't saved yet", for a change to its note made elsewhere:
// the notes tree saves it before it renames, moves or deletes the note, so the editor's pending
// save never writes the old path again (E13).
import type { CoreError } from "../../core/errors";

/** Saves the editor's unsaved text; resolves to null when it is saved (or there was none). */
type Flush = () => Promise<CoreError | null>;

const editors = new Map<string, Flush>();
const keyOf = (vault: string, path: string) => JSON.stringify([vault, path]);

/** Registers the editor of `path` in `vault`; returns its unregistering. */
export function registerEditor(vault: string, path: string, flush: Flush): () => void {
  const key = keyOf(vault, path);
  editors.set(key, flush);
  return () => {
    if (editors.get(key) === flush) editors.delete(key);
  };
}

/** The notes of `vault` open in an editor now. */
export function openEditorPaths(vault: string): string[] {
  return [...editors.keys()].map((key) => JSON.parse(key) as [string, string]).filter(([v]) => v === vault).map(([, path]) => path);
}

/** Saves the editor of `path` if one is open; null when nothing is left unsaved. */
export function saveOpenEditor(vault: string, path: string): Promise<CoreError | null> {
  return editors.get(keyOf(vault, path))?.() ?? Promise.resolve(null);
}
