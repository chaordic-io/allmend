// SPDX-License-Identifier: AGPL-3.0-or-later
// Graph answers for the insights tests (R-3.10.47): a node with the core's fields, a note by default.
import type { GraphNode, NotePath } from "../core/types";

/** A node at `path` (a note's title its file name), the rest as given. */
export function graphNode(path: string, extra: Partial<GraphNode> = {}): GraphNode {
  return {
    kind: "note",
    path: path as NotePath,
    task: null,
    title: path.replace(/^.*\//, "").replace(/\.md$/, ""),
    status: null,
    depth: 0,
    backlinks: 0,
    notes: 1,
    ...extra,
  };
}
