// SPDX-License-Identifier: AGPL-3.0-or-later
// A popover or menu anchored at a point of the page (a button, a cell's "⋯", a character in the
// text), not tied to any one feature: the table size picker and the table's menus use it
// (docs/proposals/visual-tables.md §3.3, §3.4), and later features anchor their tips and menus the
// same way (the "Lists → tasks" tip). It is portalled to the page's body, placed fixed below the
// anchor (above it when it fits only there, moved left to stay in the window), closes on Escape
// (the opener gets the focus back) and on a press anywhere else (the focus stays where the press
// puts it). A press is read by the event's path, so a press in the editor's shadow root counts.
import { useEffect, useId, useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { MenuList, type MenuItem } from "../Menu";

/** Where a popover hangs from, in viewport pixels: the left edge, and the top and bottom of the anchor. */
export interface Anchor {
  readonly left: number;
  readonly top: number;
  readonly bottom: number;
}

/** The window's size, in CSS pixels. */
export interface Viewport {
  readonly width: number;
  readonly height: number;
}

/** The gap between the anchor and the popover, and the window's edges. */
const GAP = 4;

/** An element's box as an anchor. */
export function anchorOf(element: Element): Anchor {
  const box = element.getBoundingClientRect();
  return { left: box.left, top: box.top, bottom: box.bottom };
}

/** Where a box goes, as CSS for a fixed box: its left edge, and its top or (above the anchor) its bottom edge. */
export type Place = { readonly left: number; readonly top: number } | { readonly left: number; readonly bottom: number };

/**
 * Where a fixed box of `width` × `height` goes: below the anchor, moved left to stay inside the
 * window; above it when it wouldn't fit below and there is more room above (as the editor's own
 * suggestions do: the cursor is often on the last lines in view).
 */
export function anchoredPlace(anchor: Anchor, viewport: Viewport, width: number, height: number): Place {
  const left = Math.max(GAP, Math.min(anchor.left, viewport.width - width - GAP));
  const below = viewport.height - anchor.bottom - GAP;
  const above = anchor.top - GAP;
  if (below < height && above > below) return { left, bottom: viewport.height - anchor.top + GAP };
  return { left, top: anchor.bottom + GAP };
}

/** A point of the window, in viewport pixels: where the pointer was (a right-click). */
export interface Point {
  readonly x: number;
  readonly y: number;
}

/** A point as an anchor: a menu opened there hangs from it (R-3.6.157). */
export const anchorAt = (point: Point): Anchor => ({ left: point.x, top: point.y, bottom: point.y });

/**
 * Where a menu of `width` × `height` goes (R-3.6.157): as {@link anchoredPlace} says, then moved
 * to lie wholly inside the window where neither below nor above the anchor has room for all of
 * it (a long menu in a short window): its bottom at the window's bottom edge, its top never above
 * the window's top edge.
 */
export function menuPlace(anchor: Anchor, viewport: Viewport, width: number, height: number): Place {
  const place = anchoredPlace(anchor, viewport, width, height);
  const top = "top" in place ? place.top : viewport.height - place.bottom - height;
  if (top >= GAP && top + height <= viewport.height - GAP) return place;
  return { left: place.left, top: Math.max(GAP, viewport.height - height - GAP) };
}

/** The window's size now. */
export const windowViewport = (): Viewport => ({ width: window.innerWidth, height: window.innerHeight });

/**
 * A popover (a dialog that is not modal) at `anchor`: `width` and `height` are the most it takes,
 * for its placement. It takes the focus as it opens (its `[data-autofocus]` element, else its first
 * focusable one) unless `autoFocus` is false (a tip next to the text, which keeps the focus where
 * the typing is: the "Lists → tasks" tip), and closes on Escape (`onClose(true)`: put the focus back) or a press outside it
 * and outside `inside` (`onClose(false)`).
 */
export function AnchoredPopover({
  anchor,
  label,
  className,
  width,
  height,
  onClose,
  inside,
  autoFocus = true,
  children,
}: {
  readonly anchor: Anchor;
  readonly label: string;
  readonly className: string;
  readonly width: number;
  readonly height: number;
  readonly onClose: (refocus: boolean) => void;
  /** An element a press in does not close it (the button that opened it). */
  readonly inside?: Element | null;
  /** Whether it takes the focus as it opens (default true). */
  readonly autoFocus?: boolean;
  readonly children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    const root = box.current;
    if (autoFocus) {
      const first = root?.querySelector<HTMLElement>("[data-autofocus]") ?? root?.querySelector<HTMLElement>("button, input, [tabindex]");
      first?.focus();
    }
    const away = (event: Event) => {
      const path = event.composedPath();
      if ([box.current, inside].some((el) => el !== null && el !== undefined && path.includes(el))) return;
      close.current(false);
    };
    document.addEventListener("pointerdown", away, true);
    return () => {
      document.removeEventListener("pointerdown", away, true);
    };
  }, [inside, autoFocus]);
  return createPortal(
    <div
      ref={box}
      role="dialog"
      aria-label={label}
      className={`anchored-popover ${className}`}
      style={anchoredPlace(anchor, windowViewport(), width, height)}
      onKeyDown={(event) => {
        // Its keys never reach the editor or the list around it.
        event.stopPropagation();
        if (event.key !== "Escape") return;
        event.preventDefault();
        close.current(true);
      }}
    >
      {children}
    </div>,
    document.body,
  );
}

