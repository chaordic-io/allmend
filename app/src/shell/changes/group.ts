// SPDX-License-Identifier: AGPL-3.0-or-later
// The Changes feed groups entries by actor and time window (06: "Claude (laptop) — 6 edits in 3
// files, 10:42"), and a live co-editing session's writes as one group, whoever wrote each
// (R-3.6.177: "ana and sam", undone as a whole). Entries arrive newest first.
import type { Actor, ChangeEntry, VaultId } from "../../core/types";
import { agentHandle, agentKey } from "../agents/agents";

/** Changes by one actor less than this far apart are one group. */
export const GROUP_WINDOW_MS = 15 * 60 * 1000;

export interface ChangeGroup {
  readonly actor: Actor;
  /** A live session's writes: its id (R-3.6.177); null for an actor's changes. */
  readonly session: string | null;
  /**
   * Who made them: the actor; for a session everyone who wrote in it or is named a co-author, each
   * once, from its oldest write on (the writer who started it first). This device's own writes
   * (`app`) are its person's, so that person is not named again by their `user:<id>`.
   */
  readonly people: readonly Actor[];
  readonly entries: readonly ChangeEntry[];
  /** The newest entry's time. */
  readonly at: string;
  /** Distinct files touched. */
  readonly files: number;
  readonly unreviewed: number;
}

/**
 * Changes by the same actor belong together: the same actor string, an agent in any letter case
 * of its name, as the core folds it (review question vault-core-session#2, assumed 2026-11-30, not
 * confirmed).
 */
export function actorKey(actor: Actor): string {
  return actor.startsWith("agent:") ? agentHandle(agentKey(actor.slice("agent:".length))) : actor;
}

/** A session's entries are one group per vault and session. */
const sessionKey = (entry: ChangeEntry): string | null =>
  entry.session === null || entry.session === undefined ? null : `${entry.vault}\u0000${entry.session}`;

/**
 * Consecutive entries by the same actor, each within the window of the one before; a live
 * session's entries in one group of their own wherever they are among the others (R-3.6.177).
 */
export function groupChanges(
  entries: readonly ChangeEntry[],
  windowMs: number = GROUP_WINDOW_MS,
  /** The account's own `user:<id>` in a vault, null when not known (R-3.6.177: one person named once). */
  selfOf: (vault: VaultId) => Actor | null = () => null,
): ChangeGroup[] {
  const groups: { actor: Actor; session: string | null; entries: ChangeEntry[] }[] = [];
  const sessions = new Map<string, { actor: Actor; session: string | null; entries: ChangeEntry[] }>();
  for (const entry of entries) {
    const key = sessionKey(entry);
    const joined = key === null ? undefined : sessions.get(key);
    if (joined !== undefined) {
      joined.entries.push(entry);
      continue;
    }
    if (key !== null) {
      const group = { actor: entry.actor, session: entry.session ?? null, entries: [entry] };
      sessions.set(key, group);
      groups.push(group);
      continue;
    }
    const last = groups.at(-1);
    const previous = last?.entries.at(-1);
    if (
      last?.session === null &&
      previous !== undefined &&
      actorKey(last.actor) === actorKey(entry.actor) &&
      Math.abs(Date.parse(previous.at) - Date.parse(entry.at)) <= windowMs
    ) {
      last.entries.push(entry);
    } else {
      groups.push({ actor: entry.actor, session: null, entries: [entry] });
    }
  }
  return groups.map((g) => ({
    actor: g.actor,
    session: g.session,
    people: g.session === null ? [g.actor] : sessionPeople(g.entries, selfOf),
    entries: g.entries,
    at: g.entries[0]?.at ?? "",
    files: new Set(g.entries.flatMap((e) => e.paths.map((p) => `${e.vault}:${p}`))).size,
    unreviewed: g.entries.filter((e) => !e.reviewed).length,
  }));
}

/**
 * Everyone named in a session's entries (newest first), each once, from the oldest write on; on
 * the writer's own device its writes are `app`, and the same person named by their `user:<id>`
 * (a follower's write crediting them) is not named twice (R-3.6.177).
 */
function sessionPeople(entries: readonly ChangeEntry[], selfOf: (vault: VaultId) => Actor | null): Actor[] {
  const people = new Set([...entries].reverse().flatMap((e) => [e.actor, ...(e.coauthors ?? [])]));
  const vault = entries[0]?.vault;
  const self = vault === undefined ? null : selfOf(vault);
  if (self !== null && people.has("app")) people.delete(self);
  return [...people];
}
