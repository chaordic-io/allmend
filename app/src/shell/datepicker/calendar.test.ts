// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { PlainDate, WeekdayName } from "../../core/types";
import { addMonths, monthWeeks, moveByKey, sameMonth, startOfWeek, weekdayOf } from "./calendar";

// The date picker's grid (R-3.6.14; docs/decisions/2026-11-27-our-own-date-picker-and-a-date-format-setting.md).

const d = (s: string) => s as PlainDate;
const WEEKDAYS: readonly WeekdayName[] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

describe("the month grid", () => {
  it("starts each week on the vault's week_start (R-3.3.4)", () => {
    const monday = monthWeeks(d("2026-11-27"), "monday");
    expect(monday[0]?.[0]).toBe("2026-10-26");
    expect(monday.at(-1)?.at(-1)).toBe("2026-12-06");
    expect(monday).toHaveLength(6);
    const sunday = monthWeeks(d("2026-11-27"), "sunday");
    expect(sunday[0]?.[0]).toBe("2026-11-01");
    expect(sunday).toHaveLength(5);
  });

  it("holds every day of the month in whole weeks from week_start (property)", () => {
    const date = fc.date({ min: new Date("1900-01-01T00:00:00Z"), max: new Date("2200-12-31T00:00:00Z"), noInvalidDate: true }).map((x) => d(x.toISOString().slice(0, 10)));
    fc.assert(
      fc.property(date, fc.constantFrom(...WEEKDAYS), (day, start) => {
        const weeks = monthWeeks(day, start);
        const all = weeks.flat();
        expect(weeks.every((w) => w.length === 7)).toBe(true);
        expect(weekdayOf(present(all[0]))).toBe(WEEKDAYS.indexOf(start) === 6 ? 0 : WEEKDAYS.indexOf(start) + 1);
        expect(all.filter((x) => sameMonth(x, day)).length).toBe(new Date(Date.UTC(Number(day.slice(0, 4)), Number(day.slice(5, 7)), 0)).getUTCDate());
        expect(all).toContain(day);
      }),
    );
  });
});

function present<T>(value: T | undefined): T {
  if (value === undefined) throw new Error("expected a value");
  return value;
}

describe("the grid's keys (WAI-ARIA date picker)", () => {
  it("moves a day, a week, a month, a year, and to the week's ends", () => {
    const at = d("2026-01-31");
    expect(moveByKey(at, "ArrowRight", false, "monday")).toBe("2026-02-01");
    expect(moveByKey(at, "ArrowLeft", false, "monday")).toBe("2026-01-30");
    expect(moveByKey(at, "ArrowDown", false, "monday")).toBe("2026-02-07");
    expect(moveByKey(at, "ArrowUp", false, "monday")).toBe("2026-01-24");
    // A shorter month keeps its last day.
    expect(moveByKey(at, "PageDown", false, "monday")).toBe("2026-02-28");
    expect(moveByKey(at, "PageUp", false, "monday")).toBe("2025-12-31");
    expect(moveByKey(d("2028-02-29"), "PageDown", true, "monday")).toBe("2029-02-28");
    expect(moveByKey(at, "PageUp", true, "monday")).toBe("2025-01-31");
    // 31 January 2026 is a Saturday.
    expect(moveByKey(at, "Home", false, "monday")).toBe("2026-01-26");
    expect(moveByKey(at, "End", false, "monday")).toBe("2026-02-01");
    expect(moveByKey(at, "Home", false, "sunday")).toBe("2026-01-25");
    expect(moveByKey(at, "Home", false, "saturday")).toBe("2026-01-31");
    expect(moveByKey(at, "a", false, "monday")).toBeNull();
  });

  it("adds months across years and keeps a date within the calendar", () => {
    expect(addMonths(d("2026-11-30"), 3)).toBe("2027-02-28");
    expect(addMonths(d("2026-03-15"), -15)).toBe("2024-12-15");
    expect(addMonths(d("9999-12-01"), 1)).toBe("9999-12-01");
    expect(startOfWeek(d("2026-11-29"), "monday")).toBe("2026-11-23");
  });
});
