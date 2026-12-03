// SPDX-License-Identifier: AGPL-3.0-or-later
// Windowed rendering for long task lists (R-3.6.14): only the items in and near view are in the
// DOM, with spacers standing in for the rest, so a list of 50,000 tasks stays responsive. The
// arithmetic is here, pure; ./useVirtualList.ts measures and scrolls.

/** A run of item indices, `start` included and `end` not. */
export interface Range {
  readonly start: number;
  readonly end: number;
}

/** The tops of the items, from their heights: `offsets[i]` is item i's top, `offsets[n]` the total. */
export function offsetsOf(heights: readonly number[]): Float64Array {
  const offsets = new Float64Array(heights.length + 1);
  for (let i = 0; i < heights.length; i += 1) offsets[i + 1] = (offsets[i] ?? 0) + Math.max(0, heights[i] ?? 0);
  return offsets;
}

/** The first item whose bottom is below `y` (the item at `y`); `n` when `y` is past the end. */
function itemAt(offsets: Float64Array, y: number): number {
  const n = offsets.length - 1;
  let lo = 0;
  let hi = n;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if ((offsets[mid + 1] ?? 0) <= y) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** The items that overlap the band `[top, bottom)`, widened by `overscan` items on each side. */
export function rangeIn(offsets: Float64Array, top: number, bottom: number, overscan: number): Range {
  const n = offsets.length - 1;
  const first = itemAt(offsets, top);
  let last = first;
  while (last < n && (offsets[last] ?? 0) < bottom) last += 1;
  return { start: Math.max(0, first - overscan), end: Math.min(n, Math.max(last, first) + overscan) };
}

/**
 * The runs to render: `range` plus each pinned index (the selected row stays in the DOM, so the
 * list's active descendant always exists), as sorted, disjoint runs within `[0, count)`.
 */
export function runsOf(range: Range, pinned: readonly number[], count: number): readonly Range[] {
  const all = [range, ...pinned.filter((i) => Number.isInteger(i) && i >= 0 && i < count).map((i) => ({ start: i, end: i + 1 }))]
    .map((r) => ({ start: Math.max(0, r.start), end: Math.min(count, r.end) }))
    .filter((r) => r.start < r.end)
    .sort((a, b) => a.start - b.start);
  const runs: Range[] = [];
  for (const r of all) {
    const last = runs.at(-1);
    if (last !== undefined && r.start <= last.end) runs[runs.length - 1] = { start: last.start, end: Math.max(last.end, r.end) };
    else runs.push(r);
  }
  return runs;
}
