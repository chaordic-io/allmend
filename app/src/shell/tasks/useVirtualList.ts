// SPDX-License-Identifier: AGPL-3.0-or-later
// Windowed rendering for long task lists (R-3.6.14), written here rather than taken from a
// library: it is a hundred lines over ./virtual.ts, and the list needs headings between rows and
// a selected row that stays in the DOM, which a generic virtualiser would need adapting for.
import { useCallback, useEffect, useState, type RefObject } from "react";
import { offsetsOf, rangeIn, runsOf, type Range } from "./virtual";
import { cancelWhenResized, whenResized } from "../layout/resizing";

/** Lists with more items than this render only the items in and near view. */
export const VIRTUAL_FROM = 200;
/** Items rendered beyond each edge of the view, so a quick scroll shows no gap. */
const OVERSCAN = 12;
/** The band is kept in steps of this many pixels, so a small scroll renders nothing again. */
const STEP = 64;

/** The visible band of the list, in pixels from the list's top. */
interface Band {
  readonly top: number;
  readonly bottom: number;
}

/** The nearest ancestor that scrolls, or null when the page itself does. */
export function scrollParent(el: HTMLElement): HTMLElement | null {
  for (let p = el.parentElement; p !== null; p = p.parentElement) {
    const overflow = getComputedStyle(p).overflowY;
    if (overflow === "auto" || overflow === "scroll") return p;
  }
  return null;
}

function bandOf(list: HTMLElement, scroller: HTMLElement | null): Band {
  const listTop = list.getBoundingClientRect().top;
  const viewTop = scroller === null ? 0 : scroller.getBoundingClientRect().top;
  const height = scroller === null ? window.innerHeight : scroller.clientHeight;
  const top = viewTop - listTop;
  return { top: Math.floor(top / STEP) * STEP, bottom: Math.ceil((top + Math.max(height, window.innerHeight)) / STEP) * STEP };
}

/** An item's height with its vertical margins; 0 when it has no layout (not measured yet). */
function outerHeight(el: HTMLElement): number {
  const style = getComputedStyle(el);
  const height = el.getBoundingClientRect().height;
  return height === 0 ? 0 : height + (parseFloat(style.marginTop) || 0) + (parseFloat(style.marginBottom) || 0);
}

/** The measured heights by item key; mutated in place, with a version that says when. */
class Heights {
  private readonly byKey = new Map<string, number>();
  get(key: string): number | undefined {
    return this.byKey.get(key);
  }
  /** Whether the height changed. */
  set(key: string, height: number): boolean {
    if (height === 0 || Math.abs((this.byKey.get(key) ?? 0) - height) < 0.5) return false;
    this.byKey.set(key, height);
    return true;
  }
}

/** What the list renders: runs of items, the space before each, and the space after the last. */
export interface VirtualList {
  /** Whether the list is long enough to render in windows. */
  readonly enabled: boolean;
  readonly runs: readonly (Range & { readonly before: number })[];
  readonly after: number;
  /** The ref callback for each rendered item (with `data-vkey` set to its key), to measure it. */
  readonly measure: (el: HTMLElement | null) => (() => void) | undefined;
}

/**
 * The items of `list` to render. Short lists render everything; longer ones the items in and
 * near view, plus the `pinned` ones (the selected row), with spacers measured from the items'
 * heights (estimated until rendered once).
 */
export function useVirtualList(
  list: RefObject<HTMLElement | null>,
  keys: readonly string[],
  estimate: (index: number) => number,
  pinned: readonly number[],
): VirtualList {
  const enabled = keys.length > VIRTUAL_FROM;
  const [heights] = useState(() => new Heights());
  const [, setVersion] = useState(0);
  const [band, setBand] = useState<Band>(() => ({ top: 0, bottom: Math.ceil(window.innerHeight / STEP) * STEP }));
  const [{ observer, late }] = useState(() => {
    /** Rows whose height changed while a resize handle was dragged: measured once, when it ends (R-3.6.107). */
    const waiting = new Set<HTMLElement>();
    const record = (elements: Iterable<HTMLElement>) => {
      let changed = false;
      for (const el of elements) {
        const key = el.dataset["vkey"];
        if (key !== undefined && el.isConnected && heights.set(key, outerHeight(el))) changed = true;
      }
      if (changed) setVersion((v) => v + 1);
    };
    const later = () => {
      const rows = [...waiting];
      waiting.clear();
      record(rows);
    };
    return {
      late: later,
      observer:
        typeof ResizeObserver === "undefined"
          ? null
          : new ResizeObserver((entries) => {
              const rows = entries.map((entry) => entry.target as HTMLElement);
              if (!whenResized(later)) {
                record(rows);
                return;
              }
              for (const row of rows) waiting.add(row);
            }),
    };
  });

  useEffect(() => {
    const el = list.current;
    if (!enabled || el === null) return;
    const scroller = scrollParent(el);
    const update = () => {
      const next = bandOf(el, scroller);
      setBand((b) => (b.top === next.top && b.bottom === next.bottom ? b : next));
    };
    update();
    const target: HTMLElement | Window = scroller ?? window;
    target.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    return () => {
      target.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [enabled, list]);

  useEffect(
    () => () => {
      cancelWhenResized(late);
      observer?.disconnect();
    },
    [observer, late],
  );

  const measure = useCallback(
    (el: HTMLElement | null) => {
      if (el === null) return undefined;
      const key = el.dataset["vkey"];
      if (key !== undefined && heights.set(key, outerHeight(el))) setVersion((v) => v + 1);
      observer?.observe(el);
      return () => observer?.unobserve(el);
    },
    [heights, observer],
  );

  if (!enabled) return { enabled, runs: [{ start: 0, end: keys.length, before: 0 }], after: 0, measure };
  // Recomputed each render (a pass over the keys): heights change in place, by `version`.
  const offsets = offsetsOf(keys.map((key, i) => heights.get(key) ?? estimate(i)));
  const runs = runsOf(rangeIn(offsets, band.top, band.bottom, OVERSCAN), pinned, keys.length);
  const placed = runs.map((r, j) => ({ ...r, before: (offsets[r.start] ?? 0) - (offsets[runs[j - 1]?.end ?? 0] ?? 0) }));
  return { enabled, runs: placed, after: (offsets[keys.length] ?? 0) - (offsets[runs.at(-1)?.end ?? 0] ?? 0), measure };
}
