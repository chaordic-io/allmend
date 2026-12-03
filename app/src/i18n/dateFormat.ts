// SPDX-License-Identifier: AGPL-3.0-or-later
// The date format setting (R-3.6.7, R-3.6.25; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md):
// how a date written in digits is shown and typed. "Follow language" is the UI locale's own
// numeric form from `Intl` when shown, and the capture grammar's order (from the core) when typed;
// the fixed formats are data, one pattern each, never a branch per locale (E4). Pure: the setting
// itself lives in ./I18nProvider.tsx, per device.
import type { DateOrder, PlainDate } from "../core/types";

export type { DateOrder };

/** The setting's options, in the order Settings lists them. */
export const DATE_FORMATS = ["language", "dmy-dot", "dmy-slash", "mdy", "ymd"] as const;
export type DateFormat = (typeof DATE_FORMATS)[number];

/** Where the setting is kept on the device. */
export const DATE_FORMAT_STORAGE_KEY = "date-format";

type Part = "d" | "m" | "y";
const PARTS: Readonly<Record<DateOrder, readonly Part[]>> = { dmy: ["d", "m", "y"], mdy: ["m", "d", "y"], ymd: ["y", "m", "d"] };

/** A fixed format: its order, and the separator it writes. */
interface Pattern {
  readonly order: DateOrder;
  readonly separator: string;
}

/** The fixed formats: `27.11.2026`, `27/11/2026`, `11/27/2026`, `2026-11-27`. */
const FIXED: Readonly<Record<Exclude<DateFormat, "language">, Pattern>> = {
  "dmy-dot": { order: "dmy", separator: "." },
  "dmy-slash": { order: "dmy", separator: "/" },
  mdy: { order: "mdy", separator: "/" },
  ymd: { order: "ymd", separator: "-" },
};

/** The stored value as a setting; anything unknown is "Follow language". */
export function parseDateFormat(value: string | null): DateFormat {
  return DATE_FORMATS.find((f) => f === value) ?? "language";
}

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

/** A plain date's year, month and day, or null when it isn't one. */
export function dateParts(date: string): { readonly year: number; readonly month: number; readonly day: number } | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (match === null) return null;
  const [year, month, day] = [Number(match[1]), Number(match[2]), Number(match[3])];
  return isDate(year, month, day) ? { year, month, day } : null;
}

function isDate(year: number, month: number, day: number): boolean {
  if (month < 1 || month > 12 || day < 1 || year < 1 || year > 9999) return false;
  return day <= daysIn(year, month);
}

/** Days in a month, also for years before 100 (which `Date.UTC` maps to 19xx). */
export function daysIn(year: number, month: number): number {
  const d = new Date(0);
  d.setUTCFullYear(year, month, 0);
  return d.getUTCDate();
}

const toPlain = (year: number, month: number, day: number) => `${pad(year, 4)}-${pad(month)}-${pad(day)}` as PlainDate;

/** The language's numeric date, as `Intl` writes it (`27.11.2026`, `11/27/2026`, `2026-11-27`). */
function languageFormat(locale: string): Intl.DateTimeFormat {
  return new Intl.DateTimeFormat(locale, { timeZone: "UTC", day: "2-digit", month: "2-digit", year: "numeric" });
}

/** The day, month and year in a pattern's order, joined by its separator. */
function joined({ order, separator }: Pattern, year: number, month: number, day: number): string {
  const by: Record<Part, string> = { d: pad(day), m: pad(month), y: pad(year, 4) };
  return PARTS[order].map((part) => by[part]).join(separator);
}

/** A date in digits, as the setting says (R-3.6.7): `27.11.2026` for de-DE following its language. */
export function formatNumericDate(locale: string, format: DateFormat, date: string): string {
  const parts = dateParts(date);
  if (parts === null) return date;
  if (format === "language") return languageFormat(locale).format(new Date(`${date}T00:00:00Z`));
  return joined(FIXED[format], parts.year, parts.month, parts.day);
}

/** The same for a day given as numbers (an instant already in the device's zone). */
export function formatNumericParts(locale: string, format: DateFormat, year: number, month: number, day: number): string {
  return formatNumericDate(locale, format, toPlain(year, month, day));
}

/**
 * What the capture grammar should read a numeric date as: the fixed format's order, or null when
 * the setting follows the language (the grammar's own order).
 */
export function dateOrderOf(format: DateFormat): DateOrder | null {
  return format === "language" ? null : FIXED[format].order;
}

/**
 * The order the date field reads a typed date in (R-3.6.7): the fixed format's, or with "Follow
 * language" the order the UI locale's capture grammar reads numeric dates in (`grammarOrder`,
 * which only the core knows: `CoreApi.captureDateOrder`, R-3.7.12), so a typed `03/04` is the
 * same day in the field and in quick capture (product owner, 2026-11-27). Null while that order
 * isn't known yet.
 */
export function typedDateOrder(format: DateFormat, grammarOrder: DateOrder | null): DateOrder | null {
  return dateOrderOf(format) ?? grammarOrder;
}

/**
 * A date typed in the field, read in `order` (`typedDateOrder`: `27.11.2026`, `27/11`, `27-11-26`
 * day-first): one or two digits for the day and month, the year in four digits, in two (this
 * century) or left out (this year); any of `. / -` or a space between. A four-digit year first is
 * read as ISO (`2026-11-27`) whatever the order, and is all that is read while the order is not
 * known (null). Null for anything that isn't a real date.
 */
export function parseNumericDate(text: string, order: DateOrder | null, today: PlainDate): PlainDate | null {
  const trimmed = text.trim().replace(/\.$/, "");
  if (!/^\d{1,4}(?:[./\-\s]+\d{1,4}){1,2}$/.test(trimmed)) return null;
  const groups = trimmed.split(/[./\-\s]+/);
  const thisYear = Number(today.slice(0, 4));
  const iso = groups.length === 3 && groups[0]?.length === 4;
  const reading = iso ? "ymd" : order;
  if (reading === null) return null;
  // Two groups: day and month in the order's sequence, this year.
  const sequence = groups.length === 2 ? PARTS[reading].filter((part) => part !== "y") : PARTS[reading];
  const value: Partial<Record<Part, string>> = {};
  sequence.forEach((part, i) => {
    value[part] = groups[i] ?? "";
  });
  const yearText = value.y ?? String(thisYear);
  if (yearText.length !== 4 && yearText.length !== 2) return null;
  if ((value.d?.length ?? 0) > 2 || (value.m?.length ?? 0) > 2) return null;
  const year = yearText.length === 2 ? Math.floor(thisYear / 100) * 100 + Number(yearText) : Number(yearText);
  const month = Number(value.m);
  const day = Number(value.d);
  if (year < 1000 || !isDate(year, month, day)) return null;
  return toPlain(year, month, day);
}
