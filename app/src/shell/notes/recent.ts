// SPDX-License-Identifier: AGPL-3.0-or-later
// The notes opened lately on this device, for the Notes tab's "Recent" (R-3.6.1): kept in local
// storage like the tree's open folders, newest first; where storage is missing or refuses (a
// private window) the list lives until the app closes.
import { useSyncExternalStore } from "react";
import { readDeviceSetting, writeDeviceSetting } from "../../platform/deviceSettings";

export interface RecentNote {
  readonly vault: string;
  readonly path: string;
}

const KEY = "recent-notes";
/** How many the list keeps. */
export const RECENT_LIMIT = 5;

const listeners = new Set<() => void>();
let raw: string | null | undefined;
let cached: readonly RecentNote[] = [];
/** What was remembered while storage refused it. */
let unsaved: string | null = null;

function parse(text: string | null): readonly RecentNote[] {
  try {
    const value: unknown = text === null ? [] : JSON.parse(text);
    if (!Array.isArray(value)) return [];
    return value
      .filter((v): v is RecentNote => typeof v === "object" && v !== null && typeof (v as RecentNote).vault === "string" && typeof (v as RecentNote).path === "string")
      .slice(0, RECENT_LIMIT);
  } catch {
    return [];
  }
}

/** The list, newest first; the same array until it changes. */
export function recentNotes(): readonly RecentNote[] {
  const now = readDeviceSetting(KEY) ?? unsaved;
  if (now !== raw) {
    raw = now;
    cached = parse(now);
  }
  return cached;
}

/** Puts a note at the top of the list (once), keeping the newest `RECENT_LIMIT`. */
export function rememberNote(vault: string, path: string): void {
  const current = recentNotes();
  if (current[0]?.vault === vault && current[0].path === path) return;
  save([{ vault, path }, ...current.filter((n) => n.vault !== vault || n.path !== path)].slice(0, RECENT_LIMIT));
}

/** Takes a note off the list ("Remove from Recent", R-3.6.148); the note itself is untouched. */
export function forgetNote(vault: string, path: string): void {
  const current = recentNotes();
  const next = current.filter((n) => n.vault !== vault || n.path !== path);
  if (next.length !== current.length) save(next);
}

function save(next: readonly RecentNote[]): void {
  const text = JSON.stringify(next);
  writeDeviceSetting(KEY, text);
  unsaved = readDeviceSetting(KEY) === text ? null : text;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** The recent notes, following every change. */
export function useRecentNotes(): readonly RecentNote[] {
  return useSyncExternalStore(subscribe, recentNotes);
}
