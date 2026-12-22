// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { PlainDate, WeekdayName } from "../../core/types";
import { weekdayOf } from "../datepicker/calendar";
import { addDays } from "./dates";
import { rescheduleDays, SWIPE_COMMIT, SWIPE_SLOP, swipeAxis, swipeDirection, swipeOutcome } from "./swipe";

const date = fc.date({ min: new Date("1971-01-01T00:00:00Z"), max: new Date("2199-12-31T00:00:00Z"), noInvalidDate: true }).map((d) => d.toISOString().slice(0, 10) as PlainDate);
const WEEKDAYS: readonly WeekdayName[] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const distance = fc.integer({ min: -2000, max: 2000 });

describe("R-3.6.172: a swipe's axis", () => {
  it("is undecided while the finger stays within the slop", () => {
    fc.assert(
      fc.property(fc.integer({ min: 1 - SWIPE_SLOP, max: SWIPE_SLOP - 1 }), fc.integer({ min: 1 - SWIPE_SLOP, max: SWIPE_SLOP - 1 }), (dx, dy) => {
        expect(swipeAxis(dx, dy)).toBe("pending");
      }),
    );
  });

  it("is sideways only when the move is more across than down, else a scroll, whichever the direction", () => {
    fc.assert(
      fc.property(distance, distance, (dx, dy) => {
        const axis = swipeAxis(dx, dy);
        if (Math.abs(dx) < SWIPE_SLOP && Math.abs(dy) < SWIPE_SLOP) expect(axis).toBe("pending");
        else expect(axis).toBe(Math.abs(dx) > Math.abs(dy) ? "x" : "y");
        // Mirrored either way, the answer is the same.
        expect(swipeAxis(-dx, dy)).toBe(axis);
        expect(swipeAxis(dx, -dy)).toBe(axis);
      }),
    );
  });

  it("takes a move exactly as far down as across for a scroll", () => {
    expect(swipeAxis(40, 40)).toBe("y");
    expect(swipeAxis(-40, 40)).toBe("y");
  });
});

describe("R-3.6.172: what a swipe does", () => {
  it("right completes and left reschedules, past the commit distance only", () => {
    fc.assert(
      fc.property(distance, (dx) => {
        const outcome = swipeOutcome(dx);
        if (Math.abs(dx) < SWIPE_COMMIT) expect(outcome).toBeNull();
        else expect(outcome).toBe(dx > 0 ? "complete" : "reschedule");
        // The mirrored swipe does the other thing, or nothing as well.
        const mirrored = swipeOutcome(-dx);
        expect(mirrored === null).toBe(outcome === null);
        if (outcome !== null) expect(mirrored).not.toBe(outcome);
      }),
    );
  });

  it("points the way the row is moved, and nowhere at rest", () => {
    expect(swipeDirection(0)).toBeNull();
    expect(swipeDirection(1)).toBe("complete");
    expect(swipeDirection(-1)).toBe("reschedule");
    expect(swipeOutcome(SWIPE_COMMIT)).toBe("complete");
    expect(swipeOutcome(-SWIPE_COMMIT)).toBe("reschedule");
    expect(swipeOutcome(SWIPE_COMMIT - 1)).toBeNull();
  });
});

describe("R-3.6.172: the days a left swipe offers", () => {
  it("are today, tomorrow and the first day of next week by the vault's week start", () => {
    fc.assert(
      fc.property(date, fc.constantFrom(...WEEKDAYS), (today, weekStart) => {
        const days = rescheduleDays(today, weekStart);
        expect(days.today).toBe(today);
        expect(days.tomorrow).toBe(addDays(today, 1));
        // Next week starts on the week's first day, after today and at most a week away.
        expect(weekdayOf(days.nextWeek)).toBe(WEEKDAYS.indexOf(weekStart));
        expect(days.nextWeek > today).toBe(true);
        expect(days.nextWeek <= addDays(today, 7)).toBe(true);
      }),
    );
  });

  it("read next week as quick capture does (a Wednesday, weeks from Monday or Sunday)", () => {
    // crates/vault-core/src/capture/tests.rs: 2026-11-25 is a Wednesday.
    expect(rescheduleDays("2026-11-25" as PlainDate, "monday").nextWeek).toBe("2026-11-30");
    expect(rescheduleDays("2026-11-25" as PlainDate, "sunday").nextWeek).toBe("2026-11-29");
  });
});
