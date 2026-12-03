// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { PlainDate } from "../../core/types";
import { addDays, dueState, localDate } from "./dates";

const date = fc.date({ min: new Date("1971-01-01T00:00:00Z"), max: new Date("2199-12-31T00:00:00Z"), noInvalidDate: true }).map((d) => d.toISOString().slice(0, 10) as PlainDate);

describe("floating-date arithmetic", () => {
  it("adds and subtracts days across months and years", () => {
    expect(addDays("2026-12-31" as PlainDate, 1)).toBe("2027-01-01");
    expect(addDays("2028-02-28" as PlainDate, 1)).toBe("2028-02-29");
    expect(addDays("2026-03-01" as PlainDate, -1)).toBe("2026-02-28");
    fc.assert(
      fc.property(date, fc.integer({ min: -400, max: 400 }), (d, n) => {
        expect(addDays(addDays(d, n), -n)).toBe(d);
        expect(addDays(d, n) > d).toBe(n > 0 ? true : n < 0 ? false : addDays(d, n) > d);
      }),
    );
  });

  it("knows overdue, today and future", () => {
    const today = "2026-11-25" as PlainDate;
    expect(dueState("2026-11-24" as PlainDate, today)).toBe("overdue");
    expect(dueState(today, today)).toBe("today");
    expect(dueState("2026-12-01" as PlainDate, today)).toBe("future");
  });

  it("reads today from the device's local calendar", () => {
    expect(localDate(new Date(2026, 10, 25, 23, 59))).toBe("2026-11-25");
    expect(localDate(new Date(2026, 0, 1, 0, 0))).toBe("2026-01-01");
  });
});
