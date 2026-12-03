// SPDX-License-Identifier: AGPL-3.0-or-later
// Priority's three levels (R-3.6.59, R-3.1.18;
// docs/decisions/2026-11-28-tasks-get-in-between-statuses-and-a-three-level-priority.md): High,
// Medium and Low, each with its own colour on the checkbox ring; no `@p` is none.
import type { Priority } from "../../core/types";

/** The levels, most important first: the order menus offer them in, and the keys `1`–`3` set. */
export const PRIORITIES: readonly Priority[] = ["high", "medium", "low"];

/** A value read from text (a `<select>`'s, an `@p` token's) as a level, or null when it is none. */
export function priorityOf(value: string | null): Priority | null {
  return PRIORITIES.find((p) => p === value) ?? null;
}

/** The checkbox's class for a level: its ring's colour (styles.css `--p-high` …); none has no ring. */
export function priorityClass(priority: Priority | null): string {
  return priority === null ? "" : ` task__check--${priority}`;
}
