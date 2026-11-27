// Text a note's editor could not save when it was left (E13, R-3.6.20). The editor is gone by
// then, so the text is kept here, for the life of the page, and put back into the editor when the
// note is opened again; saving it then merges it with whatever changed meanwhile (R-3.10.6).
import type { ContentHash, NotePath, VaultId } from "../../core/types";

/** The text left unsaved, and the version of the note it was edited from. */
export interface Unsaved {
  readonly text: string;
  readonly expected: ContentHash;
}

const left = new Map<string, Unsaved>();

const keyOf = (vault: VaultId, path: NotePath) => `${vault}\u0000${path}`;

/** Keeps `unsaved` for the note, replacing what was kept for it before. */
export function keepUnsaved(vault: VaultId, path: NotePath, unsaved: Unsaved): void {
  left.set(keyOf(vault, path), unsaved);
}

/** The text left unsaved for the note, if any, which is then no longer kept. */
export function takeUnsaved(vault: VaultId, path: NotePath): Unsaved | undefined {
  const key = keyOf(vault, path);
  const unsaved = left.get(key);
  left.delete(key);
  return unsaved;
}
