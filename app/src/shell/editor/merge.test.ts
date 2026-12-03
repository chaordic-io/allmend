// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { applyChange, minimalChange } from "./merge";

const text = fc.string({ unit: "grapheme", maxLength: 30 });

describe("R-3.6.20: an external edit is one minimal change", () => {
  it("turns the old text into the new one", () => {
    fc.assert(
      fc.property(text, text, (a, b) => {
        expect(applyChange(a, minimalChange(a, b))).toBe(b);
      }),
    );
  });

  it("is as small as the edit: an insertion deletes nothing and inserts no more than was added", () => {
    // Where repeated text makes two placements equally small (inserting "X" next to "X"), either
    // is right; what matters is that untouched text, and so a cursor in it, is left alone. (An
    // earlier version of this test assumed the change starts after the given prefix, which fails
    // for repeated text; found by fast-check with ["", "𝆺𝅥", "𝆺𝅥"].)
    fc.assert(
      fc.property(text, text, text, (prefix, middle, suffix) => {
        const change = minimalChange(prefix + suffix, prefix + middle + suffix);
        if (change === null) return;
        // At most one UTF-16 unit on each side is taken in to keep surrogate pairs whole.
        expect(change.to - change.from).toBeLessThanOrEqual(2);
        expect(change.insert.length).toBeLessThanOrEqual(middle.length + 2);
      }),
      { numRuns: 2000 },
    );
    expect(minimalChange("𝆺𝅥", "𝆺𝅥𝆺𝅥")).toEqual({ from: 4, to: 4, insert: "𝆺𝅥" });
  });

  it("never cuts a surrogate pair", () => {
    fc.assert(
      fc.property(text, text, (a, b) => {
        const change = minimalChange(a, b);
        if (change === null) return;
        const low = (s: string, i: number) => {
          const c = s.charCodeAt(i);
          return c >= 0xdc00 && c <= 0xdfff;
        };
        expect(low(a, change.from)).toBe(false);
        expect(low(a, change.to)).toBe(false);
      }),
    );
  });

  it("is null for equal texts", () => {
    expect(minimalChange("same", "same")).toBeNull();
    expect(minimalChange("a🎉b", "a🎊b")).toEqual({ from: 1, to: 3, insert: "🎊" });
  });
});

describe("regression: characters sharing a high surrogate", () => {
  it("inserts the new character without replacing the old one", () => {
    // Found by the property above: 𑂚 and 𑀃 share their first UTF-16 unit.
    expect(minimalChange("𑀃", "𑂚𑀃")).toEqual({ from: 0, to: 0, insert: "𑂚" });
  });
});
