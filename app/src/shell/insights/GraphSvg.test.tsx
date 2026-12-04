// SPDX-License-Identifier: AGPL-3.0-or-later
// GraphSvg drawn at once (`atOnce`, the local graph: R-3.6.125, assumed 2026-12-04, not
// confirmed): hidden until the layout settles, then drawn once where it settled; without it,
// every frame is drawn as it comes (the Insights page's graph keeps its settling).
import { render, waitFor } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Subgraph } from "../../core/types";
import { PlatformProvider } from "../../platform/PlatformProvider";
import { graphNode } from "../../test/graphs";
import { createFakePlatform } from "../../test/render";
import { GraphSvg } from "./GraphSvg";

const GRAPH: Subgraph = {
  nodes: [graphNode("a.md", { depth: 0 }), graphNode("b.md", { depth: 1 }), graphNode("c.md", { depth: 1 })],
  edges: [
    { from: 0, to: 1, kind: "link", count: 1 },
    { from: 0, to: 2, kind: "link", count: 1 },
  ],
  truncated: false,
  clustered: false,
  matched: 3,
};

/** Draws the graph; counts the node positions written (one per node per frame drawn). */
function draw(atOnce: boolean) {
  const written = vi.spyOn(Element.prototype, "setAttribute");
  const view = render(
    createElement(PlatformProvider, {
      platform: createFakePlatform(),
      children: createElement(GraphSvg, { graph: GRAPH, seed: "s", label: "graph", hrefOf: () => "#/notes/x.md", nameOf: (i: number) => `Node ${String(i)}`, atOnce }),
    }),
  );
  const transforms = () => written.mock.calls.filter(([name]) => name === "transform").length;
  return { view, transforms, svg: () => view.container.querySelector("svg") };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("GraphSvg", () => {
  it("drawn at once: hidden until the layout settles, then each node placed once", async () => {
    const { svg, transforms } = draw(true);
    expect(svg()).toHaveAttribute("visibility", "hidden");
    await waitFor(() => {
      expect(svg()).not.toHaveAttribute("visibility");
    });
    expect(transforms()).toBe(GRAPH.nodes.length);
    for (const link of svg()?.querySelectorAll("a") ?? []) expect(link.getAttribute("transform")).toMatch(/^translate\(/);
  });

  it("without it, shows every frame as it comes (the Insights page's graph)", async () => {
    const { svg, transforms } = draw(false);
    expect(svg()).not.toHaveAttribute("visibility");
    await waitFor(() => {
      expect(transforms()).toBeGreaterThan(GRAPH.nodes.length * 3);
    });
  });
});