/** The most a menu item takes, for placing a menu before it is drawn (CSS `.menu__item`). */
const MENU_ITEM_HEIGHT = 34;
/** A separator between items (CSS `.menu__separator`: 1 px and 4 px of margin above and below). */
const SEPARATOR_HEIGHT = 9;
/** A group's heading (CSS `.menu__heading`), and an item's second line (`.menu__detail`). */
const HEADING_HEIGHT = 26;
const DETAIL_HEIGHT = 16;
/** A menu's padding and border, top and bottom (CSS `.menu`). */
const MENU_CHROME = 10;

/** The height a menu of `items` takes, separators included, for its placement. */
export function menuHeight(items: readonly MenuItem[]): number {
  const count = (has: (item: MenuItem) => boolean) => items.filter(has).length;
  return (
    items.length * MENU_ITEM_HEIGHT +
    count((i) => i.separator === true) * SEPARATOR_HEIGHT +
    count((i) => i.heading !== undefined) * HEADING_HEIGHT +
    count((i) => i.detail !== undefined) * DETAIL_HEIGHT +
    MENU_CHROME
  );
}
/** A menu's width for its placement (CSS `.menu`'s `min-width` and its usual labels). */
const MENU_WIDTH = 220;

/**
 * The app's one menu (../Menu.tsx) at an anchor: its keys, focus, Escape and press-outside are the
 * menu's own; this only places it. It is placed by the size it is expected to take, then again by
 * the size it was drawn at, so it lies inside the window (R-3.6.157) even where its labels are
 * longer than expected (a German one).
 */
export function AnchoredMenu({
  anchor,
  label,
  items,
  onClose,
  id,
  inside,
  className = "menu anchored-menu",
  itemClassName = "menu__item",
}: {
  readonly anchor: Anchor;
  readonly label: string;
  readonly items: readonly MenuItem[];
  readonly onClose: (refocus: boolean) => void;
  /** The menu's id, for the button that controls it (`aria-controls`). */
  readonly id?: string;
  /** What a press does not close the menu in: the button that toggles it. */
  readonly inside?: RefObject<HTMLElement | null>;
  /** Its look: the app's menu, or a row's (a task row's "…" opened by a right-click). */
  readonly className?: string;
  readonly itemClassName?: string;
}) {
  const ownId = useId();
  const menuId = id ?? ownId;
  // Placed again by the size it was drawn at, before it is painted, after every render (its items
  // can change while it is open). The box is moved directly: no second render.
  useLayoutEffect(() => {
    const element = document.getElementById(menuId);
    const box = element?.getBoundingClientRect();
    // A box with no size (nothing laid out: a test's DOM) keeps the expected place.
    if (element === null || box === undefined || box.width <= 0 || box.height <= 0) return;
    const place = menuPlace(anchor, windowViewport(), box.width, box.height);
    element.style.left = `${String(place.left)}px`;
    element.style.top = "top" in place ? `${String(place.top)}px` : "";
    element.style.bottom = "bottom" in place ? `${String(place.bottom)}px` : "";
  });
  return createPortal(
    <MenuList
      id={menuId}
      {...(inside === undefined ? {} : { inside })}
      label={label}
      items={items}
      onClose={onClose}
      className={className}
      itemClassName={itemClassName}
      style={menuPlace(anchor, windowViewport(), MENU_WIDTH, menuHeight(items))}
    />,
    document.body,
  );
}
