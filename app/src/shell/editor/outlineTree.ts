// SPDX-License-Identifier: AGPL-3.0-or-later
// The note's outline (R-3.6.101; docs/proposals/notes-round.md §3.4): its headings as the core
// parsed them (`ParsedNote.headings`, the parse the editor already runs on every edit), nested
// by level, and which one the view's top is in. Nothing here reads markdown (E12).
import type { Heading } from "../../core/types";

/** A heading in the outline, with the headings under it. */
export interface OutlineItem {
  /** Its index in the parse's headings: the order the list is walked in. */
  readonly index: number;
  readonly level: number;
  readonly text: string;
  /** 1-based, as the core gives it. */
  readonly line: number;
  readonly children: readonly OutlineItem[];
}

/**
 * The headings nested by level: each under the nearest heading above it with a lower level, so a
 * skipped level (an H3 right after an H1) nests one deep, and screen readers announce the depth.
 */
export function outlineTree(headings: readonly Heading[]): readonly OutlineItem[] {
  interface Open {
    readonly level: number;
    readonly children: OutlineItem[];
  }
  const root: OutlineItem[] = [];
  const stack: Open[] = [];
  headings.forEach((heading, index) => {
    while (stack.length > 0 && (stack[stack.length - 1]?.level ?? 0) >= heading.level) stack.pop();
    const children: OutlineItem[] = [];
    const item: OutlineItem = { index, level: heading.level, text: heading.text, line: heading.line, children };
    (stack[stack.length - 1]?.children ?? root).push(item);
    stack.push({ level: heading.level, children });
  });
  return root;
}

/**
 * The heading the line `top` (1-based, the first line in view) is in: the last one starting at
 * or above it; null above the first heading or without headings.
 */
export function currentHeading(headings: readonly Heading[], top: number): number | null {
  let found: number | null = null;
  for (const [index, heading] of headings.entries()) {
    if (heading.line > top) break;
    found = index;
  }
  return found;
}

/**
 * How far a scroll may stop short of a line and still put it at the view's top (px). A jump puts
 * the heading's line at the top, but the scroll position is whole pixels and the line's top often
 * isn't: WebKit leaves it up to a pixel below, where the height at the top is the blank line
 * before it, and the outline marked the heading above as current (R-3.6.101; found 2026-12-11).
 */
export const VIEW_TOP_SLACK_PX = 2;

/** The height in the document, from its top, that the view's top shows: `visible` (the scroller's top on screen) less where the document starts, with {@link VIEW_TOP_SLACK_PX}; never negative. */
export function viewTopHeight(visible: number, documentTop: number): number {
  return Math.max(0, visible - documentTop + VIEW_TOP_SLACK_PX);
}

/** Whether two parses' headings would draw the same outline: the list is kept while they do. */
export function sameOutline(a: readonly Heading[], b: readonly Heading[]): boolean {
  return a.length === b.length && a.every((h, i) => h.level === b[i]?.level && h.text === b[i].text && h.line === b[i].line);
}

/** The one field's "Go to heading…" asks the open note's editor through this event (R-3.6.101). */
export const GO_TO_HEADING_EVENT = "vault:go-to-heading";

export function requestGoToHeading(): void {
  window.dispatchEvent(new Event(GO_TO_HEADING_EVENT));
}

export function onGoToHeadingRequest(listener: () => void): () => void {
  window.addEventListener(GO_TO_HEADING_EVENT, listener);
  return () => {
    window.removeEventListener(GO_TO_HEADING_EVENT, listener);
  };
}
