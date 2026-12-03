// SPDX-License-Identifier: AGPL-3.0-or-later
// What the live view's widgets share (./livePreview.ts, ./tableGrid.ts): their cleanups kept by
// DOM node, a link mark's data attributes and how they read back, and where a click in a drawn
// table cell lands in its text. Reads no markdown (E12): everything comes from the core's spans.
import type { LinkKind, LinkRef, LinkSyntax } from "../../core/types";
import type { TableCellSpec } from "./specs";

/**
 * Each widget's cleanup, by its DOM node. CodeMirror reuses an equal widget's DOM for a new
 * instance and then destroys only the instance it holds (findWidget, Reused.DOM), so a cleanup
 * kept on the instance that drew the node would never run; the node outlives both.
 */
export const widgetCleanups = new WeakMap<HTMLElement, () => void>();

const LINK_KINDS: readonly string[] = ["note", "heading", "task", "embed", "external"] satisfies readonly LinkKind[];
const LINK_SYNTAXES: readonly string[] = ["wiki", "markdown"] satisfies readonly LinkSyntax[];

/** A mark's data attributes: its target and, for a link, what kind it is and how it was written. */
export function markAttributes(target: string, link: LinkRef | undefined): Record<string, string> {
  return link === undefined ? { "data-target": target } : { "data-target": target, "data-kind": link.kind, "data-syntax": link.syntax };
}

/** The link a `.cm-link` element marks, as the core parsed it, or null when it carries none. */
export function linkOf(element: HTMLElement): LinkRef | null {
  const { target, kind, syntax } = element.dataset;
  if (target === undefined || kind === undefined || syntax === undefined) return null;
  if (!LINK_KINDS.includes(kind) || !LINK_SYNTAXES.includes(syntax)) return null;
  return { target, kind: kind as LinkKind, syntax: syntax as LinkSyntax };
}

/** Where a click in a table's cell puts the caret, counted from the table's start (R-3.6.65). */
export function cellOffset(cell: TableCellSpec, part: number | null, offset: number): number {
  const at = part === null ? undefined : cell.parts[part];
  if (at?.kind === "text" && at.from !== undefined) return Math.min(at.from + Math.max(0, Math.min(offset, at.text.length)), cell.to);
  // A link's chip: the caret goes to the link's start, which unfolds it (R-3.6.96).
  if (at?.kind === "link" && at.from !== undefined) return at.from;
  return cell.to;
}

/** The caret's text node and offset at a point, where the browser can tell (inside the editor's shadow root too). */
export function caretAt(root: Node, x: number, y: number): { readonly node: Node; readonly offset: number } | null {
  const doc = document as Document & { caretPositionFromPoint?: (x: number, y: number, options?: { shadowRoots?: ShadowRoot[] }) => { offsetNode: Node; offset: number } | null };
  if (typeof doc.caretPositionFromPoint !== "function") return null;
  const position = doc.caretPositionFromPoint(x, y, root instanceof ShadowRoot ? { shadowRoots: [root] } : undefined);
  return position === null ? null : { node: position.offsetNode, offset: position.offset };
}

/**
 * Where a click at (`x`, `y`) in a drawn cell lands, counted from the table's start: the character
 * clicked in the text part under it where the browser can tell, else the end of the cell's text
 * (decision 2026-11-29-a-click-in-a-drawn-table-cell-maps-through-its-text-parts).
 */
export function clickOffset(cellElement: HTMLElement, cell: TableCellSpec, x: number, y: number): number {
  const caret = caretAt(cellElement.getRootNode(), x, y);
  const partEl = caret !== null && cellElement.contains(caret.node) ? (caret.node instanceof Element ? caret.node : caret.node.parentElement)?.closest<HTMLElement>("[data-part]") : null;
  const part = partEl === null || partEl === undefined ? null : Number(partEl.dataset["part"]);
  return cellOffset(cell, part, caret?.node.nodeType === Node.TEXT_NODE ? caret.offset : Number.MAX_SAFE_INTEGER);
}
