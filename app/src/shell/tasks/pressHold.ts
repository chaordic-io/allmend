// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.47's narrow rows (below 768 px): the selected or focused row shows its actions on a line
// of their own, so a row that gains or loses selection or focus grows or shrinks by that line.
// Both change on mousedown (the row is selected then, and the browser moves focus then), so a row
// above the pointer that collapsed, or the pressed row's actions moving from over its end to their
// line, shifted what is under the pointer before mouseup, and the click landed elsewhere (lost).
// While the pointer is down, the rows keep the layout they had when it went down; it changes once
// the click this press makes has been dispatched
// (docs/decisions/2026-11-29-narrow-task-rows-keep-their-layout-while-the-pointer-is-down.md).
import { useCallback, useEffect, useRef, useState } from "react";

/** Where the rows' actions move onto a line of their own on selection and focus (styles.css, R-3.6.47). */
export const HOLD_MEDIA = "(max-width: 767px) and (hover: hover)";

/** How a row's actions lie while the pointer is down: on their line, or not (hidden, or over the row's end). */
export type RowHold = "line" | "off";

/**
 * The rows held during a press: `press(lines)` on mousedown, with the ids of the rows whose
 * actions were on their own line then; `holdOf(id)` is each row's hold while the pointer is down,
 * `undefined` otherwise. The hold ends after the press's mouseup, on a later task: the browser
 * dispatches the click right after mouseup, so the click still finds the layout it was aimed at.
 */
export function usePressHold(): { readonly press: (lines: readonly string[]) => void; readonly holdOf: (id: string) => RowHold | undefined } {
  const [held, setHeld] = useState<ReadonlySet<string> | null>(null);
  const stop = useRef<(() => void) | null>(null);
  useEffect(
    () => () => {
      stop.current?.();
    },
    [],
  );
  const press = useCallback((lines: readonly string[]) => {
    stop.current?.();
    // Only the narrow rows' layout moves (styles.css, the same query): elsewhere a hold would
    // change no layout, and marking every row twice per click re-rendered them all (R-3.6.154).
    if (!window.matchMedia(HOLD_MEDIA).matches) {
      stop.current = null;
      setHeld(null);
      return;
    }
    setHeld(new Set(lines));
    let timer: number | undefined;
    const events = ["mouseup", "dragend", "pointercancel", "blur"] as const;
    const end = (e: Event) => {
      // A capturing window listener gets every element's blur too, and the mousedown itself
      // moves focus (a row's button to the list): only the window losing focus ends a press.
      if (e.type === "blur" && e.target instanceof Node) return;
      for (const name of events) window.removeEventListener(name, end, true);
      timer = window.setTimeout(() => {
        stop.current = null;
        setHeld(null);
      }, 0);
    };
    for (const name of events) window.addEventListener(name, end, true);
    stop.current = () => {
      for (const name of events) window.removeEventListener(name, end, true);
      window.clearTimeout(timer);
    };
  }, []);
  const holdOf = useCallback((id: string): RowHold | undefined => (held === null ? undefined : held.has(id) ? "line" : "off"), [held]);
  return { press, holdOf };
}
