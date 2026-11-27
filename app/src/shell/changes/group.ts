// The Changes feed groups entries by actor and time window (06: "Claude (laptop) — 6 edits in 3
// files, 10:42"). Entries arrive newest first.
import type { Actor, ChangeEntry } from "../../core/types";

/** Changes by one actor less than this far apart are one group. */
export const GROUP_WINDOW_MS = 15 * 60 * 1000;

export interface ChangeGroup {
  readonly actor: Actor;
  readonly entries: readonly ChangeEntry[];
  /** The newest entry's time. */
  readonly at: string;
  /** Distinct files touched. */
  readonly files: number;
  readonly unreviewed: number;
}

/** Changes by the same actor string belong together. */
export function actorKey(actor: Actor): string {
  return actor;
}

/** Consecutive entries by the same actor, each within the window of the one before. */
export function groupChanges(entries: readonly ChangeEntry[], windowMs: number = GROUP_WINDOW_MS): ChangeGroup[] {
  const groups: { actor: Actor; entries: ChangeEntry[] }[] = [];
  for (const entry of entries) {
    const last = groups.at(-1);
    const previous = last?.entries.at(-1);
    if (
      last !== undefined &&
      previous !== undefined &&
      actorKey(last.actor) === actorKey(entry.actor) &&
      Math.abs(Date.parse(previous.at) - Date.parse(entry.at)) <= windowMs
    ) {
      last.entries.push(entry);
    } else {
      groups.push({ actor: entry.actor, entries: [entry] });
    }
  }
  return groups.map((g) => ({
    actor: g.actor,
    entries: g.entries,
    at: g.entries[0]?.at ?? "",
    files: new Set(g.entries.flatMap((e) => e.paths.map((p) => `${e.vault}:${p}`))).size,
    unreviewed: g.entries.filter((e) => !e.reviewed).length,
  }));
}
