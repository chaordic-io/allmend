// SPDX-License-Identifier: AGPL-3.0-or-later
// The desktop shell's app menu on macOS (R-3.6.107; docs/decisions/2026-12-01-on-macos-cmd-w-
// closes-the-active-tab-and-the-window-only-whe.md): its "Close Tab" (Cmd+W) closes the shown tab,
// or the window when one tab is left; the menu's labels come from the catalogues. The menu itself
// is built in app/src-tauri/src/menu.rs, whose label ids these are.
import { useEffect, useRef } from "react";
import type { MessageKey } from "../i18n/messages";
import { useT } from "../i18n/useT";
import type { ShellMenu } from "../platform/api";
import { REPOSITORY_URL } from "../product";
import type { Platform } from "../shortcuts/keymap";
import { saveOpenEditors } from "./editor/openEditor";

/** The menu's labels by their id in app/src-tauri/src/menu.rs (`Label::id`). */
export const MENU_LABELS = {
  about: "menu.about",
  services: "menu.services",
  hide: "menu.hide",
  hideOthers: "menu.hideOthers",
  showAll: "menu.showAll",
  quit: "menu.quit",
  file: "menu.file",
  closeTab: "menu.closeTab",
  closeWindow: "menu.closeWindow",
  openRecent: "menu.openRecent",
  clearRecent: "menu.clearRecent",
  edit: "menu.edit",
  undo: "menu.undo",
  redo: "menu.redo",
  cut: "menu.cut",
  copy: "menu.copy",
  paste: "menu.paste",
  selectAll: "menu.selectAll",
  view: "menu.view",
  fullScreen: "menu.fullScreen",
  window: "menu.window",
  minimize: "menu.minimize",
  zoom: "menu.zoom",
  help: "menu.help",
  // The About box's credits (R-3.6.145), Settings → About's own texts.
  aboutLicence: "about.licence",
  aboutSource: "about.sourceAt",
  aboutNotices: "about.noticesInSettings",
} as const satisfies Record<string, MessageKey>;

/**
 * The menu that takes Cmd+W, where there is one: the desktop shell's on macOS. Elsewhere (Linux,
 * Windows, the web) null, and `Mod-W` stays the page's own shortcut (or the browser's).
 */
export function menuOwningCloseKey(menu: ShellMenu | undefined, keyboard: Platform): ShellMenu | null {
  return menu !== undefined && keyboard === "mac" ? menu : null;
}

/**
 * Wires the menu in: its labels follow the language, and "Close Tab" closes the active tab, or
 * the window with one tab left, once the notes' unsaved text is saved (Linux and Windows keep
 * closing the last tab to Today, R-3.6.107).
 */
export function useAppMenu(menu: ShellMenu | null, tabCount: number, closeTab: () => void): void {
  const t = useT();
  useEffect(() => {
    if (menu === null) return;
    const labels = Object.fromEntries(Object.entries(MENU_LABELS).map(([id, key]) => [id, t(key, { url: REPOSITORY_URL })]));
    // A refusal is reported by the platform adapter; the menu keeps its earlier labels.
    menu.setLabels(labels).catch(() => undefined);
  }, [menu, t]);
  // The latest tab count and close, so the listener is added once.
  const latest = useRef({ tabCount, closeTab });
  useEffect(() => {
    latest.current = { tabCount, closeTab };
  });
  useEffect(() => {
    if (menu === null) return;
    return menu.onCloseTab(() => {
      if (latest.current.tabCount > 1) {
        latest.current.closeTab();
        return;
      }
      // The notes' unsaved text is saved first, so closing the window right after typing loses
      // nothing (E13); text that can't be saved keeps the window open, its editor saying why.
      // A window that can't be closed is reported by the platform adapter.
      void saveOpenEditors()
        .then((saved) => (saved ? menu.closeWindow() : undefined))
        .catch(() => undefined);
    });
  }, [menu]);
}
