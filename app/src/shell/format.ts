// SPDX-License-Identifier: AGPL-3.0-or-later
import type { IntlShape } from "react-intl";
import { formatNumericDate, formatNumericParts, type DateFormat } from "../i18n/dateFormat";

/** Typographic glyphs used between or beside words; not text in any language. */
export const GLYPHS = { separator: " · ", repeat: "↻", remove: "×", add: "+", more: "…", menu: "▾", help: "?" } as const;

/**
 * The year option for a floating date (R-3.6.13, R-3.6.30): the year is shown only when the date
 * falls outside the current year on the device's clock, so a date next year never reads as this
 * year's.
 */
function yearOf(date: string): { readonly year?: "numeric" } {
  return date.slice(0, 4) === String(new Date().getFullYear()).padStart(4, "0") ? {} : { year: "numeric" };
}

type DateOptions = Intl.DateTimeFormatOptions;

/** The date in digits, for the run `withNumericDate` replaces. */
const DIGITS = { day: "2-digit", month: "2-digit", year: "numeric" } as const;

/**
 * With a fixed date format (R-3.6.7), the locale's formatting with its date written in digits
 * replaced by `numeric`: the weekday, the time and how the locale joins them stay the language's
 * (`Fr., 27.11.2026, 15:00`; `Fri, 11/27/2026, 3:00 PM`).
 */
function withNumericDate(intl: IntlShape, instant: Date, options: DateOptions, numeric: string): string {
  const parts = intl.formatDateToParts(instant, options);
  const isDate = (type: string) => type === "day" || type === "month" || type === "year";
  const first = parts.findIndex((p) => isDate(p.type));
  let last = -1;
  parts.forEach((p, i) => {
    if (isDate(p.type)) last = i;
  });
  if (first < 0) return parts.map((p) => p.value).join("");
  return [...parts.slice(0, first).map((p) => p.value), numeric, ...parts.slice(last + 1).map((p) => p.value)].join("");
}

/**
 * A floating calendar date (`YYYY-MM-DD`, no time zone) in the user's locale, with the year when
 * it is not this year. It is formatted in UTC so the day never shifts with the device's time zone.
 * With a fixed date format the date is in digits in that format, with its year (R-3.6.7).
 */
export function formatPlainDate(intl: IntlShape, date: string, format: DateFormat = "language"): string {
  const instant = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(instant.getTime())) return date;
  if (format !== "language") return withNumericDate(intl, instant, { timeZone: "UTC", weekday: "short", ...DIGITS }, formatNumericDate(intl.locale, format, date));
  return intl.formatDate(instant, { timeZone: "UTC", weekday: "short", day: "numeric", month: "short", ...yearOf(date) });
}

/**
 * A floating date as a list heading, with the weekday and month in full (`Saturday 28 November`)
 * and the year when it is not this year.
 */
export function formatDayHeading(intl: IntlShape, date: string): string {
  const instant = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(instant.getTime())) return date;
  return intl.formatDate(instant, { timeZone: "UTC", weekday: "long", day: "numeric", month: "long", ...yearOf(date) });
}

/** An instant's day in the zone the UI shows instants in (the device's), in digits in a fixed date format. */
function numericDayOf(intl: IntlShape, instant: Date, format: Exclude<DateFormat, "language">): string {
  const parts = intl.formatDateToParts(instant, { day: "numeric", month: "numeric", year: "numeric", numberingSystem: "latn" });
  const part = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  return formatNumericParts(intl.locale, format, part("year"), part("month"), part("day"));
}

/** An instant (ISO 8601 with offset) in the user's locale and time zone; its date in digits in a
 * fixed date format when one is set (R-3.6.7). */
export function formatInstant(intl: IntlShape, at: string, format: DateFormat = "language"): string {
  const instant = new Date(at);
  if (Number.isNaN(instant.getTime())) return at;
  if (format !== "language") {
    // The locale's short date and time, its date then replaced: the time reads as `dateStyle`'s does.
    return withNumericDate(intl, instant, { dateStyle: "short", timeStyle: "short" }, numericDayOf(intl, instant, format));
  }
  return intl.formatDate(instant, { dateStyle: "medium", timeStyle: "short" });
}

/** The day of an instant (ISO 8601 with offset) in the user's locale and time zone, without its
 * time; in digits in a fixed date format when one is set (R-3.6.7). */
export function formatInstantDay(intl: IntlShape, at: string, format: DateFormat = "language"): string {
  const instant = new Date(at);
  if (Number.isNaN(instant.getTime())) return at;
  if (format !== "language") return numericDayOf(intl, instant, format);
  return intl.formatDate(instant, { dateStyle: "medium" });
}

/**
 * A floating calendar date (`YYYY-MM-DD`) in full, with its year and without its weekday (a
 * chart's table rows); in digits in a fixed date format when one is set (R-3.6.7).
 */
export function formatPlainDay(intl: IntlShape, date: string, format: DateFormat = "language"): string {
  const instant = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(instant.getTime())) return date;
  if (format !== "language") return formatNumericDate(intl.locale, format, date);
  return intl.formatDate(instant, { timeZone: "UTC", dateStyle: "medium" });
}

/**
 * A floating calendar date (`YYYY-MM-DD`) at its shortest, for a chart's axis and bars: day and
 * month, with the year when it is not this year (R-3.6.13); in digits in a fixed date format
 * when one is set (R-3.6.7).
 */
