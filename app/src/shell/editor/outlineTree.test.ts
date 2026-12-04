// SPDX-License-Identifier: AGPL-3.0-or-later
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import type { Heading } from "../../core/types";
import { coreParse } from "../../test/coreParse";
import { currentHeading, outlineTree, sameOutline, type OutlineItem } from "./outlineTree";

const headings = (text: string): readonly Heading[] => coreParse("a.md", text).headings;

/** The tree as `level text` lines, indented by depth. */
const shape = (items: readonly OutlineItem[], depth = 0): string[] => items.flatMap((i) => [`${"  ".repeat(depth)}${String(i.level)} ${i.text}`, ...shape(i.children, depth + 1)]);

describe("R-3.6.101: the outline, from the core's headings", () => {
  it("nests the headings by level, a skipped level one deep, markup as the core removes it", () => {
    const text = "# Plan\n\n## Goals\n\n### **Must**\n\nx\n\n## Risks\n\n#### Deep\n\n# Appendix\n\nSetext\n---\n";
    expect(shape(outlineTree(headings(text)))).toEqual(["1 Plan", "  2 Goals", "    3 Must", "  2 Risks", "    4 Deep", "1 Appendix", "  2 Setext"]);
    expect(outlineTree([])).toEqual([]);
  });

  it("keeps every heading once, in the parse's order, under a heading of a lower level", () => {
    fc.assert(
      fc.property(fc.array(fc.integer({ min: 1, max: 6 }), { maxLength: 40 }), (levels) => {
        const text = levels.map((level, i) => `${"#".repeat(level)} H${String(i)}\n\ntext\n`).join("\n");
        const parsed = headings(text);
        const flat: OutlineItem[] = [];
        const walk = (items: readonly OutlineItem[], parent: number) => {
          for (const item of items) {
            expect(item.level).toBeGreaterThan(parent);
            flat.push(item);
            walk(item.children, item.level);
          }
        };
        walk(outlineTree(parsed), 0);
        expect(flat.map((i) => i.index)).toEqual(parsed.map((_, i) => i));
      }),
    );
  });

  it("marks the heading the view's top is in: the last one at or above its line", () => {
    const parsed = headings("intro\n\n# A\n\ntext\n\n## B\n\ntext\n");
    expect(parsed.map((h) => h.line)).toEqual([3, 7]);
    expect(currentHeading(parsed, 1)).toBeNull();
    expect(currentHeading(parsed, 3)).toBe(0);
    expect(currentHeading(parsed, 6)).toBe(0);
    expect(currentHeading(parsed, 7)).toBe(1);
    expect(currentHeading(parsed, 100)).toBe(1);
    expect(currentHeading([], 5)).toBeNull();
    fc.assert(
      fc.property(fc.uniqueArray(fc.integer({ min: 1, max: 500 }), { maxLength: 30 }), fc.integer({ min: 1, max: 600 }), (lines, top) => {
        const sorted = [...lines].sort((a, b) => a - b).map((line) => ({ level: 2, text: "h", line, span: { start: 0, end: 0 }, marker_span: { start: 0, end: 0 } }));
        const at = currentHeading(sorted, top);
        if (at === null) expect(sorted.every((h) => h.line > top)).toBe(true);
        else {
          expect(sorted[at]?.line).toBeLessThanOrEqual(top);
          expect(sorted[at + 1] === undefined || (sorted[at + 1]?.line ?? 0) > top).toBe(true);
        }
      }),
    );
  });

  it("keeps the list while a parse's headings read the same", () => {
    const a = headings("# A\n\n## B\n");
    expect(sameOutline(a, headings("# A\n\n## B\n\nmore text\n"))).toBe(true);
    expect(sameOutline(a, headings("# A\n\n## C\n"))).toBe(false);
    expect(sameOutline(a, headings("# A\n\n### B\n"))).toBe(false);
    expect(sameOutline(a, headings("# A\n\n\n## B\n"))).toBe(false);
    expect(sameOutline(a, headings("# A\n"))).toBe(false);
  });
});
