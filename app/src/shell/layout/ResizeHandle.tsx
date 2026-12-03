// SPDX-License-Identifier: AGPL-3.0-or-later
// A resize handle (R-3.6.107's divider, R-3.6.150's sidebar edge, R-3.6.151's side panel edge): a
// focusable `separator` the arrows, Home and End move, the pointer drags and a double click puts
// back to its default. A drag reads the measured element's box once, when it starts; follows the
// pointer once per animation frame however many moves arrive, by changing the elements
// themselves (no render, nothing written); keeps the pointer captured, so a fast drag never loses
// it; marks the document as resizing, so size work waits for the end (./resizing.ts); and commits
// the value once, when the pointer is let go
// (docs/decisions/2026-12-03-resize-handles-move-once-per-frame-and-size-work-waits-for-t.md).
import type { KeyboardEvent, PointerEvent as ReactPointerEvent, Ref } from "react";
import { beginResize, endResize } from "./resizing";

export interface ResizeHandleProps {
  readonly label: string;
  readonly className: string;
  /** The committed value. */
  readonly value: number;
  /** The value's limits now (they may follow the window). */
  readonly bounds: () => { readonly min: number; readonly max: number };
  /** One arrow key press. */
  readonly step: number;
  /** The value as `aria-valuenow` and its limits say it (a share as a percentage); the value itself by default. */
  readonly spoken?: (value: number) => number;
  /** Whether ArrowLeft makes the value larger (a panel on the right of its handle). */
  readonly leftGrows?: boolean;
  /** The box the pointer's position is read against, measured once when a drag starts. */
  readonly measure: (handle: HTMLElement) => DOMRect | null;
  /** The value under the pointer at `clientX`, in the box measured at the drag's start (unclamped). */
  readonly fromPointer: (clientX: number, box: DOMRect) => number;
  /** Draws `value` during a drag, on the elements themselves. */
  readonly preview: (value: number, handle: HTMLElement) => void;
  /** Keeps `value` (already within the bounds): a key, or the end of a drag. */
  readonly commit: (value: number) => void;
  /** Takes back what `preview` drew, once the drag's value is committed (drawn from the kept value again). */
  readonly unpreview?: (handle: HTMLElement) => void;
  /** Puts the default back (a double click). */
  readonly reset?: () => void;
  /** The handle's element, for a parent whose size its limits follow. */
  readonly ref?: Ref<HTMLDivElement>;
}

const within = (value: number, { min, max }: { readonly min: number; readonly max: number }) => Math.min(max, Math.max(min, value));

export function ResizeHandle({ label, className, value, bounds, step, spoken = (v) => v, leftGrows = false, measure, fromPointer, preview, commit, unpreview, reset, ref }: ResizeHandleProps) {
  const limits = bounds();
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const grow = leftGrows ? -1 : 1;
    const next =
      event.key === "ArrowLeft"
        ? value - step * grow
        : event.key === "ArrowRight"
          ? value + step * grow
          : event.key === "Home"
            ? bounds().min
            : event.key === "End"
              ? bounds().max
              : null;
    if (next === null) return;
    event.preventDefault();
    const range = bounds();
    const kept = within(next, range);
    // A key at the limit changes nothing, not even what is kept: a kept width drawn narrower than
    // it is (R-3.6.151) comes back when there is room again.
    if (kept === within(value, range)) return;
    commit(kept);
  };
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const box = measure(event.currentTarget);
    if (box === null || box.width <= 0) return;
    event.preventDefault();
    const handle = event.currentTarget;
    const range = bounds();
    // The pointer stays with the handle while it is down, wherever it goes (a fast drag over a pane).
    try {
      handle.setPointerCapture(event.pointerId);
    } catch {
      // A pointer the browser no longer knows: the window's listeners below still follow it.
    }
    beginResize();
    // The value moves by as much as the pointer has since it went down, from the value drawn then:
    // wherever on the handle it was grabbed, the edge never jumps to the pointer (a handle's centre
    // can sit on a half pixel, WebKit).
    const startX = event.clientX;
    const start = within(value, range);
    let x = startX;
    let dragged: number | null = null;
    let frame: number | null = null;
    let done = false;
    const draw = () => {
      frame = null;
      dragged = within(start + fromPointer(x, box) - fromPointer(startX, box), range);
      preview(dragged, handle);
      handle.setAttribute("aria-valuenow", String(Math.round(spoken(dragged))));
    };
    // However many moves a frame brings, the elements change once, at the frame.
    const move = (e: PointerEvent) => {
      x = e.clientX;
      frame ??= requestAnimationFrame(draw);
    };
    const end = () => {
      if (done) return;
      done = true;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      handle.removeEventListener("lostpointercapture", end);
      if (frame !== null) {
        cancelAnimationFrame(frame);
        draw();
      }
      endResize();
      if (dragged !== null) commit(dragged);
      unpreview?.(handle);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    handle.addEventListener("lostpointercapture", end);
  };
  return (
    <div
      ref={ref}
      className={className}
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuemin={Math.round(spoken(limits.min))}
      aria-valuemax={Math.round(spoken(limits.max))}
      aria-valuenow={Math.round(spoken(within(value, limits)))}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onPointerDown={onPointerDown}
      onDoubleClick={reset}
    />
  );
}
