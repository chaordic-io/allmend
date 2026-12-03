// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useRef } from "react";
import { isEditableTarget, matchShortcut, type Platform, type ShortcutAction } from "./keymap";

export type ShortcutHandlers = Partial<Record<ShortcutAction, () => void>>;

/** Listens for the shortcut map on the window; handlers may change between renders. */
export function useShortcuts(platform: Platform, handlers: ShortcutHandlers): void {
  const latest = useRef(handlers);
  useEffect(() => {
    latest.current = handlers;
  });
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      const action = matchShortcut(
        {
          key: event.key,
          code: event.code,
          metaKey: event.metaKey,
          ctrlKey: event.ctrlKey,
          altKey: event.altKey,
          shiftKey: event.shiftKey,
          // Inside a shadow root (the editor) the event's target is the host; the path has the field.
          inEditable: isEditableTarget(event.composedPath()[0] ?? event.target),
        },
        platform,
      );
      const handler = action === null ? undefined : latest.current[action];
      if (handler === undefined) return;
      event.preventDefault();
      handler();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [platform]);
}
