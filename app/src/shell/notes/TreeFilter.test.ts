// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.41: which keys pressed on a tree row type into its filter.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { typesIntoFilter } from "./TreeFilter";

const key = (k: string, mods: Partial<Record<"ctrlKey" | "metaKey" | "altKey", boolean>> = {}) => ({ key: k, ctrlKey: false, metaKey: false, altKey: false, ...mods });

describe("typesIntoFilter", () => {
  it("takes one printable character, never the tree's own keys", () => {
    for (const k of ["a", "Q", "é", "ß", "1", "#", "日"]) expect(typesIntoFilter(key(k), false)).toBe(true);
    for (const k of ["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight", "Home", "End", "Enter", "F2", "F10", "Delete", "ContextMenu", "Escape", "Tab", "Backspace", "Dead", "Process"]) {
      expect(typesIntoFilter(key(k), false)).toBe(false);
      expect(typesIntoFilter(key(k), true)).toBe(false);
    }
  });

  it("a space starts nothing but goes into a filter already started", () => {
    expect(typesIntoFilter(key(" "), false)).toBe(false);
    expect(typesIntoFilter(key(" "), true)).toBe(true);
  });

  it("never takes a key with Ctrl, Cmd or Alt held: those are the app's chords", () => {
    fc.assert(
      fc.property(fc.string({ minLength: 1, maxLength: 3 }), fc.constantFrom("ctrlKey", "metaKey", "altKey"), fc.boolean(), (k, mod, filtering) => {
        expect(typesIntoFilter(key(k, { [mod]: true }), filtering)).toBe(false);
      }),
    );
  });

  it("takes exactly the single characters as the user sees them (graphemes)", () => {
    expect(typesIntoFilter(key("👍🏽"), false)).toBe(true);
    expect(typesIntoFilter(key("e\u0301"), false)).toBe(true);
    fc.assert(
      fc.property(fc.array(fc.string({ minLength: 1, maxLength: 1, unit: "grapheme" }), { minLength: 1, maxLength: 4 }), (parts) => {
        const k = parts.join("");
        const one = Array.from(new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(k)).length === 1;
        expect(typesIntoFilter(key(k), true)).toBe(one);
      }),
    );
  });
});
