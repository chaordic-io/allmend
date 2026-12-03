// SPDX-License-Identifier: AGPL-3.0-or-later
// What agents did, by day (R-3.10.37): the core's counts per vault merged per card, and what
// grew between two reads for the live notices (R-3.6.94).
import type { ActivityCounts, AgentActivity } from "../../core/types";
import { agentKey } from "./agents";

/** The four counts, in the order a sentence names them. */
export const COUNT_PARTS = ["completed", "created", "edited", "asked"] as const;
export type CountPart = (typeof COUNT_PARTS)[number];

export const NO_COUNTS: ActivityCounts = { completed: 0, created: 0, edited: 0, asked: 0 };

export function addCounts(a: ActivityCounts, b: ActivityCounts): ActivityCounts {
  return { completed: a.completed + b.completed, created: a.created + b.created, edited: a.edited + b.edited, asked: a.asked + b.asked };
}

export function anyCount(c: ActivityCounts): boolean {
  return COUNT_PARTS.some((p) => c[p] > 0);
}

/** One card's activity: its 7 days, oldest first, and this week. */
export interface CardActivity {
  readonly days: readonly (ActivityCounts & { readonly day: string })[];
  readonly week: ActivityCounts;
}

/**
 * Each agent's activity across the vaults shown, by its card's key ({@link agentKey}): the days
 * added up by date, the weeks added up. Every vault gives the same 7 days (the viewer's), so the
 * dates line up; a day only one vault has is kept.
 */
export function activityByAgent(list: readonly AgentActivity[]): ReadonlyMap<string, CardActivity> {
  const out = new Map<string, { days: Map<string, ActivityCounts>; week: ActivityCounts }>();
  for (const a of list) {
    const key = agentKey(a.name);
    const card = out.get(key) ?? { days: new Map<string, ActivityCounts>(), week: NO_COUNTS };
    for (const d of a.days) card.days.set(d.day, addCounts(card.days.get(d.day) ?? NO_COUNTS, d));
    card.week = addCounts(card.week, a.week);
    out.set(key, card);
  }
  return new Map(
    [...out].map(([key, c]) => [
      key,
      {
        days: [...c.days]
          .sort(([a], [b]) => a.localeCompare(b))
          .map(([day, counts]) => ({ day, ...counts })),
        week: c.week,
      },
    ]),
  );
}

/** Today's counts: the last of the 7 days, none without them. */
export function todayOf(activity: CardActivity | undefined): ActivityCounts {
  const last = activity?.days.at(-1);
  return last === undefined ? NO_COUNTS : { completed: last.completed, created: last.created, edited: last.edited, asked: last.asked };
}

/**
 * What grew from `before` to `after` (today's counts of two reads), or null when nothing did.
 * A count that fell (an undo, a new day) is not news: only growth is said (R-3.6.94).
 */
export function grownCounts(before: ActivityCounts, after: ActivityCounts): ActivityCounts | null {
  const grown = {
    completed: Math.max(0, after.completed - before.completed),
    created: Math.max(0, after.created - before.created),
    edited: Math.max(0, after.edited - before.edited),
    asked: Math.max(0, after.asked - before.asked),
  };
  return anyCount(grown) ? grown : null;
}

/** How often a live notice may speak for one agent (R-3.6.94). */
export const LIVE_EVERY_MS = 30_000;
