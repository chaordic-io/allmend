// SPDX-License-Identifier: AGPL-3.0-or-later
// Group headings for a grouped task list (R-3.6.30): the core sorts the rows and says how they are
// grouped; the list heads each run of rows that share a group. All overdue days share one
// "Overdue" group, so Upcoming starts with everything that is late. A list grouped by status
// (R-3.2.25, R-3.6.57) is headed No status, each status, Done and Cancelled, in the core's order
// (docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md).
import type { PlainDate, TaskRow } from "../../core/types";
import { addDays } from "./dates";
import { sameStatus } from "./statusPicks";

/** The group a row is headed by. */
export type GroupHeading =
  | { readonly kind: "overdue" }
  | { readonly kind: "today" }
  | { readonly kind: "tomorrow" }
  | { readonly kind: "day"; readonly date: PlainDate }
  | { readonly kind: "noDate" }
  | { readonly kind: "project"; readonly key: string; readonly title: string }
  | { readonly kind: "noProject" }
  /** A day tasks were completed (or cancelled) on, in a list shown with "Done" (R-3.6.45). */
  | { readonly kind: "completed"; readonly date: PlainDate | null }
  /** `group: status` (R-3.6.57): open tasks without a status, with one (as the core shows it), done, cancelled. */
  | { readonly kind: "noStatus" }
  | { readonly kind: "status"; readonly name: string }
  | { readonly kind: "done" }
  | { readonly kind: "cancelled" };

/** The heading of `row`'s group, or null when its list is not grouped. */
export function groupHeading(row: TaskRow, today: PlainDate): GroupHeading | null {
  switch (row.group) {
    case null:
      return null;
    case "project":
      return row.project === null ? { kind: "noProject" } : { kind: "project", key: row.project.key, title: row.project.title };
    case "due":
      if (row.due === null) return { kind: "noDate" };
      if (row.due < today) return { kind: "overdue" };
      if (row.due === today) return { kind: "today" };
      return row.due === addDays(today, 1) ? { kind: "tomorrow" } : { kind: "day", date: row.due };
    case "done":
      return { kind: "completed", date: row.done ?? row.cancelled };
    case "status":
      if (row.status === "done") return { kind: "done" };
      if (row.status === "cancelled") return { kind: "cancelled" };
      return row.status_name === null ? { kind: "noStatus" } : { kind: "status", name: row.status_name };
  }
}

/** Whether two headings name the same group. */
export function sameGroup(a: GroupHeading, b: GroupHeading): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "day" && b.kind === "day") return a.date === b.date;
  if (a.kind === "completed" && b.kind === "completed") return a.date === b.date;
  if (a.kind === "project" && b.kind === "project") return a.key === b.key;
  if (a.kind === "status" && b.kind === "status") return sameStatus(a.name, b.name);
  return true;
}

/** For each row, the heading to show above it: its group's, where a new group starts; else null. */
export function headingsFor(rows: readonly TaskRow[], today: PlainDate): readonly (GroupHeading | null)[] {
  let previous: GroupHeading | null = null;
  return rows.map((row) => {
    const heading = groupHeading(row, today);
    if (heading === null) return null;
    const starts = previous === null || !sameGroup(previous, heading);
    previous = heading;
    return starts ? heading : null;
  });
}

/** A text naming a row's group, equal for rows of the same group (`sameGroup`); "" when the list is not grouped. */
export function groupKey(heading: GroupHeading | null): string {
  if (heading === null) return "";
  switch (heading.kind) {
    case "day":
      return `day:${heading.date}`;
    case "completed":
      return `completed:${heading.date ?? ""}`;
    case "project":
      return `project:${heading.key}`;
    case "status":
      return `status:${heading.name.normalize("NFC").toLowerCase()}`;
    case "overdue":
    case "today":
    case "tomorrow":
    case "noDate":
    case "noProject":
    case "noStatus":
    case "done":
    case "cancelled":
      return heading.kind;
  }
}
