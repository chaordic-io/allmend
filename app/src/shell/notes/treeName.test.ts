// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.152: a long name in the notes tree is shortened in its middle, its end kept; deep folders
// indent less per level after the first few.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { DEEP_STEP, FULL_LEVELS, FULL_STEP, indentOf, rowTooltip, splitName, SPLIT_FROM, TAIL_MAX } from "./treeName";

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
const characters = (text: string) => Array.from(segmenter.segment(text)).length;

describe("R-3.6.152: a row's name", () => {
  it("keeps a short name whole and splits a long one, its end kept", () => {
    expect(splitName("Ideas")).toEqual({ head: "Ideas", space: "", tail: "" });
    expect(splitName("Meeting notes 1")).toEqual({ head: "Meeting notes 1", space: "", tail: "" });
    // A seam on a space keeps the space apart, between the parts.
    expect(splitName("Quarterly planning meeting 2026-12-03")).toEqual({ head: "Quarterly planning meeting", space: " ", tail: "2026-12-03" });
    expect(splitName("Weekly review 2026")).toEqual({ head: "Weekly revie", space: "", tail: "w 2026" });
    expect(splitName("report-final-v2.pdf")).toEqual({ head: "report-final-", space: "", tail: "v2.pdf" });
  });

  it("never changes the name, splits a character in two or puts a space at a part's edge (property)", () => {
    const spaced = fc.string({ unit: fc.constantFrom("a", "b", " ", " ", "😀", "é", "-"), maxLength: 80 });
    const any = fc.string({ unit: "grapheme-composite", maxLength: 80 });
    fc.assert(
      fc.property(fc.oneof(spaced, any), (name) => {
        const { head, space, tail } = splitName(name);
        expect(head + space + tail).toBe(name);
        if (Array.from(name).length < SPLIT_FROM) expect(tail).toBe("");
        expect(Array.from(tail).length).toBeLessThanOrEqual(TAIL_MAX);
        expect(space.trim()).toBe("");
        if (tail === "") expect(head).toBe(name);
        else {
          expect(head).not.toBe("");
          expect(/\s$/u.test(head)).toBe(false);
          expect(/^\s/u.test(tail)).toBe(false);
        }
        // No lone surrogate at a seam.
        expect(/[\uD800-\uDBFF]$/.test(head)).toBe(false);
        expect(/^[\uDC00-\uDFFF]/.test(tail)).toBe(false);
      }),
    );
  });

  it("keeps a decomposed accent, an emoji sequence and a flag whole at the seam", () => {
    // "Renée" written apart (e + U+0301): 32 code points, 31 characters; the tail must not start at the accent.
    const renee = "Quarterly reviews Rene\u0301e 2026-12";
    expect(splitName(renee)).toEqual({ head: "Quarterly reviews Ren", space: "", tail: "e\u0301e 2026-12" });
    const family = "Family notes 2026 👨\u200D👩\u200D👧 trip";
    const { tail } = splitName(family);
    expect(tail.startsWith("\u200D")).toBe(false);
    expect(characters(tail)).toBeLessThanOrEqual(TAIL_MAX);
    // Fifteen characters but more code points: short, so never split.
    expect(splitName("🇨🇭🇨🇭🇨🇭🇨🇭🇨🇭 summary")).toEqual({ head: "🇨🇭🇨🇭🇨🇭🇨🇭🇨🇭 summary", space: "", tail: "" });
  });

  it("says the whole name and its path as its tooltip", () => {
    expect(rowTooltip("Launch plan", "projects/Website relaunch/Launch plan.md")).toBe("Launch plan\nprojects/Website relaunch/Launch plan.md");
    expect(rowTooltip("projects", "projects")).toBe("projects");
    expect(rowTooltip("index", "")).toBe("index");
  });
});

describe("R-3.6.152: a row's indent", () => {
  it("steps 14 px for the first three levels, then 6 px", () => {
    expect([0, 1, 2, 3, 4, 5, 10].map(indentOf)).toEqual([4, 18, 32, 46, 52, 58, 88]);
  });

  it("grows with depth, by the full step for the first levels and the deep step after (property)", () => {
    fc.assert(
      fc.property(fc.integer({ min: 0, max: 200 }), (depth) => {
        const step = indentOf(depth + 1) - indentOf(depth);
        expect(step).toBe(depth < FULL_LEVELS ? FULL_STEP : DEEP_STEP);
      }),
    );
  });
});
