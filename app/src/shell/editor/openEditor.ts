// SPDX-License-Identifier: AGPL-3.0-or-later
// The open note editor's "save what isn't saved yet", for a change to its note made elsewhere:
// the notes tree saves it before it renames, moves or deletes the note, so the editor's pending
// save never writes the old path again (E13).
import type { CoreError } from "../../core/errors";
import type { NotePath, VaultId } from "../../core/types";
import { saveKeptNote, saveUnsaved } from "./unsaved";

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

/**
 * Saves the editor of `path` if one is open, and the text a closed editor of it could not save
 * (./unsaved.ts); null when nothing is left unsaved.
 */
export async function saveOpenEditor(vault: string, path: string): Promise<CoreError | null> {
  const unsaved = (await editors.get(keyOf(vault, path))?.()) ?? null;
  return unsaved ?? saveKeptNote(vault as VaultId, path as NotePath);
}

/** The last saves of editors just closed (./sharedNote.ts `leave`), while they run: each resolves to whether it reached the core. */
const leaving = new Set<Promise<boolean>>();

/** Tracks an editor's last save, made as it closed, until it settles. */
export function trackLeaving(save: Promise<boolean>): void {
  leaving.add(save);
  const done = () => {
    leaving.delete(save);
  };
  save.then(done, done);
}

/**
 * Saves every open editor's unsaved text, waits for the last saves of editors just closed, then
 * tries again the text closed editors could not save (./unsaved.ts), before the window closes
 * (E13: never lose an edit). Resolves to whether all of it reached the core; when not, the window
 * stays open, an open editor showing why its text isn't saved, a closed one's toast saying so.
 */
export async function saveOpenEditors(): Promise<boolean> {
  const saves = [
    ...[...editors.values()].map(async (flush) => (await flush().catch(() => "failed" as const)) === null),
    ...[...leaving].map((save) => save.catch(() => false)),
  ];
  const saved = (await Promise.all(saves)).every(Boolean);
  // After the closing saves: one that failed has kept its text by now.
  return (await saveUnsaved()) && saved;
}
