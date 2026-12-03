// SPDX-License-Identifier: AGPL-3.0-or-later
// Calendar arithmetic on floating dates (`YYYY-MM-DD`, docs/spec/01-vault-format.md "Dates and
// times"). Today is the device's local date.
import type { PlainDate } from "../../core/types";

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

/** The device's local calendar date. */
export function localDate(now: Date): PlainDate {
  return `${pad(now.getFullYear(), 4)}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}` as PlainDate;
}

/** `days` after a date (negative for before), across months and years. */
export function addDays(date: PlainDate, days: number): PlainDate {
  const d = new Date(`${date}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + days);
  return `${pad(d.getUTCFullYear(), 4)}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}` as PlainDate;
}

/** Where a due date stands relative to today, for the due chip's colour. */
export function dueState(due: PlainDate, today: PlainDate): "overdue" | "today" | "future" {
  if (due < today) return "overdue";
  return due === today ? "today" : "future";
}
