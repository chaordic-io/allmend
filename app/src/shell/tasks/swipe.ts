// SPDX-License-Identifier: AGPL-3.0-or-later
// Swiping a task row on a phone (R-3.6.172, 06 "Mobile specifics"): right to complete, left to
// reschedule. A touch that moves sideways before it moves down is a swipe; one that moves down
// first is the list scrolling, and the row stays where it is. The row follows the finger; let go
// past the commit distance, the row's action runs, else it slides back. Only a finger swipes (a
// mouse or pen drags as before), and only below 768 px, where the phone layout is (R-3.6.11).
import { useLayoutEffect, useRef, type PointerEvent as ReactPointerEvent, type MouseEvent as ReactMouseEvent } from "react";
import type { PlainDate, WeekdayName } from "../../core/types";
import { startOfWeek } from "../datepicker/calendar";
import { NARROW_QUERY } from "../layout/useLayout";
import { addDays } from "./dates";

/** How far a finger moves, in pixels, before the touch is a swipe or a scroll. */
export const SWIPE_SLOP = 10;

/** How far the row must be swiped, in pixels, for its action to run on letting go. */
export const SWIPE_COMMIT = 72;

/** What a sideways swipe does: right completes, left reschedules. */
export type SwipeAction = "complete" | "reschedule";

/** What a touch that moved by (dx, dy) is so far: undecided, a swipe (x) or a scroll (y). */
export type SwipeAxis = "pending" | "x" | "y";

/**
 * The axis a touch takes once it moved past {@link SWIPE_SLOP}: sideways when it moved more across
 * than down, else a scroll. Decided once: the caller keeps the first answer that isn't "pending".
 */
export function swipeAxis(dx: number, dy: number): SwipeAxis {
  if (Math.abs(dx) < SWIPE_SLOP && Math.abs(dy) < SWIPE_SLOP) return "pending";
  return Math.abs(dx) > Math.abs(dy) ? "x" : "y";
}

/** The action a swipe that moved by `dx` points at, or null at no distance. */
export function swipeDirection(dx: number): SwipeAction | null {
  if (dx > 0) return "complete";
  if (dx < 0) return "reschedule";
  return null;
}

/** The action a swipe let go at `dx` runs: past the commit distance either way, else none. */
export function swipeOutcome(dx: number): SwipeAction | null {
  return Math.abs(dx) >= SWIPE_COMMIT ? swipeDirection(dx) : null;
}

/**
 * The days a left swipe offers (06 "Mobile specifics": today, tomorrow, next week, pick): next
 * week is the first day of the next week, as the vault's `week_start` begins it (R-3.3.4), as
 * quick capture reads "next week".
 */
export function rescheduleDays(today: PlainDate, weekStart: WeekdayName): { readonly today: PlainDate; readonly tomorrow: PlainDate; readonly nextWeek: PlainDate } {
  return { today, tomorrow: addDays(today, 1), nextWeek: startOfWeek(addDays(today, 7), weekStart) };
}

/** What a row's swipe needs: whether it may swipe now, and what each direction does. */
export interface RowSwipe {
  /** Off while the row is edited in place. */
  readonly enabled: boolean;
  /** Whether a right swipe completes the row: only an open one (a done row has nothing to complete). */
  readonly canComplete: boolean;
  readonly labels: Readonly<Record<SwipeAction, string>>;
  readonly onSwipe: (action: SwipeAction) => void;
}

interface Tracking {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  axis: SwipeAxis;
  dx: number;
}

/** Where a sideways move may go: a row that can't complete doesn't slide right. */
const reach = (dx: number, canComplete: boolean) => (canComplete ? dx : Math.min(0, dx));

/** Puts the row back where it was. */
function reset(element: HTMLElement): void {
  element.style.removeProperty("--swipe-x");
  delete element.dataset["swipe"];
  delete element.dataset["swipeLabel"];
}

/**
 * The pointer handlers for a swipeable row (the list item; styles.css "Swipe"): the row's offset
 * is `--swipe-x` and the action it points at `data-swipe`, with its name in `data-swipe-label`,
 * set on the element directly so a move renders nothing. A click that follows a swipe's lift at
 * once is swallowed, so letting go over the title never also starts editing it.
 */
export function useRowSwipe(swipe: RowSwipe): {
  readonly onPointerDown: (event: ReactPointerEvent<HTMLElement>) => void;
  readonly onPointerMove: (event: ReactPointerEvent<HTMLElement>) => void;
  readonly onPointerUp: (event: ReactPointerEvent<HTMLElement>) => void;
  readonly onPointerCancel: (event: ReactPointerEvent<HTMLElement>) => void;
  readonly onClickCapture: (event: ReactMouseEvent<HTMLElement>) => void;
} {
  const tracking = useRef<Tracking | null>(null);
  const swallow = useRef(false);
  // The row's latest props, read only when an event fires.
  const current = useRef(swipe);
  useLayoutEffect(() => {
    current.current = swipe;
  });
  const end = (element: HTMLElement) => {
    tracking.current = null;
    reset(element);
  };
  return {
    onPointerDown: (event) => {
      swallow.current = false;
      const { enabled } = current.current;
      if (!enabled || event.pointerType !== "touch" || !window.matchMedia(NARROW_QUERY).matches) return;
      tracking.current = { id: event.pointerId, x: event.clientX, y: event.clientY, axis: "pending", dx: 0 };
    },
    onPointerMove: (event) => {
      const track = tracking.current;
      if (track?.id !== event.pointerId) return;
      const dx = event.clientX - track.x;
      if (track.axis === "pending") track.axis = swipeAxis(dx, event.clientY - track.y);
      if (track.axis === "y") {
        end(event.currentTarget);
        return;
      }
      if (track.axis !== "x") return;
      const { canComplete, labels } = current.current;
      track.dx = reach(dx, canComplete);
      const element = event.currentTarget;
      element.style.setProperty("--swipe-x", `${String(track.dx)}px`);
      const direction = swipeDirection(track.dx);
      if (direction === null) {
        delete element.dataset["swipe"];
        delete element.dataset["swipeLabel"];
      } else {
        element.dataset["swipe"] = direction;
        element.dataset["swipeLabel"] = labels[direction];
      }
    },
    onPointerUp: (event) => {
      const track = tracking.current;
      if (track?.id !== event.pointerId) return;
      end(event.currentTarget);
      if (track.axis !== "x") return;
      // Only the click the browser may send straight after this lift: a touch that moved sends
      // none, so the flag goes on the next task, as pressHold.ts ends a press, and a later click
      // without a pointerdown (assistive technology, a voice-control tap) still reaches the row.
      swallow.current = true;
      window.setTimeout(() => {
        swallow.current = false;
      }, 0);
      const outcome = swipeOutcome(track.dx);
      if (outcome !== null) current.current.onSwipe(outcome);
    },
    onPointerCancel: (event) => {
      if (tracking.current?.id === event.pointerId) end(event.currentTarget);
    },
    onClickCapture: (event) => {
      if (!swallow.current) return;
      swallow.current = false;
      event.preventDefault();
      event.stopPropagation();
    },
  };
}
