// SPDX-License-Identifier: AGPL-3.0-or-later
import { renderHook } from "@testing-library/react";
import fc from "fast-check";
import { describe, expect, it, vi } from "vitest";
import type { GraphNode, NotePath, Subgraph } from "../../core/types";
import { byProminence, labelOf, LABEL_LENGTH, layoutInput, neighboursOf, nodeKey, radiusOf, relationsOf, startFrom, useStableGraph } from "./graphModel";

const note = (path: string, extra: Partial<GraphNode> = {}): GraphNode => ({ kind: "note", path: path as NotePath, task: null, title: path.replace(/\.md$/, ""), status: null, depth: 1, backlinks: 0, notes: 1, ...extra });

describe("R-3.6.125: what the local graph draws from the core's answer", () => {
  // Centre c; a links to c; c links to b; d both ways; c's task links to e; f two links away.
  const graph: Subgraph = {
    nodes: [
      note("c.md", { depth: 0 }),
      note("a.md"),
      note("b.md"),
      note("d.md"),
      { ...note("c.md", { depth: 0 }), kind: "task", task: 0, title: "Call", notes: 0 },
      note("e.md"),
      note("f.md", { depth: 2 }),
    ],
    edges: [
      { from: 1, to: 0, kind: "link", count: 1 },
      { from: 0, to: 2, kind: "link", count: 1 },
      { from: 0, to: 3, kind: "link", count: 2 },
      { from: 3, to: 0, kind: "link", count: 1 },
      { from: 4, to: 5, kind: "task", count: 1 },
      { from: 6, to: 1, kind: "link", count: 1 },
    ],
    truncated: false,
    clustered: false,
    matched: 6,
  };

  it("says how each node relates to the centre (its text alternative), a link in one of its tasks counting as its own", () => {
    expect(relationsOf(graph)).toEqual([null, "in", "out", "both", "task", "out", "far"]);
  });

  it("knows each node's neighbours", () => {
    const n = neighboursOf(graph);
    expect([...(n[0] ?? [])].sort()).toEqual([1, 2, 3]);
    expect([...(n[1] ?? [])].sort()).toEqual([0, 6]);
  });

  it("sizes the centre largest, tasks smallest, notes by their links in and clusters by their notes", () => {
    expect(radiusOf(note("x.md"), true)).toBe(10);
    expect(radiusOf({ ...note("x.md"), kind: "task" }, false)).toBe(4);
    expect(radiusOf(note("x.md", { backlinks: 16 }), false)).toBeGreaterThan(radiusOf(note("y.md"), false));
    expect(radiusOf({ ...note("p"), kind: "cluster", notes: 400 }, false)).toBeGreaterThan(radiusOf({ ...note("q"), kind: "cluster", notes: 4 }, false));
    expect(layoutInput(graph, true, 1).pinned).toBe(0);
    expect(layoutInput(graph, false, 1).pinned).toBeNull();
  });

  it("labels a node by its title, a cluster by its folder's last part, cut with an ellipsis", () => {
    expect(labelOf(note("Short.md"))).toBe("Short");
    expect(labelOf({ ...note("projects/web"), kind: "cluster" })).toBe("web");
    const long = labelOf(note(`${"x".repeat(40)}.md`));
    expect(long).toHaveLength(LABEL_LENGTH);
    expect(long.endsWith("…")).toBe(true);
  });

  it("starts a changed graph's nodes where they were drawn, new ones afresh", () => {
    const keys = [nodeKey(note("a.md")), nodeKey(note("new.md"))];
    expect(startFrom(keys, new Map())).toBeNull();
    const start = startFrom(keys, new Map([[keys[0] ?? "", [3, 4] as const]]));
    expect([start?.[0], start?.[1]]).toEqual([3, 4]);
    expect(Number.isNaN(start?.[2])).toBe(true);
  });

  it("never splits an emoji or another character of several code units when it cuts a label", () => {
    const rocket = labelOf(note("Weekly review 2026 wk 4🚀 notes.md"));
    expect(rocket).toBe("Weekly review 2026 wk 4…");
    expect(labelOf(note(`${"x".repeat(22)}🚀🚀 more.md`))).toBe(`${"x".repeat(22)}🚀…`);
    const segments = (text: string) => [...new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(text)].map((s) => s.segment);
    fc.assert(
      fc.property(fc.string({ unit: "grapheme", maxLength: 60 }), (title) => {
        const label = labelOf({ ...note("x.md"), title });
        // Well-formed (no lone surrogate, which encoding refuses), at most the length, and a cut keeps whole characters of the title.
        expect(() => encodeURIComponent(label)).not.toThrow();
        expect(segments(label).length).toBeLessThanOrEqual(LABEL_LENGTH);
        if (label !== title) expect(title.startsWith(label.slice(0, -1))).toBe(true);
      }),
    );
  });

  it("orders nodes by prominence: clusters, then the most linked, then the answer's order", () => {
    const g: Subgraph = {
      ...graph,
      nodes: [note("a.md", { backlinks: 1 }), { ...note("w"), kind: "cluster", notes: 3 }, note("b.md", { backlinks: 5 }), note("c.md", { backlinks: 1 }), { ...note("v"), kind: "cluster", notes: 9 }],
      edges: [],
    };
    expect(byProminence(g)).toEqual([1, 4, 2, 0, 3]);
  });

  it("keeps the last graph while an answer is equal to it, comparing each answer once", () => {
    const { result, rerender } = renderHook(({ answer }: { answer: Subgraph }) => useStableGraph(answer), { initialProps: { answer: graph } });
    expect(result.current).toBe(graph);
    const equal: Subgraph = JSON.parse(JSON.stringify(graph)) as Subgraph;
    const stringify = vi.spyOn(JSON, "stringify");
    rerender({ answer: equal });
    expect(result.current).toBe(graph);
    const once = stringify.mock.calls.length;
    expect(once).toBe(2);
    // Renders with the same answer compare nothing again.
    rerender({ answer: equal });
    rerender({ answer: equal });
    expect(stringify.mock.calls.length).toBe(once);
    stringify.mockRestore();
    const changed: Subgraph = { ...graph, nodes: graph.nodes.slice(1) };
    rerender({ answer: changed });
    expect(result.current).toBe(changed);
  });
});
