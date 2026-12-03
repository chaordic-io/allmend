// SPDX-License-Identifier: AGPL-3.0-or-later
// Right-click in the app (R-3.6.148; docs/decisions/2026-12-03-right-click-opens-the-app-s-own-menus-never-the-web-view-s.md):
// the web view's own menu ("Open link", "Download linked file", "Copy URL") never shows, except
// in text being edited (a text field, a text area, the note editor), where the native menu stays:
// it is the only one that offers spelling suggestions and a paste the page could not do on its
// own. Where the app has a menu for what was clicked (a sidebar place, a recent note, a project,
// a notes-tree row, a task row), right-click, the menu key and Shift+F10 open that menu; anywhere
// else nothing opens. A handler that opens its own menu calls `preventDefault`, and the rule
// below then leaves the event alone.
import { useCallback, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { go } from "../go";
import { useLayoutActions } from "../layout/useLayout";
import type { MenuItem } from "../Menu";
import { AnchoredMenu, anchorOf, type Anchor } from "./AnchoredPopover";

/** The input types that hold text being edited (the others are buttons, boxes, pickers). */
const TEXT_INPUTS = new Set(["text", "search", "url", "email", "tel", "password", "number", ""]);

/**
 * Whether `event` (a right-click) lands in text being edited: a text field or text area that can
 * be typed in, or editable content (the note editor, also inside its shadow root). The nearest
 * element with a `contenteditable` attribute decides, so a widget the editor marks
 * `contenteditable="false"` (a chip, a table) is not text being edited.
 */
export function inEditableText(event: Event): boolean {
  for (const node of event.composedPath()) {
    if (!(node instanceof Element)) continue;
    if (node instanceof HTMLTextAreaElement) return !node.readOnly && !node.disabled;
    if (node instanceof HTMLInputElement) return TEXT_INPUTS.has(node.type) && !node.readOnly && !node.disabled;
    // The attribute, or the property where only that was set (a DOM without the attribute's
    // reflection; "inherit" says nothing of its own).
    const property: unknown = node instanceof HTMLElement ? node.contentEditable : undefined;
    const editable = node.getAttribute("contenteditable") ?? (typeof property === "string" && property !== "inherit" ? property : null);
    if (editable !== null) return editable === "" || editable === "true" || editable === "plaintext-only";
  }
  return false;
}

/** What the rule does with a right-click nothing else handled. */
export function onNativeContextMenu(event: Event): void {
  // A menu of the app's own opened (or a long press held it back): nothing more to do.
  if (event.defaultPrevented) return;
  // In text being edited the native menu stays (spelling suggestions, paste).
  if (inEditableText(event)) return;
  event.preventDefault();
}

/**
 * Installs the rule on `doc`: every right-click the app has no menu for, outside text being
 * edited, opens nothing. It listens where events end (the document, bubbling), after every
 * handler of the page's own. Returns the cleanup.
 */
export function installContextMenuRule(doc: Document = document): () => void {
  doc.addEventListener("contextmenu", onNativeContextMenu);
  return () => {
    doc.removeEventListener("contextmenu", onNativeContextMenu);
  };
}

/** Whether a key press asks for the focused item's menu: the menu key, or Shift+F10. */
export function asksForMenu(event: Pick<KeyboardEvent, "key" | "shiftKey" | "ctrlKey" | "metaKey" | "altKey">): boolean {
  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  return event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
}

/** How long after a key opened a menu the browser's own `contextmenu` for the same key is ignored. */
const KEY_ECHO_MS = 500;

interface Open {
  readonly anchor: Anchor;
  readonly label: string;
  readonly items: readonly MenuItem[];
  readonly from: HTMLElement;
}

/** The handlers an item gets, so right-click, the menu key and Shift+F10 open its menu. */
export interface ItemMenuProps {
  readonly onContextMenu: (event: MouseEvent<HTMLElement>) => void;
  readonly onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
}

/**
 * A menu for items that have one but no button of their own (a sidebar place, a recent note):
 * `bind(label, items)` gives an item the handlers that open the app's one menu (../Menu.tsx) at the
 * pointer, or below the item from the keyboard; Escape gives the item the focus back. `menu` is
 * rendered once, anywhere (it is portalled).
 */
export function useItemMenu(): { readonly bind: (label: string, items: () => readonly MenuItem[]) => ItemMenuProps; readonly menu: ReactNode } {
  const [open, setOpen] = useState<Open | null>(null);
  const byKey = useRef(0);
  const bind = useCallback(
    (label: string, items: () => readonly MenuItem[]): ItemMenuProps => ({
      onContextMenu: (event) => {
        event.preventDefault();
        event.stopPropagation();
        // The browser's own `contextmenu` after the menu key, which already opened the menu.
        if (Date.now() - byKey.current < KEY_ECHO_MS) return;
        setOpen({ anchor: { left: event.clientX, top: event.clientY, bottom: event.clientY }, label, items: items(), from: event.currentTarget });
      },
      onKeyDown: (event) => {
        if (!asksForMenu(event)) return;
        event.preventDefault();
        event.stopPropagation();
        byKey.current = Date.now();
        setOpen({ anchor: anchorOf(event.currentTarget), label, items: items(), from: event.currentTarget });
      },
    }),
    [],
  );
  const menu = open === null ? null : (
    <AnchoredMenu
      anchor={open.anchor}
      label={open.label}
      items={open.items}
      onClose={(refocus) => {
        setOpen(null);
        if (refocus) open.from.focus();
      }}
    />
  );
  return { bind, menu };
}

/**
 * The menu items of a place (R-3.6.148): Open (as a click does), Open in new tab and Open to the
 * side (the layout's own actions, R-3.6.107). `onNavigate` runs after each (the phone's drawer
 * closes).
 */
export function usePlaceItems(): (route: Route, onNavigate?: () => void) => MenuItem[] {
  const t = useT();
  const layout = useLayoutActions();
  return useMemo(
    () => (route: Route, onNavigate?: () => void) => [
      {
        key: "open",
        label: t("context.open"),
        onSelect: () => {
          go(formatHash(route));
          onNavigate?.();
        },
      },
      {
        key: "openTab",
        label: t("tabs.openInNew"),
        onSelect: () => {
          layout.openTab(route);
          onNavigate?.();
        },
      },
      {
        key: "openBeside",
        label: t("tabs.openBeside"),
        onSelect: () => {
          layout.openBeside(route);
          onNavigate?.();
        },
      },
    ],
    [t, layout],
  );
}
