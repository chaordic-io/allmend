// SPDX-License-Identifier: AGPL-3.0-or-later
// The local graph's drawing (R-3.6.125; decision 2026-12-01-graphs-are-drawn-with-d3-force-…):
// SVG, one link element per node, so each node takes the focus, has an accessible name and opens
// with Enter or a click. The layout runs in the worker; its frames move the nodes through their
// attributes (never inline styles), without drawing the page again in React.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { usePlatform } from "../../platform/PlatformProvider";
import type { Subgraph } from "../../core/types";
import { layoutInput, labelOf, neighboursOf, nodeKey, radiusOf, startFrom, useStableGraph } from "./graphModel";
import { seedOf } from "./layout";
import { startLayout } from "./layoutClient";
import { arrowDirection, nextNode } from "./spatial";

/** Up to this many nodes, every note shows its label; more show only the centre's. Tasks show theirs, as any node, when it or a neighbour is pointed at or focused. */
export const ALL_LABELS_UP_TO = 12;

/** The margin around the drawn nodes, in layout units. */
const MARGIN = 30;

export function GraphSvg({
  graph: answer,
  seed,
  label,
  hrefOf,
  nameOf,
  atOnce = false,
}: {
  readonly graph: Subgraph;
  /** The layout's seed text (the centre's path): the same graph lays out the same way. */
  readonly seed: string;
  /** The drawing's accessible name. */
  readonly label: string;
  /** Where a node goes when opened. */
  readonly hrefOf: (index: number) => string;
  /** A node's accessible name. */
  readonly nameOf: (index: number) => string;
  /**
   * Drawn once, where the layout settles, with no frames on the way (the local graph, R-3.6.125:
   * step 12k, the owner's question 6 taken as recommended, assumed 2026-12-04, not confirmed):
   * hidden until the layout's last frame. Without it, every frame is drawn as it comes.
   */
  readonly atOnce?: boolean;
}) {
  // A new answer equal to the last (a save elsewhere) draws nothing again.
  const graph = useStableGraph(answer);
  const svg = useRef<SVGSVGElement>(null);
  const nodes = useRef<(HTMLElement | SVGElement | null)[]>([]);
  const edges = useRef<(SVGLineElement | null)[]>([]);
  const positions = useRef<Float64Array>(new Float64Array(graph.nodes.length * 2));
  /** Where each node (by key) was last drawn: a changed graph starts from there. */
  const drawn = useRef(new Map<string, readonly [number, number]>());
  // The node that takes the Tab, by its key, so a new answer never moves it to another node; the
  // centre when none was focused or it is gone.
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const focus = Math.max(
    0,
    focusKey === null ? 0 : graph.nodes.findIndex((node) => nodeKey(node) === focusKey),
  );
  const setFocus = (index: number) => {
    const node = graph.nodes[index];
    setFocusKey(node === undefined ? null : nodeKey(node));
  };
  const platform = usePlatform();
  const [active, setActive] = useState<number | null>(null);
  const neighbours = useMemo(() => neighboursOf(graph), [graph]);

  useEffect(() => {
    const apply = () => {
      const at = positions.current;
      let minX = Infinity;
      let minY = Infinity;
      let maxX = -Infinity;
      let maxY = -Infinity;
      graph.nodes.forEach((node, i) => {
        const x = at[i * 2] ?? 0;
        const y = at[i * 2 + 1] ?? 0;
        const r = radiusOf(node, i === 0);
        minX = Math.min(minX, x - r);
        minY = Math.min(minY, y - r);
        maxX = Math.max(maxX, x + r);
        maxY = Math.max(maxY, y + r);
        nodes.current[i]?.setAttribute("transform", `translate(${x.toFixed(1)} ${y.toFixed(1)})`);
      });
      graph.edges.forEach((e, i) => {
        const line = edges.current[i];
        if (line === null || line === undefined) return;
        line.setAttribute("x1", (at[e.from * 2] ?? 0).toFixed(1));
        line.setAttribute("y1", (at[e.from * 2 + 1] ?? 0).toFixed(1));
        line.setAttribute("x2", (at[e.to * 2] ?? 0).toFixed(1));
        line.setAttribute("y2", (at[e.to * 2 + 1] ?? 0).toFixed(1));
      });
      if (minX <= maxX) {
        const width = maxX - minX + MARGIN * 2;
        const height = maxY - minY + MARGIN * 2;
        svg.current?.setAttribute("viewBox", `${(minX - MARGIN).toFixed(1)} ${(minY - MARGIN).toFixed(1)} ${width.toFixed(1)} ${height.toFixed(1)}`);
      }
    };
    const keys = graph.nodes.map(nodeKey);
    const input = { ...layoutInput(graph, true, seedOf(seed)), start: startFrom(keys, drawn.current) };
    // Drawn at once: hidden (set on the element, not by React, so a re-render never shows it
    // early) until the last frame is in place.
    if (atOnce) svg.current?.setAttribute("visibility", "hidden");
    const run = startLayout(
      input,
      (frame, done) => {
        positions.current = frame;
        if (atOnce && !done) return;
        apply();
        if (atOnce) svg.current?.removeAttribute("visibility");
        keys.forEach((key, i) => drawn.current.set(key, [frame[i * 2] ?? 0, frame[i * 2 + 1] ?? 0]));
      },
      (error, operation) => {
        platform.reportError(error, operation);
      },
    );
    return () => {
      run.cancel();
    };
  }, [graph, seed, platform, atOnce]);

  const onKeyDown = (event: KeyboardEvent) => {
    const direction = arrowDirection(event.key);
    let next: number | null;
    if (direction !== null) next = nextNode(positions.current, focus, direction);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = graph.nodes.length - 1;
    else return;
    event.preventDefault();
    if (next === null) return;
    setFocus(next);
    nodes.current[next]?.focus();
  };

  // What is highlighted: the node pointed at or focused, and its neighbours.
  const lit = active === null ? null : neighbours[active];
  const allLabels = graph.nodes.length <= ALL_LABELS_UP_TO;
  return (
    <svg ref={svg} className="graph-svg" role="group" aria-label={label} viewBox="-100 -100 200 200" preserveAspectRatio="xMidYMid meet" onKeyDown={onKeyDown}>
      <g className="graph-svg__edges" aria-hidden="true">
        {graph.edges.map((e, i) => (
          <line
            key={`${String(e.from)}-${String(e.to)}-${e.kind}`}
            ref={(element) => {
              edges.current[i] = element;
            }}
            className={`graph-edge graph-edge--${e.kind}${active !== null && (e.from === active || e.to === active) ? " graph-edge--lit" : ""}`}
          />
        ))}
      </g>
      <g className="graph-svg__nodes">
        {graph.nodes.map((node, i) => {
          const shown = (allLabels && node.kind !== "task") || i === 0 || i === active || (lit?.has(i) ?? false);
          const dim = lit !== undefined && lit !== null && i !== active && !lit.has(i);
          return (
            <a
              key={nodeKey(node)}
              ref={(element) => {
                nodes.current[i] = element;
              }}
              href={hrefOf(i)}
              tabIndex={i === focus ? 0 : -1}
              aria-label={nameOf(i)}
              className={`graph-node graph-node--${i === 0 ? "centre" : node.kind}${node.status === "done" ? " graph-node--done" : ""}${i === active ? " graph-node--active" : ""}${dim ? " graph-node--dim" : ""}`}
              onFocus={() => {
                setFocus(i);
                setActive(i);
              }}
              onBlur={() => {
                setActive(null);
              }}
              onMouseEnter={() => {
                setActive(i);
              }}
              onMouseLeave={() => {
                setActive(null);
              }}
            >
              <circle r={radiusOf(node, i === 0)} />
              {shown && (
                <text className="graph-node__label" y={-radiusOf(node, i === 0) - 2} textAnchor="middle" aria-hidden="true">
                  {labelOf(node)}
                </text>
              )}
            </a>
          );
        })}
      </g>
    </svg>
  );
}