export function formatShortDay(intl: IntlShape, date: string, format: DateFormat = "language"): string {
  const instant = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(instant.getTime())) return date;
  if (format !== "language") return formatNumericDate(intl.locale, format, date);
  return intl.formatDate(instant, { timeZone: "UTC", day: "numeric", month: "short", ...yearOf(date) });
}

/** A wall-clock time (`HH:MM`, floating) in the user's locale: `3:00 PM`, `15:00`. */
export function formatTime(intl: IntlShape, time: string): string {
  const match = /^([01][0-9]|2[0-3]):([0-5][0-9])$/.exec(time);
  if (match === null) return time;
  const instant = new Date(Date.UTC(1970, 0, 1, Number(match[1]), Number(match[2])));
  return intl.formatTime(instant, { timeZone: "UTC", timeStyle: "short" });
}

/**
 * A due date with its optional time, in the user's locale (with the year when it is not this
 * year). Date and time are formatted in one
 * call, so the locale joins them its own way (`la 28.11. klo 15.00`, `Sa., 28. Nov., 15:00`).
 */
export function formatDue(intl: IntlShape, date: string, time: string | null, format: DateFormat = "language"): string {
  if (time === null) return formatPlainDate(intl, date, format);
  const d = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  const t = /^([01][0-9]|2[0-3]):([0-5][0-9])$/.exec(time);
  if (d === null || t === null) return `${formatPlainDate(intl, date, format)} ${formatTime(intl, time)}`;
  const instant = new Date(Date.UTC(Number(d[1]), Number(d[2]) - 1, Number(d[3]), Number(t[1]), Number(t[2])));
  if (format !== "language")
    return withNumericDate(intl, instant, { timeZone: "UTC", weekday: "short", ...DIGITS, hour: "numeric", minute: "2-digit" }, formatNumericDate(intl.locale, format, date));
  return intl.formatDate(instant, { timeZone: "UTC", weekday: "short", day: "numeric", month: "short", ...yearOf(date), hour: "numeric", minute: "2-digit" });
}

/** An assignee handle as written in the vault (`@sam`). */
export function handle(name: string): string {
  return `@${name}`;
}

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

/**
 * A token's date value (`2026-11-28`, `2026-11-28T15:00`, `2026-11-28T14:00Z`,
 * `2026-11-28T15:00+01:00`) as the viewer reads it (R-3.1.62): a time with `Z` or an offset is
 * an instant, shown as the date and time it is on the device's clock now (so it follows a change
 * of zone); a date or a time without a zone is shown as written. Null for anything else.
 */
export function localParts(value: string): { readonly date: string; readonly time: string | null } | null {
  const match = /^(\d{4}-\d{2}-\d{2})(?:T(\d{2}:\d{2})(Z|[+-]\d{2}:\d{2})?)?$/.exec(value);
  if (match === null) return null;
  const [, date = "", time, zone] = match;
  if (time === undefined) return { date, time: null };
  if (zone === undefined) return { date, time };
  const at = new Date(`${date}T${time}:00${zone}`);
  if (Number.isNaN(at.getTime())) return { date, time };
  return {
    date: `${pad(at.getFullYear(), 4)}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`,
    time: `${pad(at.getHours())}:${pad(at.getMinutes())}`,
  };
}

/**
 * A token's date value as the viewer reads it (R-3.1.62): through `localParts`, so an instant
 * shows on the device's clock and a floating time as written, formatted as `formatDue` does;
 * anything that is not a date value is shown as written.
 */
export function formatDateValue(intl: IntlShape, value: string, format: DateFormat = "language"): string {
  const parts = localParts(value);
  return parts === null ? value : formatDue(intl, parts.date, parts.time, format);
}

/** The calendar day an instant is in, in the zone the UI shows instants in, as days since 1970. */
function dayNumber(intl: IntlShape, instant: number): number {
  const parts = intl.formatDateToParts(new Date(instant), { day: "numeric", month: "numeric", year: "numeric", numberingSystem: "latn" });
  const part = (type: string) => Number(parts.find((p) => p.type === type)?.value);
  return Date.UTC(part("year"), part("month") - 1, part("day")) / 86_400_000;
}

/**
 * How long ago an instant was, in the user's language (`2 minutes ago`, `yesterday`, `vor 3
 * Stunden`), through `Intl.RelativeTimeFormat`: under 45 seconds "now", then minutes, hours and
 * days; after four weeks the instant itself, as `formatInstant` writes it. Days are calendar days
 * in the zone the UI shows instants in, so "yesterday" is always the day before today, and an
 * instant earlier today stays in hours.
 */
export function formatAgo(intl: IntlShape, at: string, now: number = Date.now(), format: DateFormat = "language"): string {
  const then = new Date(at).getTime();
  if (Number.isNaN(then)) return at;
  const seconds = Math.round((then - now) / 1000);
  const abs = Math.abs(seconds);
  const auto = { numeric: "auto" } as const;
  if (abs < 45) return intl.formatRelativeTime(0, "second", auto);
  if (abs < 45 * 60) return intl.formatRelativeTime(Math.round(seconds / 60), "minute", auto);
  const hours = () => intl.formatRelativeTime(Math.round(seconds / 3600), "hour", auto);
  if (abs < 22 * 3600) return hours();
  if (abs < 28 * 86400) {
    const days = dayNumber(intl, then) - dayNumber(intl, now);
    return days === 0 ? hours() : intl.formatRelativeTime(days, "day", auto);
  }
  return formatInstant(intl, at, format);
}
