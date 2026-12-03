// SPDX-License-Identifier: AGPL-3.0-or-later
// A popup's "press elsewhere closes it" (R-3.6.101, the WAI-ARIA menu button pattern), shared by
// the heading menu, the toolbar's and the note bar's outline popovers, so a fix reaches them all.
import { useEffect, useRef, type RefObject } from "react";

/**
 * While `open`, a press (`event`, in the capture phase) anywhere outside the `inside` elements
 * calls `close`; the focus stays where the press puts it. By the event's path, not its target:
 * inside the editor's shadow root the document sees the shadow host as the target of every press.
 */
export function usePressOutside(
  open: boolean,
  inside: readonly RefObject<Element | null>[],
  close: () => void,
  event: "pointerdown" | "mousedown" = "pointerdown",
): void {
  const latest = useRef({ inside, close });
  useEffect(() => {
    latest.current = { inside, close };
  });
  useEffect(() => {
    if (!open) return;
    const onPress = (press: Event) => {
      const path = press.composedPath();
      if (!latest.current.inside.some((ref) => ref.current !== null && path.includes(ref.current))) latest.current.close();
    };
    document.addEventListener(event, onPress, true);
    return () => {
      document.removeEventListener(event, onPress, true);
    };
  }, [open, event]);
}
