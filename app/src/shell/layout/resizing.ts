// SPDX-License-Identifier: AGPL-3.0-or-later
// While a resize handle is dragged (the panes' divider, the sidebar's or the note's side panel's
// edge; R-3.6.107, R-3.6.150, R-3.6.151) the document is marked `data-resizing`, and work that
// follows an element's size (a graph drawn again at its new width, list rows measured again) waits
// for the drag to end and then runs once, instead of once per frame of the drag
// (docs/decisions/2026-12-03-resize-handles-move-once-per-frame-and-size-work-waits-for-t.md).

/** The attribute on the root element while a handle is dragged. */
export const RESIZING_ATTRIBUTE = "data-resizing";

let dragging = false;
const waiting = new Set<() => void>();

/** Whether a resize handle is being dragged now. */
export function isResizing(): boolean {
  return dragging;
}

/** A drag of a resize handle starts: the document is marked and size work waits. */
export function beginResize(): void {
  dragging = true;
  document.documentElement.setAttribute(RESIZING_ATTRIBUTE, "");
}

/** The drag ends: the mark goes, and each piece of size work that waited runs once. */
export function endResize(): void {
  if (!dragging) return;
  dragging = false;
  document.documentElement.removeAttribute(RESIZING_ATTRIBUTE);
  const run = [...waiting];
  waiting.clear();
  for (const work of run) work();
}

/**
 * Size work that should wait for a drag: queued (once, however often it is asked for) and true
 * while a handle is dragged; false otherwise, when the caller does the work now.
 */
export function whenResized(work: () => void): boolean {
  if (!dragging) return false;
  waiting.add(work);
  return true;
}

/** Forgets queued work whose owner went (an observer disconnected during a drag). */
export function cancelWhenResized(work: () => void): void {
  waiting.delete(work);
}
