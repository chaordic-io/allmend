// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { createIntl } from "react-intl";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LOCALES } from "../i18n/locales";
import { restoreZoneAfterEach } from "../test/zone";
import { formatAgo, formatDateValue, formatDayHeading, formatDue, formatInstant, formatInstantDay, formatPlainDate, formatPlainDay, formatShortDay, localParts } from "./format";

const intl = (locale: string, timeZone?: string) => createIntl({ locale, messages: {}, ...(timeZone === undefined ? {} : { timeZone }) });

// The device's clock says 2026 throughout, so "this year" is fixed (R-3.6.13: the year shows only
// outside it).
const THIS_YEAR = new Date("2026-11-27T12:00:00Z");

describe("R-3.6.7: dates through Intl", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(THIS_YEAR);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows a floating date as the same calendar day in every time zone", () => {
    const date = fc.date({ min: new Date("1970-01-01T00:00:00Z"), max: new Date("2200-12-31T00:00:00Z"), noInvalidDate: true });
    fc.assert(
      fc.property(date, fc.constantFrom("Pacific/Kiritimati", "Pacific/Pago_Pago", "Europe/Zurich", "UTC"), (d, zone) => {
        const plain = d.toISOString().slice(0, 10);
        const shown = formatPlainDate(intl("en-US", zone), plain);
        // The year shows outside 2026 (docs/decisions/2026-11-27-dates-outside-the-current-year-show-the-year.md).
        const year = plain.startsWith("2026-") ? {} : { year: "numeric" as const };
        const expected = new Intl.DateTimeFormat("en-US", { timeZone: "UTC", weekday: "short", day: "numeric", month: "short", ...year }).format(d);
        expect(shown).toBe(expected);
      }),
    );
  });

  it("formats in each locale's own conventions", () => {
    expect(formatPlainDate(intl("de-CH"), "2026-11-28")).toBe(
      new Intl.DateTimeFormat("de-CH", { timeZone: "UTC", weekday: "short", day: "numeric", month: "short" }).format(new Date("2026-11-28T00:00:00Z")),
    );
    const outputs = new Set(LOCALES.map((locale) => formatPlainDate(intl(locale), "2026-11-28")));
    expect(outputs.size).toBeGreaterThan(6);
  });

  it("shows an instant in the user's time zone", () => {
    const at = "2026-11-25T10:42:00+00:00";
    expect(formatInstant(intl("en-GB", "Europe/Helsinki"), at)).toBe(
      new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeStyle: "short", timeZone: "Europe/Helsinki" }).format(new Date(at)),
    );
  });

  it("joins a due date and its time the locale's way, in one Intl call", () => {
    const both = (locale: string) =>
      new Intl.DateTimeFormat(locale, { timeZone: "UTC", weekday: "short", day: "numeric", month: "short", hour: "numeric", minute: "2-digit" }).format(
        new Date("2026-11-28T15:00:00Z"),
      );
    for (const locale of LOCALES) expect(formatDue(intl(locale, "Pacific/Kiritimati"), "2026-11-28", "15:00")).toBe(both(locale));
    expect(formatDue(intl("fi"), "2026-11-28", "15:00")).toContain("klo");
    expect(formatDue(intl("en-US"), "2026-11-28", null)).toBe(formatPlainDate(intl("en-US"), "2026-11-28"));
  });

  it("shows the year in chips and day headings only outside the current year (R-3.6.13, R-3.6.30)", () => {
    // Regression: a task due next year was headed like one this year.
    for (const locale of LOCALES) {
      const i = intl(locale);
      expect(formatPlainDate(i, "2026-11-30")).not.toContain("2026");
      expect(formatDayHeading(i, "2026-11-30")).not.toContain("2026");
      expect(formatDue(i, "2026-11-30", "15:00")).not.toContain("2026");
      expect(formatPlainDate(i, "2027-11-30")).toContain("2027");
      expect(formatDayHeading(i, "2027-11-30")).toContain("2027");
      expect(formatDue(i, "2027-11-30", "15:00")).toContain("2027");
      expect(formatPlainDate(i, "2025-11-24")).toContain("2025");
    }
    expect(formatDayHeading(intl("en-GB"), "2027-11-30")).toBe("Tuesday, 30 November 2027");
    expect(formatDayHeading(intl("en-GB"), "2026-11-30")).toBe("Monday 30 November");
  });

  it("passes through what isn't a date rather than inventing one", () => {
    expect(formatPlainDate(intl("en-US"), "someday")).toBe("someday");
    expect(formatInstant(intl("en-US"), "soon")).toBe("soon");
  });
});

