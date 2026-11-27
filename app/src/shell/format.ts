import type { IntlShape } from "react-intl";

/** Typographic glyphs used between or beside words; not text in any language. */
export const GLYPHS = { separator: " · ", repeat: "↻", remove: "×", add: "+", more: "…" } as const;

/**
 * The year option for a floating date (R-3.6.13, R-3.6.30): the year is shown only when the date
 * falls outside the current year on the device's clock, so a date next year never reads as this
 * year's.
 */
function yearOf(date: string): { readonly year?: "numeric" } {
  return date.slice(0, 4) === String(new Date().getFullYear()).padStart(4, "0") ? {} : { year: "numeric" };
}

/**
 * A floating calendar date (`YYYY-MM-DD`, no time zone) in the user's locale, with the year when
 * it is not this year. It is formatted in UTC so the day never shifts with the device's time zone.
 */
export function formatPlainDate(intl: IntlShape, date: string): string {
  const instant = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(instant.getTime())) return date;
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

/** An instant (ISO 8601 with offset) in the user's locale and time zone. */
export function formatInstant(intl: IntlShape, at: string): string {
  const instant = new Date(at);
  if (Number.isNaN(instant.getTime())) return at;
  return intl.formatDate(instant, { dateStyle: "medium", timeStyle: "short" });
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
export function formatDue(intl: IntlShape, date: string, time: string | null): string {
  if (time === null) return formatPlainDate(intl, date);
  const d = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  const t = /^([01][0-9]|2[0-3]):([0-5][0-9])$/.exec(time);
  if (d === null || t === null) return `${formatPlainDate(intl, date)} ${formatTime(intl, time)}`;
  const instant = new Date(Date.UTC(Number(d[1]), Number(d[2]) - 1, Number(d[3]), Number(t[1]), Number(t[2])));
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
export function formatDateValue(intl: IntlShape, value: string): string {
  const parts = localParts(value);
  return parts === null ? value : formatDue(intl, parts.date, parts.time);
}
