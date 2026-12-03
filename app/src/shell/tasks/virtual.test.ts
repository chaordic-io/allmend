// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { offsetsOf, rangeIn, runsOf } from "./virtual";

const heights = fc.array(fc.integer({ min: 0, max: 200 }), { maxLength: 300 });

describe("R-3.6.14: the arithmetic of a windowed task list", () => {
  it("offsets are the running sum of the heights", () => {
    fc.assert(
      fc.property(heights, (hs) => {
        const offsets = offsetsOf(hs);
        expect(offsets).toHaveLength(hs.length + 1);
        expect(offsets[0]).toBe(0);
        hs.forEach((h, i) => {
          expect((offsets[i + 1] ?? 0) - (offsets[i] ?? 0)).toBe(h);
        });
      }),
    );
  });

  it("the range holds every item that overlaps the band, and no more than the overscan beyond it", () => {
    fc.assert(
      fc.property(heights, fc.integer({ min: -500, max: 30_000 }), fc.integer({ min: 0, max: 2_000 }), fc.integer({ min: 0, max: 20 }), (hs, top, height, overscan) => {
        const offsets = offsetsOf(hs);
        const bottom = top + height;
        const { start, end } = rangeIn(offsets, top, bottom, overscan);
        expect(0 <= start && start <= end && end <= hs.length).toBe(true);
        const overlaps = (i: number) => (offsets[i + 1] ?? 0) > top && (offsets[i] ?? 0) < bottom;
        hs.forEach((_, i) => {
          if (overlaps(i)) expect(start <= i && i < end).toBe(true);
        });
        // Beyond the overscan nothing that is out of view is rendered.
        const inView = hs.map((_, i) => i).filter(overlaps);
        if (inView.length > 0) {
          expect(start).toBeGreaterThanOrEqual(Math.max(0, (inView[0] ?? 0) - overscan));
          expect(end).toBeLessThanOrEqual(Math.min(hs.length, (inView.at(-1) ?? 0) + 1 + overscan + 1));
        }
      }),
    );
  });

  it("the runs are sorted, disjoint and within the list, and hold the range and every pinned item", () => {
    fc.assert(
      fc.property(
        fc.integer({ min: 0, max: 500 }),
        fc.integer({ min: -10, max: 510 }),
        fc.integer({ min: 0, max: 100 }),
        fc.array(fc.integer({ min: -5, max: 505 }), { maxLength: 4 }),
        (count, start, length, pinned) => {
          const range = { start, end: start + length };
          const runs = runsOf(range, pinned, count);
          runs.forEach((r, i) => {
            expect(0 <= r.start && r.start < r.end && r.end <= count).toBe(true);
            if (i > 0) expect(r.start).toBeGreaterThan(runs[i - 1]?.end ?? 0);
          });
          const covered = (i: number) => runs.some((r) => r.start <= i && i < r.end);
          for (let i = Math.max(0, range.start); i < Math.min(count, range.end); i += 1) expect(covered(i)).toBe(true);
          for (const p of pinned) if (p >= 0 && p < count) expect(covered(p)).toBe(true);
        },
      ),
    );
  });
});
