// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { coalescer } from "./coalesce";

describe("R-3.6.154: coalescer (a burst of change events taken in together)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("takes in a single item at once", () => {
    const flushed: number[][] = [];
    const c = coalescer<number>((items) => flushed.push([...items]), 100);
    c.push(1);
    expect(flushed).toEqual([[1]]);
    vi.advanceTimersByTime(1000);
    expect(flushed).toEqual([[1]]);
  });

  it("takes in the rest of a burst together at the end of each window", () => {
    const flushed: number[][] = [];
    const c = coalescer<number>((items) => flushed.push([...items]), 100);
    c.push(1);
    vi.advanceTimersByTime(10);
    c.push(2);
    c.push(3);
    expect(flushed).toEqual([[1]]);
    vi.advanceTimersByTime(90);
    expect(flushed).toEqual([[1], [2, 3]]);
    c.push(4);
    vi.advanceTimersByTime(100);
    expect(flushed).toEqual([[1], [2, 3], [4]]);
    // Quiet for a window: the next is at once again.
    vi.advanceTimersByTime(100);
    c.push(5);
    expect(flushed).toEqual([[1], [2, 3], [4], [5]]);
  });

  it("drops what waits once stopped", () => {
    const flushed: number[][] = [];
    const c = coalescer<number>((items) => flushed.push([...items]), 100);
    c.push(1);
    c.push(2);
    c.stop();
    vi.advanceTimersByTime(1000);
    expect(flushed).toEqual([[1]]);
  });

  it("never loses or reorders an item, and flushes at most once per window", () => {
    fc.assert(
      fc.property(fc.array(fc.integer({ min: 0, max: 250 }), { maxLength: 60 }), (gaps) => {
        const flushed: { at: number; items: number[] }[] = [];
        const c = coalescer<number>((items) => flushed.push({ at: Date.now(), items: [...items] }), 100);
        gaps.forEach((gap, i) => {
          vi.advanceTimersByTime(gap);
          c.push(i);
        });
        vi.advanceTimersByTime(1000);
        expect(flushed.flatMap((f) => f.items)).toEqual(gaps.map((_, i) => i));
        for (let i = 1; i < flushed.length; i++) expect((flushed[i]?.at ?? 0) - (flushed[i - 1]?.at ?? 0)).toBeGreaterThanOrEqual(100);
        c.stop();
      }),
    );
  });
});
