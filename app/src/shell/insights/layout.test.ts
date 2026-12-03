// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { layoutFrames, MAX_TICKS, seeded, seedOf, settledLayout, streamFrames, TICKS_PER_FRAME, type LayoutInput } from "./layout";

/** A graph of `n` nodes from its edges' generator values. */
const graphs = fc.integer({ min: 1, max: 40 }).chain((n) =>
  fc.record({
    radii: fc.array(fc.integer({ min: 3, max: 20 }), { minLength: n, maxLength: n }),
    edges: fc.array(fc.tuple(fc.nat({ max: n - 1 }), fc.nat({ max: n - 1 })), { maxLength: n * 3 }),
    pinned: fc.option(fc.constant(0), { nil: null }),
    seed: fc.nat(),
  }),
);

describe("R-3.6.125: the graphs' layout (d3-force, seeded)", () => {
  it("lays the same graph out the same way for the same seed, every position finite", () => {
    fc.assert(
      fc.property(graphs, (input: LayoutInput) => {
        const a = settledLayout(input);
        const b = settledLayout(input);
        expect(a).toEqual(b);
        expect(a.length).toBe(input.radii.length * 2);
        expect([...a].every(Number.isFinite)).toBe(true);
        if (input.pinned === 0) expect([a[0], a[1]]).toEqual([0, 0]);
      }),
      { numRuns: 40 },
    );
  });

  it("streams a first frame before any tick, then settles within the tick bound", () => {
    const input: LayoutInput = { radii: [10, 6, 6, 6], edges: [[0, 1], [0, 2], [2, 3]], pinned: 0, seed: 7 };
    const frames = [...layoutFrames(input)];
    expect(frames.length).toBeGreaterThan(1);
    expect(frames.length - 1).toBeLessThanOrEqual(Math.ceil(MAX_TICKS / TICKS_PER_FRAME));
    // Nodes move apart from where they started.
    expect(frames.at(-1)).not.toEqual(frames[0]);
  });

  it("starts a changed graph from where its nodes were drawn, so it barely moves", () => {
    const base: LayoutInput = { radii: [10, 6, 6, 6, 6], edges: [[0, 1], [0, 2], [0, 3], [3, 4]], pinned: 0, seed: 3 };
    const settled = settledLayout(base);
    const again = settledLayout({ ...base, start: settled });
    const moved = Math.max(...[...again].map((v, i) => Math.abs(v - (settled[i] ?? 0))));
    // A fresh layout moves its nodes from their first arrangement much further.
    const first = [...layoutFrames(base)][0] ?? new Float64Array(0);
    const cold = Math.max(...[...settled].map((v, i) => Math.abs(v - (first[i] ?? 0))));
    expect(moved).toBeLessThan(10);
    expect(moved).toBeLessThan(cold / 2);
  });

  it("streams every frame to the page, the last marked done, and stops when no longer current", () => {
    const input: LayoutInput = { radii: [10, 6, 6], edges: [[0, 1], [1, 2]], pinned: null, seed: 1 };
    const got: boolean[] = [];
    const steps: (() => void)[] = [];
    streamFrames(input, (_, done) => got.push(done), (step) => steps.push(step), () => true);
    while (steps.length > 0) steps.shift()?.();
    expect(got.at(-1)).toBe(true);
    expect(got.slice(0, -1).every((d) => !d)).toBe(true);
    expect(got.length).toBe([...layoutFrames(input)].length);

    const stopped: boolean[] = [];
    let live = true;
    const later: (() => void)[] = [];
    streamFrames(input, (_, done) => stopped.push(done), (step) => later.push(step), () => live);
    live = false;
    while (later.length > 0) later.shift()?.();
    expect(stopped).toEqual([]);
  });

  it("draws an empty graph as no positions", () => {
    expect(settledLayout({ radii: [], edges: [], pinned: null, seed: 0 })).toEqual(new Float64Array(0));
  });

  it("seeds from text and draws random numbers in [0, 1)", () => {
    expect(seedOf("vault|a.md")).toBe(seedOf("vault|a.md"));
    expect(seedOf("vault|a.md")).not.toBe(seedOf("vault|b.md"));
    fc.assert(
      fc.property(fc.nat(), (seed) => {
        const random = seeded(seed);
        for (let i = 0; i < 20; i += 1) {
          const r = random();
          expect(r).toBeGreaterThanOrEqual(0);
          expect(r).toBeLessThan(1);
        }
      }),
    );
  });
});
