// SPDX-License-Identifier: AGPL-3.0-or-later
// Text a note's editor could not save when it was left (E13, R-3.6.20). The editor is gone by
// then, so the text is kept here, for the life of the page, and put back into the editor when the
// note is opened again; saving it then merges it with whatever changed meanwhile (R-3.10.6).
// Before the window closes, every kept text is tried once more (`saveUnsaved`); before the notes
// tree renames, moves or deletes a note, or its vault closes, its kept text is (`saveKeptNote`,
// `saveKeptVault`), so it is never written to a path the note has left, nor kept for a vault gone.
import { toCoreError, type CoreError } from "../../core/errors";
import type { ContentHash, NotePath, VaultId } from "../../core/types";

/** The text left unsaved, and the version of the note it was edited from. */
export interface Unsaved {
  readonly text: string;
  readonly expected: ContentHash;
}

/**
 * Writes kept text through the core; rejects when it can't. `report` says whether the keeper
 * reports a failure itself (its toast): true when nothing else will, false when the caller says
 * why in its own words, so one refused change shows one message.
 */
export type SaveKept = (unsaved: Unsaved, report: boolean) => Promise<void>;

interface Kept {
  readonly unsaved: Unsaved;
  readonly save: SaveKept;
}

const left = new Map<string, Kept>();

const keyOf = (vault: VaultId, path: NotePath) => `${vault}\u0000${path}`;

/** Keeps `unsaved` for the note, replacing what was kept for it before; `save` tries it again. */
export function keepUnsaved(vault: VaultId, path: NotePath, unsaved: Unsaved, save: SaveKept): void {
  left.set(keyOf(vault, path), { unsaved, save });
}

/** The text left unsaved for the note, if any, which is then no longer kept. */
export function takeUnsaved(vault: VaultId, path: NotePath): Unsaved | undefined {
  const key = keyOf(vault, path);
  const kept = left.get(key);
  left.delete(key);
  return kept?.unsaved;
}

/** The notes of `vault` with text kept for them. */
export function unsavedPaths(vault: VaultId): NotePath[] {
  const prefix = keyOf(vault, "" as NotePath);
  return [...left.keys()].filter((key) => key.startsWith(prefix)).map((key) => key.slice(prefix.length) as NotePath);
}

/** Tries the kept text under `key` again; resolves to the error when it can't be saved. */
async function retry(key: string, kept: Kept, report: boolean): Promise<CoreError | null> {
  try {
    await kept.save(kept.unsaved, report);
  } catch (raw: unknown) {
    return toCoreError(raw);
  }
  // An editor that opened the note meanwhile has taken it, and saves it itself.
  if (left.get(key) === kept) left.delete(key);
  return null;
}

/**
 * Tries the note's kept text again, before a change elsewhere renames, moves, deletes or replaces
 * the note, so the kept text is never written to a path the note has left (E13). Null when none
 * is left unsaved for it. A failure is only returned, not reported, unless `report`: the change
 * that can't go ahead says why itself.
 */
export function saveKeptNote(vault: VaultId, path: NotePath, report = false): Promise<CoreError | null> {
  const key = keyOf(vault, path);
  const kept = left.get(key);
  return kept === undefined ? Promise.resolve(null) : retry(key, kept, report);
}

/**
 * Tries every kept text of `vault` again, before the vault closes, so none is left for a vault
 * that is gone (E13). Resolves to the first error, or null when none is left unsaved. A failure is
 * reported by its keeper (the editor's toast), which says why the vault stays open.
 */
export async function saveKeptVault(vault: VaultId): Promise<CoreError | null> {
  const errors = await Promise.all(unsavedPaths(vault).map((path) => saveKeptNote(vault, path, true)));
  return errors.find((error) => error !== null) ?? null;
}

/**
 * Tries every kept text again, before the window closes (E13: never lose an edit). Text that
 * reaches the core is no longer kept. Resolves to whether none is left unsaved.
 */
export async function saveUnsaved(): Promise<boolean> {
  const errors = await Promise.all([...left].map(([key, kept]) => retry(key, kept, true)));
  return errors.every((error) => error === null);
}
