// SPDX-License-Identifier: AGPL-3.0-or-later
// What the graphs draw from the core's answer (R-3.10.47): each node's size, its label, its
// neighbours, and how a neighbour relates to the local graph's centre (its text alternative).
import { useState } from "react";
import type { GraphNode, Subgraph } from "../../core/types";
import type { LayoutInput } from "./layout";

/** A node's drawn radius: the centre largest, a task small, a note or cluster by how linked or big it is. */
export function radiusOf(node: GraphNode, centre: boolean): number {
  if (centre) return 10;
  switch (node.kind) {
    case "task":
      return 4;
    case "cluster":
      return 8 + Math.min(22, Math.sqrt(node.notes) * 1.5);
    case "note":
      return 5 + Math.min(8, Math.sqrt(node.backlinks));
  }
}

/** The layout of a graph answer; `centre` pins the first node (a neighbourhood's centre) at the origin. */
export function layoutInput(graph: Subgraph, centre: boolean, seed: number): LayoutInput {
  return {
    radii: graph.nodes.map((node, i) => radiusOf(node, centre && i === 0)),
    edges: graph.edges.map((e) => [e.from, e.to] as const),
    pinned: centre && graph.nodes.length > 0 ? 0 : null,
    seed,
  };
}

/** The longest label drawn beside a node; a longer title is cut with an ellipsis (its full title is its name). */
export const LABEL_LENGTH = 24;

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/**
 * A node's label as drawn: its title (a cluster: its folder's last part), cut to [`LABEL_LENGTH`]
 * characters as a reader counts them (grapheme clusters), so an emoji or an accented letter is
 * never split.
 */
export function labelOf(node: GraphNode): string {
  const text = node.kind === "cluster" ? (node.path.split("/").filter((p) => p !== "").pop() ?? node.path) : node.title;
  const parts = Array.from(graphemes.segment(text), (s) => s.segment);
  return parts.length > LABEL_LENGTH ? `${parts.slice(0, LABEL_LENGTH - 1).join("")}…` : text;
}

/**
 * The nodes' positions by prominence (R-3.6.127): clusters first, then the most linked, ties in
 * the answer's order. The overview's list shows them in this order and the drawing labels the
 * first of them, so the two never disagree.
 */
export function byProminence(graph: Subgraph): number[] {
  const cluster = (i: number) => (graph.nodes[i]?.kind === "cluster" ? 1 : 0);
  const backlinks = (i: number) => graph.nodes[i]?.backlinks ?? 0;
  return graph.nodes.map((_, i) => i).sort((a, b) => cluster(b) - cluster(a) || backlinks(b) - backlinks(a) || a - b);
}

/** Each node's neighbours, by position. */
export function neighboursOf(graph: Subgraph): readonly ReadonlySet<number>[] {
  const out = graph.nodes.map(() => new Set<number>());
  for (const e of graph.edges) {
    out[e.from]?.add(e.to);
    out[e.to]?.add(e.from);
  }
  return out;
}

/** How a node of a neighbourhood relates to its centre (node 0). */
export type Relation = "in" | "out" | "both" | "task" | "far";

/** Each node's relation to the centre; the centre's own is null. A link written in one of the centre's tasks counts as the centre's. */
export function relationsOf(graph: Subgraph): readonly (Relation | null)[] {
  const centre = (i: number) => i === 0 || (graph.nodes[i]?.kind === "task" && graph.nodes[i].depth === 0);
  return graph.nodes.map((node, i) => {
    if (i === 0) return null;
    if (node.kind === "task" && node.depth === 0) return "task";
    if (node.depth > 1) return "far";
    const outward = graph.edges.some((e) => centre(e.from) && e.to === i);
    const inward = graph.edges.some((e) => e.from === i && centre(e.to));
    return outward && inward ? "both" : inward ? "in" : outward ? "out" : "far";
  });
}

/** A node's identity across answers: its kind, path and task. */
export function nodeKey(node: GraphNode): string {
  return `${node.kind}:${node.path}:${String(node.task)}`;
}

/** Where each of `keys` starts: where it was drawn before, NaN for a node new to the drawing; null when none was drawn. */
export function startFrom(keys: readonly string[], drawn: ReadonlyMap<string, readonly [number, number]>): Float64Array | null {
  if (drawn.size === 0) return null;
  const out = new Float64Array(keys.length * 2).fill(NaN);
  keys.forEach((key, i) => {
    const at = drawn.get(key);
    if (at === undefined) return;
    out[i * 2] = at[0];
    out[i * 2 + 1] = at[1];
  });
  return out;
}

/** The graph as last answered, kept while a new answer is equal to it (so a drawing isn't laid out again for nothing). */
export function useStableGraph(graph: Subgraph): Subgraph {
  // `seen`: the answer last compared with `kept`, so each answer is compared once, not on every render.
  const [state, setState] = useState({ kept: graph, seen: graph });
  if (state.seen === graph) return state.kept;
  const kept = state.kept === graph || JSON.stringify(state.kept) === JSON.stringify(graph) ? state.kept : graph;
  setState({ kept, seen: graph });
  return kept;
}
