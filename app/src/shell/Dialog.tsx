// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useRef, type ReactNode } from "react";

/** What takes focus with Tab in a dialog: every enabled field and button (a folder `<select>`
 * among them, R-3.7.15). */
const FIELDS = "input:not(:disabled), select:not(:disabled), textarea:not(:disabled), button:not(:disabled)";

/**
 * A modal dialog: labelled, closes on Escape and on the backdrop (unless it has no `onClose`: then
 * only its own buttons close it), keeps focus inside while open and returns it to where it was on
 * close.
 */
export function Dialog({
  labelledBy,
  onClose,
  className,
  initialFocus,
  children,
}: {
  readonly labelledBy: string;
  /** What takes focus on open (a selector); the first field or button otherwise. */
  readonly initialFocus?: string;
  /** Escape or a press on the backdrop. Absent: neither closes it (the update offer, R-3.6.168). */
  readonly onClose?: (() => void) | undefined;
  readonly className?: string;
  readonly children: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const first =
      (initialFocus === undefined ? null : panel.current?.querySelector<HTMLElement>(initialFocus)) ??
      panel.current?.querySelector<HTMLElement>(`${FIELDS}, [tabindex]`);
    first?.focus();
    return () => {
      previous?.focus();
    };
    // Only on open: what has focus then is where it returns.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- initialFocus is read once, on open
  }, []);

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onClose?.();
      return;
    }
    if (event.key !== "Tab" || panel.current === null) return;
    const focusable = [...panel.current.querySelectorAll<HTMLElement>(`${FIELDS}, [tabindex='0']`)];
    const first = focusable[0];
    const last = focusable.at(-1);
    if (first === undefined || last === undefined) return;
    // Focus on something outside the Tab order (the update offer's title, which takes focus on
    // open, or nothing inside the panel) counts as before the first field when it comes before it,
    // and as after the last when it comes after it, so Tab and Shift+Tab never leave the dialog.
    const active = document.activeElement;
    const listed = focusable.some((element) => element === active);
    const precedes = (a: Node, b: Node) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    const inside = active !== null && panel.current.contains(active);
    const atStart = active === first || (!listed && (!inside || precedes(active, first)));
    const atEnd = active === last || (!listed && (!inside || precedes(last, active)));
    if (event.shiftKey && atStart) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && atEnd) {
      event.preventDefault();
      first.focus();
    }
  };

  return (
    <div
      className="dialog-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose?.();
      }}
    >
      <div ref={panel} className={`dialog ${className ?? ""}`} role="dialog" aria-modal="true" aria-labelledby={labelledBy} onKeyDown={onKeyDown}>
        {children}
      </div>
    </div>
  );
}
