// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.107: while a resize handle is dragged the document is marked, and size work waits for the
// end of the drag, then runs once.
import { describe, expect, it, vi } from "vitest";
import { beginResize, cancelWhenResized, endResize, isResizing, RESIZING_ATTRIBUTE, whenResized } from "./resizing";

describe("R-3.6.107: size work during a drag", () => {
  it("runs now when nothing is dragged", () => {
    const work = vi.fn();
    expect(isResizing()).toBe(false);
    expect(whenResized(work)).toBe(false);
    expect(work).not.toHaveBeenCalled();
  });

  it("waits while a handle is dragged, then runs each piece once, at the end", () => {
    const graph = vi.fn();
    const rows = vi.fn();
    const gone = vi.fn();
    beginResize();
    expect(isResizing()).toBe(true);
    expect(document.documentElement.hasAttribute(RESIZING_ATTRIBUTE)).toBe(true);
    // Asked for on every frame of the drag: queued once.
    for (let frame = 0; frame < 30; frame++) {
      expect(whenResized(graph)).toBe(true);
      expect(whenResized(rows)).toBe(true);
    }
    whenResized(gone);
    // Its owner went during the drag: it doesn't run.
    cancelWhenResized(gone);
    expect(graph).not.toHaveBeenCalled();
    endResize();
    expect(document.documentElement.hasAttribute(RESIZING_ATTRIBUTE)).toBe(false);
    expect(graph).toHaveBeenCalledTimes(1);
    expect(rows).toHaveBeenCalledTimes(1);
    expect(gone).not.toHaveBeenCalled();
    // Ending again runs nothing again.
    endResize();
    expect(graph).toHaveBeenCalledTimes(1);
  });

  it("lets work queued while the waiting work runs wait for the next drag's end, not run now", () => {
    const later = vi.fn();
    beginResize();
    whenResized(() => {
      // The drag has ended by now: this runs at once.
      expect(whenResized(later)).toBe(false);
    });
    endResize();
    expect(later).not.toHaveBeenCalled();
  });
});
