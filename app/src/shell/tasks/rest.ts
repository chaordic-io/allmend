// SPDX-License-Identifier: AGPL-3.0-or-later
// A pointer that rests (R-3.6.154): a task's details are asked for ahead only while the pointer
// rests on what opens them, so a pointer that crosses a list on its way elsewhere asks nothing of
// the core.
import { useEffect, useMemo, useRef } from "react";

/** How long the pointer stays before it counts as resting. */
export const REST_MS = 100;

/**
 * Pointer handlers that call `onRest` once the pointer has stayed REST_MS on the element; leaving
 * it (or the element going) before then calls nothing.
 */
export function useRest(onRest: (() => void) | undefined): { readonly onPointerEnter?: () => void; readonly onPointerLeave?: () => void } {
  const latest = useRef(onRest);
  useEffect(() => {
    latest.current = onRest;
  });
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
    },
    [],
  );
  const has = onRest !== undefined;
  return useMemo(() => {
    if (!has) return {};
    const stop = () => {
      if (timer.current === null) return;
      clearTimeout(timer.current);
      timer.current = null;
    };
    return {
      onPointerEnter: () => {
        stop();
        timer.current = setTimeout(() => {
          timer.current = null;
          latest.current?.();
        }, REST_MS);
      },
      onPointerLeave: stop,
    };
  }, [has]);
}