describe("R-3.1.62: token values as the viewer reads them", () => {
  restoreZoneAfterEach();

  it("formats a date value on the device's clock, and what is no date as written", () => {
    process.env["TZ"] = "Asia/Kolkata";
    const i = intl("en-GB");
    expect(formatDateValue(i, "2026-11-28T12:00Z")).toBe(formatDue(i, "2026-11-28", "17:30"));
    expect(formatDateValue(i, "2026-11-28T12:00")).toBe(formatDue(i, "2026-11-28", "12:00"));
    expect(formatDateValue(i, "2026-11-28")).toBe(formatDue(i, "2026-11-28", null));
    expect(formatDateValue(i, "someday")).toBe("someday");
  });

  it("reads Z and offset times on the device's clock, the rest as written", () => {
    process.env["TZ"] = "Asia/Kolkata";
    expect(localParts("2026-11-28T12:00Z")).toEqual({ date: "2026-11-28", time: "17:30" });
    expect(localParts("2026-11-28T20:00Z")).toEqual({ date: "2026-11-29", time: "01:30" });
    expect(localParts("2026-11-28T12:00+01:00")).toEqual({ date: "2026-11-28", time: "16:30" });
    expect(localParts("2026-11-28T12:00")).toEqual({ date: "2026-11-28", time: "12:00" });
    expect(localParts("2026-11-28")).toEqual({ date: "2026-11-28", time: null });
    expect(localParts("tomorrow")).toBeNull();
    expect(localParts("2026-11-28T12:00z")).toBeNull();
  });

  it("gives the instant's own local date and time in every zone (property)", () => {
    for (const z of ["Europe/London", "Europe/Berlin", "America/New_York", "Asia/Kolkata", "Pacific/Auckland"]) {
      process.env["TZ"] = z;
      fc.assert(
        fc.property(fc.integer({ min: 0, max: 130 * 365 * 24 * 60 }), (minutes) => {
          const at = new Date(minutes * 60_000);
          const value = `${at.toISOString().slice(0, 16)}Z`;
          const parts = localParts(value);
          const pad = (n: number) => String(n).padStart(2, "0");
          expect(parts).toEqual({
            date: `${String(at.getFullYear()).padStart(4, "0")}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`,
            time: `${pad(at.getHours())}:${pad(at.getMinutes())}`,
          });
          // Back to an instant on the device's clock: the same minute, unless it is the second
          // pass of a repeated hour.
          const back = new Date(`${parts?.date ?? ""}T${parts?.time ?? ""}:00`);
          expect(Math.abs(back.getTime() - at.getTime()) % 3_600_000).toBe(0);
        }),
      );
    }
  });
});

