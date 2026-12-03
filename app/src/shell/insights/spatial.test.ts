// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { arrowDirection, nextNode, type Direction } from "./spatial";

const at = (...points: [number, number][]) => new Float64Array(points.flat());

describe("R-3.6.125: moving between a graph's nodes with the arrows", () => {
  it("reads the arrow keys and nothing else", () => {
    expect(arrowDirection("ArrowLeft")).toBe("left");
    expect(arrowDirection("ArrowDown")).toBe("down");
    expect(arrowDirection("Enter")).toBeNull();
  });

  it("goes to the nearest node that way, straight ahead before one off to the side", () => {
    // 0 at the middle; 1 right, 2 far right, 3 up-right (more aside than ahead), 4 below, 5 left.
    const p = at([0, 0], [10, 1], [30, 0], [5, -20], [0, 15], [-12, 2]);
    expect(nextNode(p, 0, "right")).toBe(1);
    expect(nextNode(p, 1, "right")).toBe(2);
    expect(nextNode(p, 0, "down")).toBe(4);
    expect(nextNode(p, 0, "left")).toBe(5);
    expect(nextNode(p, 0, "up")).toBe(3);
    expect(nextNode(p, 2, "right")).toBeNull();
  });

  it("falls back to any node ahead when none is within the cone", () => {
    const p = at([0, 0], [2, 40]);
    expect(nextNode(p, 0, "right")).toBe(1);
  });

  it("only ever moves in the arrow's direction", () => {
    const points = fc.array(fc.tuple(fc.integer({ min: -100, max: 100 }), fc.integer({ min: -100, max: 100 })), { minLength: 1, maxLength: 30 });
    const directions = fc.constantFrom<Direction>("left", "right", "up", "down");
    fc.assert(
      fc.property(points, directions, (list, direction) => {
        const p = at(...list);
        const next = nextNode(p, 0, direction);
        if (next === null) return;
        const dx = (p[next * 2] ?? 0) - (p[0] ?? 0);
        const dy = (p[next * 2 + 1] ?? 0) - (p[1] ?? 0);
        const ahead = direction === "right" ? dx : direction === "left" ? -dx : direction === "down" ? dy : -dy;
        expect(ahead).toBeGreaterThan(0);
      }),
    );
  });
});
