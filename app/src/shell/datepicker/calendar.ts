// SPDX-License-Identifier: AGPL-3.0-or-later
// The date picker's calendar arithmetic (R-3.6.14, R-3.6.17): the weeks of a month starting on
// the vault's `week_start` (R-3.3.4), and where each key of the WAI-ARIA date-picker grid moves
// the focused day. Pure, on floating dates (`YYYY-MM-DD`).
import type { PlainDate, WeekdayName } from "../../core/types";
import { dateParts, daysIn } from "../../i18n/dateFormat";
import { addDays } from "../tasks/dates";

/** JavaScript's weekday numbers (Sunday 0). */
const WEEKDAY_NUMBER: Readonly<Record<WeekdayName, number>> = {
  sunday: 0,
  monday: 1,
  tuesday: 2,
  wednesday: 3,
  thursday: 4,
  friday: 5,
  saturday: 6,
};

const pad = (n: number, width = 2) => String(n).padStart(width, "0");
const plain = (year: number, month: number, day: number) => `${pad(year, 4)}-${pad(month)}-${pad(day)}` as PlainDate;

function partsOf(date: PlainDate): { year: number; month: number; day: number } {
  return dateParts(date) ?? { year: 1970, month: 1, day: 1 };
}

/** The weekday of a date (Sunday 0). */
export function weekdayOf(date: PlainDate): number {
  const { year, month, day } = partsOf(date);
  const d = new Date(0);
  d.setUTCFullYear(year, month - 1, day);
  return d.getUTCDay();
}

/** The first day of the week `date` is in. */
export function startOfWeek(date: PlainDate, weekStart: WeekdayName): PlainDate {
  return addDays(date, -((weekdayOf(date) - WEEKDAY_NUMBER[weekStart] + 7) % 7));
}

/** The first day of `date`'s month. */
export function startOfMonth(date: PlainDate): PlainDate {
  const { year, month } = partsOf(date);
  return plain(year, month, 1);
}

/** `months` after `date` (negative for before), on the same day, or the month's last when it is shorter. */
export function addMonths(date: PlainDate, months: number): PlainDate {
  const { year, month, day } = partsOf(date);
  const index = year * 12 + (month - 1) + months;
  const y = Math.floor(index / 12);
  const m = (index % 12) + 1;
  if (y < 1 || y > 9999) return date;
  return plain(y, m, Math.min(day, daysIn(y, m)));
}

/** The weeks shown for `date`'s month: whole weeks from `weekStart`, the first holding the 1st. */
export function monthWeeks(date: PlainDate, weekStart: WeekdayName): PlainDate[][] {
  const { year, month } = partsOf(date);
  const last = plain(year, month, daysIn(year, month));
  const weeks: PlainDate[][] = [];
  for (let day = startOfWeek(startOfMonth(date), weekStart); day <= last; day = addDays(day, 7)) {
    weeks.push(Array.from({ length: 7 }, (_, i) => addDays(day, i)));
  }
  return weeks;
}

/** Whether two dates are in the same month. */
export function sameMonth(a: PlainDate, b: PlainDate): boolean {
  return a.slice(0, 7) === b.slice(0, 7);
}

/**
 * Where a key moves the focused day in the grid (the WAI-ARIA date-picker dialog pattern): the
 * arrows a day or a week, PageUp and PageDown a month (with Shift a year), Home and End to the
 * week's first and last day. Null for any other key.
 */
export function moveByKey(date: PlainDate, key: string, shift: boolean, weekStart: WeekdayName): PlainDate | null {
  switch (key) {
    case "ArrowLeft":
      return addDays(date, -1);
    case "ArrowRight":
      return addDays(date, 1);
    case "ArrowUp":
      return addDays(date, -7);
    case "ArrowDown":
      return addDays(date, 7);
    case "PageUp":
      return addMonths(date, shift ? -12 : -1);
    case "PageDown":
      return addMonths(date, shift ? 12 : 1);
    case "Home":
      return startOfWeek(date, weekStart);
    case "End":
      return addDays(startOfWeek(date, weekStart), 6);
    default:
      return null;
  }
}