describe("R-3.6.7: a fixed date format writes the date in its digits (docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md)", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(THIS_YEAR);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps the language's weekday, time and joining around the digits", () => {
    expect(formatPlainDate(intl("en-US"), "2026-11-28", "dmy-dot")).toBe("Sat, 28.11.2026");
    expect(formatPlainDate(intl("de-CH"), "2026-11-28", "mdy")).toBe("Sa., 11/28/2026");
    expect(formatDue(intl("en-US"), "2026-11-28", "15:00", "ymd")).toBe("Sat, 2026-11-28, 3:00 PM");
    expect(formatDue(intl("fi"), "2026-11-28", "15:00", "dmy-slash")).toContain("28/11/2026");
    expect(formatDue(intl("fi"), "2026-11-28", "15:00", "dmy-slash")).toContain("klo");
    expect(formatDateValue(intl("en-GB"), "2026-11-28T15:00", "mdy")).toBe(formatDue(intl("en-GB"), "2026-11-28", "15:00", "mdy"));
    expect(formatPlainDate(intl("en-US"), "someday", "mdy")).toBe("someday");
  });

  it("writes an instant's date on the device's clock in the format", () => {
    const at = "2026-11-28T23:30:00Z";
    expect(formatInstant(intl("en-GB", "Europe/Helsinki"), at, "ymd")).toBe("2026-11-29, 01:30");
    expect(formatInstant(intl("en-US", "UTC"), at, "dmy-dot")).toBe("28.11.2026, 11:30 PM");
  });

  it("writes the days of Insights (a last change, a chart's days) in the format too", () => {
    // An instant's day on the device's clock, without its time.
    expect(formatInstantDay(intl("en-GB", "Europe/Helsinki"), "2026-11-28T23:30:00Z", "ymd")).toBe("2026-11-29");
    expect(formatInstantDay(intl("de-DE", "UTC"), "2026-01-05T10:00:00Z", "mdy")).toBe("01/05/2026");
    expect(formatInstantDay(intl("en-US", "UTC"), "2026-01-05T10:00:00Z")).toBe("Jan 5, 2026");
    expect(formatInstantDay(intl("en-US"), "never")).toBe("never");
    // A chart's table row: the day in full.
    expect(formatPlainDay(intl("en-US", "Pacific/Pago_Pago"), "2026-11-23")).toBe("Nov 23, 2026");
    expect(formatPlainDay(intl("fi"), "2026-11-23", "ymd")).toBe("2026-11-23");
    expect(formatPlainDay(intl("en-US"), "x", "ymd")).toBe("x");
    // A chart's axis and bars: day and month, the year outside this one
    // (docs/decisions/2026-11-27-dates-outside-the-current-year-show-the-year.md).
    expect(formatShortDay(intl("en-US", "Pacific/Pago_Pago"), "2026-11-23")).toBe("Nov 23");
    expect(formatShortDay(intl("en-US"), "2025-11-23")).toBe("Nov 23, 2025");
    expect(formatShortDay(intl("en-GB"), "2025-11-23", "dmy-dot")).toBe("23.11.2025");
    expect(formatShortDay(intl("en-US"), "x")).toBe("x");
  });

  it("follows the language unchanged when the setting does", () => {
    for (const locale of LOCALES) {
      expect(formatPlainDate(intl(locale), "2026-11-28", "language")).toBe(formatPlainDate(intl(locale), "2026-11-28"));
      expect(formatDue(intl(locale), "2026-11-28", "15:00", "language")).toBe(formatDue(intl(locale), "2026-11-28", "15:00"));
    }
  });
});

describe("R-3.6.82: how long ago, through Intl.RelativeTimeFormat", () => {
  const now = Date.parse("2026-11-30T12:00:00Z");
  const at = (seconds: number) => new Date(now - seconds * 1000).toISOString();
  it("words the nearest unit in the user's language, then gives the instant", () => {
    const en = intl("en-US");
    expect(formatAgo(en, at(10), now)).toBe("now");
    expect(formatAgo(en, at(120), now)).toBe("2 minutes ago");
    expect(formatAgo(en, at(3 * 3600), now)).toBe("3 hours ago");
    expect(formatAgo(en, at(30 * 3600), now)).toBe("yesterday");
    expect(formatAgo(en, at(5 * 86400), now)).toBe("5 days ago");
    expect(formatAgo(en, at(40 * 86400), now)).toBe(formatInstant(en, at(40 * 86400)));
    expect(formatAgo(intl("de-DE"), at(120), now)).toBe("vor 2 Minuten");
    expect(formatAgo(en, "not a time", now)).toBe("not a time");
  });

  it("counts days as calendar days in the viewer's zone, not as rounded hours", () => {
    const utc = intl("en-US", "UTC");
    // Late in the evening, a change from early the same day is still today: in hours.
    const evening = Date.parse("2026-11-30T23:30:00Z");
    expect(formatAgo(utc, "2026-11-30T01:00:00Z", evening)).toBe("22 hours ago");
    // Just after midnight, 30 hours back is the day before yesterday.
    const night = Date.parse("2026-11-30T01:00:00Z");
    expect(formatAgo(utc, "2026-11-28T19:00:00Z", night)).toBe("2 days ago");
    expect(formatAgo(utc, "2026-11-29T00:30:00Z", night)).toBe("yesterday");
    // The same instants read in another zone count that zone's days.
    expect(formatAgo(intl("en-US", "Europe/Helsinki"), "2026-11-30T01:00:00Z", evening)).toBe("yesterday");
  });

  it("never throws and is never empty, in any locale", () => {
    fc.assert(
      fc.property(fc.constantFrom(...LOCALES), fc.integer({ min: -10 * 86400, max: 400 * 86400 }), (locale, seconds) => {
        expect(formatAgo(intl(locale), at(seconds), now)).not.toBe("");
      }),
    );
  });
});
