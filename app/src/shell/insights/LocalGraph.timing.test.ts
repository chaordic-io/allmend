// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.125 (insights §3.1 budget: "the local graph opens in under 200 ms"), measured without
// coverage (src/test/timing.ts; decision 2026-11-30-timing-claims-are-measured-without-coverage-instrumentation):
// at the local graph's bound, 300 nodes, its drawing appears and its layout settles within 200 ms,
// judged by the best of 5 runs: a busy machine only adds time (src/test/timing.ts `best`; it took
// 1.9 s against the median rule in a gate run beside other jobs, 2026-12-03).
import { act, render } from "@testing-library/react";
import { createElement } from "react";
import { describe, expect, it } from "vitest";
import type { GraphNode, NotePath, Subgraph } from "../../core/types";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { createFakePlatform } from "../../test/render";
import { best, UNDER_COVERAGE, withinBudget } from "../../test/timing";
import { GraphSvg } from "./GraphSvg";
import { layoutInput } from "./graphModel";
import { seeded, settledLayout } from "./layout";
import { LOCAL_GRAPH_MAX_NODES } from "./LocalGraph";

/** A neighbourhood at the bound: the centre, its links, their links, about three edges a node. */
function neighbourhood(n: number): Subgraph {
  const random = seeded(42);
  const nodes: GraphNode[] = Array.from({ length: n }, (_, i) => ({
    kind: "note",
    path: `n${String(i)}.md` as NotePath,
    task: null,
    title: `Note ${String(i)}`,
    status: null,
    depth: i === 0 ? 0 : i < 40 ? 1 : 2,
    backlinks: Math.floor(random() * 20),
    notes: 1,
  }));
  const edges = [];
  for (let i = 1; i < n; i += 1) {
    edges.push({ from: i < 40 ? 0 : 1 + Math.floor(random() * 39), to: i, kind: "link" as const, count: 1 });
    for (let k = 0; k < 2; k += 1) edges.push({ from: i, to: Math.floor(random() * n), kind: "link" as const, count: 1 });
  }
  // The core counts the links between two nodes on one edge: no pair twice.
  const seen = new Set<string>();
  const unique = edges.filter((e) => {
    const key = `${String(e.from)}-${String(e.to)}`;
    if (e.from === e.to || seen.has(key)) return false;
    seen.add(key);
    return true;
  });
  return { nodes, edges: unique, truncated: false, clustered: false, matched: n };
}

describe("R-3.6.125: the local graph at its bound, timed", () => {
  const graph = neighbourhood(LOCAL_GRAPH_MAX_NODES);

  it.skipIf(UNDER_COVERAGE)("settles the layout of 300 nodes within 200 ms", () => {
    settledLayout(layoutInput(graph, true, 1));
    const times: number[] = [];
    for (let run = 0; run < 5; run += 1) {
      const started = performance.now();
      settledLayout(layoutInput(graph, true, run));
      times.push(performance.now() - started);
    }
    withinBudget("settling the layout of 300 nodes (best of 5)", best(times), 200, times.map((t) => t.toFixed(1)).join(", "));
  });

  it.skipIf(UNDER_COVERAGE)("draws 300 nodes and their edges within 100 ms", () => {
    const times: number[] = [];
    for (let run = 0; run < 5; run += 1) {
      const started = performance.now();
      // In the platform's provider, where a layout worker's failure is reported.
      const drawing = createElement(GraphSvg, { graph, seed: `s${String(run)}`, label: "graph", hrefOf: () => "#/notes/x.md", nameOf: (i: number) => `Note ${String(i)}` });
      const view = render(createElement(PlatformProvider, { platform: createFakePlatform(), children: drawing }));
      times.push(performance.now() - started);
      expect(view.container.querySelectorAll("a")).toHaveLength(LOCAL_GRAPH_MAX_NODES);
      act(() => {
        view.unmount();
      });
    }
    withinBudget("drawing 300 nodes and their edges (best of 5)", best(times), 100, times.map((t) => t.toFixed(1)).join(", "));
  });
});
