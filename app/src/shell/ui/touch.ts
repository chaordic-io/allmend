// SPDX-License-Identifier: AGPL-3.0-or-later
// The touch rule, for every feature that shows controls on hover (docs/proposals/visual-tables.md
// §3.10; the "Lists → tasks" tip follows it too): where there is no hover (a touch screen), the
// controls are shown all the time, with 44 × 44 px hit areas; a tap does what a click does, and a
// long press opens what a right-click or a "⋯" would. CSS reads the same media query
// (`TOUCH_MEDIA`, styles.css "The touch rule"), so what shows and what reacts agree.
import { useSyncExternalStore } from "react";

/** A screen without hover, or with a coarse pointer: a phone or a tablet (as the task rows' actions, R-3.6.13). */
export const TOUCH_MEDIA = "(hover: none), (pointer: coarse)";

/** How long a press is held before it is a long press, in milliseconds. */
export const LONG_PRESS_MS = 500;

/** How far a finger may move during a long press, in pixels, before it is a scroll instead. */
const LONG_PRESS_SLOP = 10;

/** Whether the page is on a touch screen now. */
export function isTouch(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia(TOUCH_MEDIA).matches;
}

function subscribe(onChange: () => void): () => void {
  if (typeof window.matchMedia !== "function") return () => undefined;
  const query = window.matchMedia(TOUCH_MEDIA);
  query.addEventListener("change", onChange);
  return () => {
    query.removeEventListener("change", onChange);
  };
}

/** Whether the page is on a touch screen, following changes (a tablet's keyboard docked). */
export function useTouch(): boolean {
  return useSyncExternalStore(subscribe, isTouch, () => false);
}

/**
 * Calls `onLongPress` when a touch on `element` is held still for {@link LONG_PRESS_MS}; the click
 * that follows the touch's end is then swallowed, so the long press does not also tap, and the
 * browser's own long press (its context menu) is held back meanwhile. Returns the cleanup.
 */
export function onLongPress(element: HTMLElement, onLongPress: (target: Element, event: PointerEvent) => void): () => void {
  let timer: number | null = null;
  let start: { x: number; y: number } | null = null;
  let fired = false;
  const cancel = () => {
    if (timer !== null) window.clearTimeout(timer);
    timer = null;
    start = null;
  };
  const down = (event: PointerEvent) => {
    // Any new press starts afresh: a long press the browser cancelled (no click came) swallows no
    // later click, a mouse's on a hybrid device included.
    fired = false;
    if (event.pointerType !== "touch" || !(event.target instanceof Element)) return;
    const target = event.target;
    start = { x: event.clientX, y: event.clientY };
    timer = window.setTimeout(() => {
      timer = null;
      fired = true;
      onLongPress(target, event);
    }, LONG_PRESS_MS);
  };
  const move = (event: PointerEvent) => {
    if (start !== null && Math.hypot(event.clientX - start.x, event.clientY - start.y) > LONG_PRESS_SLOP) cancel();
  };
  const pointerCancel = () => {
    cancel();
    fired = false;
  };
  const click = (event: MouseEvent) => {
    if (!fired) return;
    fired = false;
    event.preventDefault();
    event.stopPropagation();
  };
  const contextMenu = (event: Event) => {
    if (timer !== null || fired) event.preventDefault();
  };
  element.addEventListener("pointerdown", down);
  element.addEventListener("pointermove", move);
  element.addEventListener("pointerup", cancel);
  element.addEventListener("pointercancel", pointerCancel);
  element.addEventListener("click", click, true);
  element.addEventListener("contextmenu", contextMenu);
  return () => {
    cancel();
    element.removeEventListener("pointerdown", down);
    element.removeEventListener("pointermove", move);
    element.removeEventListener("pointerup", cancel);
    element.removeEventListener("pointercancel", pointerCancel);
    element.removeEventListener("click", click, true);
    element.removeEventListener("contextmenu", contextMenu);
  };
}
