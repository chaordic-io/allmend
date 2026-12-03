// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.97, R-3.6.98: where the preview card and the "Link to…" picker go: below their anchor,
// inside the window; above it when there is no room below.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { cardPosition } from "./LinkCard";

const viewport = { width: 1000, height: 800 };

describe("cardPosition", () => {
  it("goes below the anchor where there is room", () => {
    expect(cardPosition({ left: 100, top: 200, bottom: 220 }, viewport)).toEqual({ left: 100, top: 224 });
  });

  it("goes above the anchor near the window's bottom, its bottom edge just over it", () => {
    // Regression (review): it always went below, off the window.
    expect(cardPosition({ left: 100, top: 760, bottom: 780 }, viewport)).toEqual({ left: 100, bottom: 44 });
    // The picker, taller, flips sooner.
    expect(cardPosition({ left: 100, top: 500, bottom: 520 }, viewport, 440)).toEqual({ left: 100, bottom: 304 });
  });

  it("stays below when there is less room above (a short window)", () => {
    expect(cardPosition({ left: 100, top: 100, bottom: 120 }, { width: 1000, height: 300 })).toEqual({ left: 100, top: 124 });
  });

  it("moves left to stay inside the window", () => {
    expect(cardPosition({ left: 900, top: 10, bottom: 30 }, viewport)).toEqual({ left: 676, top: 34 });
  });

  it("whatever the anchor: inside the window's width, and on the side with room for it, or the roomier side", () => {
    fc.assert(
      fc.property(fc.integer({ min: 0, max: 1000 }), fc.integer({ min: 0, max: 780 }), fc.integer({ min: 100, max: 500 }), (left, top, height) => {
        const anchor = { left, top, bottom: top + 20 };
        const place = cardPosition(anchor, viewport, height);
        expect(place.left).toBeGreaterThanOrEqual(4);
        expect(place.left + 320).toBeLessThanOrEqual(viewport.width - 4);
        const below = viewport.height - anchor.bottom - 4;
        const above = anchor.top - 4;
        if ("top" in place) expect(below >= height || below >= above).toBe(true);
        else expect(above > below && below < height).toBe(true);
      }),
    );
  });
});
