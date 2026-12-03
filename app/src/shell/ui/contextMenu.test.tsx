// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.148 (docs/decisions/2026-12-03-right-click-opens-the-app-s-own-menus-never-the-web-view-s.md):
// right-click never shows the web view's own menu outside text being edited; a sidebar place, a
// recent note, a project and a task row open the app's own menu, by right-click, the menu key and
// Shift+F10. The inventory at the end: every context menu the app had before keeps opening as it
// did (the owner's condition: "as long as we do not remove context actions where we have
// intentionally added them").
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { NotePath, VaultId } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { present, ready, renderApp, rowOf, showInbox } from "../../test/render";
import { settle } from "../../test/settle";
import { rememberNote, recentNotes } from "../notes/recent";
import { asksForMenu, inEditableText, installContextMenuRule, onNativeContextMenu } from "./contextMenu";
import { LONG_PRESS_MS, onLongPress } from "./touch";

const say = (message: string, values: Record<string, string>) => Object.entries(values).reduce((text, [key, value]) => text.replace(`{${key}}`, value), message);
const at = (hash: string) => {
  window.location.hash = hash;
};
const sidebar = () => present(document.getElementById("sidebar"));
/** A right-click on `target`; true when the web view's own menu would show (nothing prevented it). */
const rightClick = (target: Element) => fireEvent.contextMenu(target);
const menuItems = (name: string) =>
  within(screen.getByRole("menu", { name }))
    .getAllByRole("menuitem")
    .map((i) => i.textContent);
const PLACE_ITEMS = [en["context.open"], en["tabs.openInNew"], en["tabs.openBeside"]];

/** Chooses Show in notes tree in the open menu; the sidebar's notes tree, once `row` has the focus. */
async function showInTree(row: string): Promise<HTMLElement> {
  await userEvent.click(screen.getByRole("menuitem", { name: en["context.showInTree"] }));
  const tree = within(sidebar()).getByRole("tree", { name: en["nav.notes"] });
  await waitFor(() => {
    expect(within(tree).getByRole("treeitem", { name: row })).toHaveFocus();
  });
  return tree;
}

/** The elements a test put in the page itself, taken out after it (the app's own root is the renderer's). */
const own: Element[] = [];
function put(...elements: Element[]): void {
  for (const element of elements) {
    document.body.append(element);
    own.push(element);
  }
}

afterEach(() => {
  window.localStorage.clear();
  at("");
  for (const element of own.splice(0)) element.remove();
});

/** A right-click on `target` with only the rule listening; whether the native menu would show. */
function nativeShows(target: Element): boolean {
  const stop = installContextMenuRule(document);
  try {
    return target.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true }));
  } finally {
    stop();
  }
}

describe("R-3.6.148: the web view's own menu shows only in text being edited", () => {
  it("keeps it in text fields, text areas and editable content, and nowhere else", () => {
    const text = document.createElement("input");
    const search = Object.assign(document.createElement("input"), { type: "search" });
    const box = Object.assign(document.createElement("input"), { type: "checkbox" });
    const readOnly = Object.assign(document.createElement("input"), { readOnly: true });
    const area = document.createElement("textarea");
    const disabled = Object.assign(document.createElement("textarea"), { disabled: true });
    const editor = document.createElement("div");
    editor.setAttribute("contenteditable", "true");
    const line = document.createElement("span");
    editor.append(line);
    // A widget the editor marks as not editable (a chip, a table): not text being edited.
    const widget = document.createElement("span");
    widget.setAttribute("contenteditable", "false");
    const inWidget = document.createElement("b");
    widget.append(inWidget);
    editor.append(widget);
    const link = Object.assign(document.createElement("a"), { href: "#/today", textContent: "Today" });
    const plain = document.createElement("div");
    put(text, search, box, readOnly, area, disabled, editor, link, plain);
    for (const shows of [text, search, area, editor, line]) expect(nativeShows(shows), shows.outerHTML).toBe(true);
    for (const hidden of [box, readOnly, disabled, widget, inWidget, link, plain, document.body]) expect(nativeShows(hidden), hidden.outerHTML).toBe(false);
  });

  it("reads text being edited inside a shadow root, as the note editor's is", () => {
    const host = document.createElement("div");
    put(host);
    const shadow = host.attachShadow({ mode: "open" });
    const content = document.createElement("div");
    content.setAttribute("contenteditable", "true");
    const text = document.createElement("span");
    content.append(text);
    shadow.append(content);
    expect(nativeShows(text)).toBe(true);
    // As the rule reads it, while the event runs (its path is empty after).
    let editable: boolean | null = null;
    text.addEventListener("contextmenu", (event) => {
      editable = inEditableText(event);
    });
    text.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true }));
    expect(editable).toBe(true);
  });

  it("leaves a right-click a handler of the app's own took as it is", () => {
    const row = document.createElement("div");
    put(row);
    const own = vi.fn((event: Event) => {
      event.preventDefault();
    });
    row.addEventListener("contextmenu", own);
    expect(nativeShows(row)).toBe(false);
    expect(own).toHaveBeenCalledTimes(1);
    // The rule alone, on an event already prevented: it does nothing more.
    const event = new MouseEvent("contextmenu", { cancelable: true });
    event.preventDefault();
    onNativeContextMenu(event);
    expect(event.defaultPrevented).toBe(true);
  });

  it("opens a menu with the menu key or Shift+F10, never with F10 alone or a modifier held", () => {
    const key = (key: string, more: Partial<KeyboardEvent> = {}) => ({ key, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...more });
    expect(asksForMenu(key("ContextMenu"))).toBe(true);
    expect(asksForMenu(key("F10", { shiftKey: true }))).toBe(true);
    expect(asksForMenu(key("F10"))).toBe(false);
    expect(asksForMenu(key("F10", { shiftKey: true, ctrlKey: true }))).toBe(false);
    expect(asksForMenu(key("ContextMenu", { altKey: true }))).toBe(false);
    expect(asksForMenu(key("m"))).toBe(false);
  });
});

describe("R-3.6.148: right-click in the app", () => {
  it("opens Open, Open in new tab and Open to the side on a sidebar place, never the web view's menu", async () => {
    at("#/inbox");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    const upcoming = within(sidebar()).getByRole("link", { name: en["nav.upcoming"] });
    expect(rightClick(upcoming)).toBe(false);
    const name = say(en["context.placeActions"], { name: en["nav.upcoming"] });
    expect(menuItems(name)).toEqual(PLACE_ITEMS);
    expect(screen.getByRole("menuitem", { name: en["context.open"] })).toHaveFocus();
    // Open in new tab: a second tab, shown.
    await userEvent.click(screen.getByRole("menuitem", { name: en["tabs.openInNew"] }));
    await settle();
    expect(within(screen.getByRole("tablist", { name: en["tabs.label"] })).getAllByRole("tab").map((t) => t.textContent)).toEqual([en["nav.inbox"], en["nav.upcoming"]]);
    // Open: in the shown tab, as a click does.
    rightClick(within(sidebar()).getByRole("link", { name: en["nav.today"] }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["context.open"] }));
    expect(window.location.hash).toBe("#/today");
    // Every place below the tabs has the same menu: Settings, Changes and Insights.
    for (const place of [en["settings.title"], en["nav.changes"], en["nav.insights"], en["nav.agents"], en["nav.projects"]]) {
      expect(rightClick(within(sidebar()).getByRole("link", { name: new RegExp(`^${place}`) }))).toBe(false);
      expect(menuItems(say(en["context.placeActions"], { name: place }))).toEqual(PLACE_ITEMS);
      await userEvent.keyboard("{Escape}");
    }
  });

  it("opens the same menu with the menu key or Shift+F10 on the focused place, and Escape gives the focus back", async () => {
    at("#/today");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    const inbox = within(sidebar()).getByRole("link", { name: en["nav.inbox"] });
    act(() => {
      inbox.focus();
    });
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    const name = say(en["context.placeActions"], { name: en["nav.inbox"] });
    expect(menuItems(name)).toEqual(PLACE_ITEMS);
    expect(screen.getByRole("menuitem", { name: en["context.open"] })).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(inbox).toHaveFocus();
    await userEvent.keyboard("{ContextMenu}");
    expect(menuItems(name)).toEqual(PLACE_ITEMS);
  });

  it("opens nothing on empty space or a heading, and keeps the web view's menu in a text field", async () => {
    at("#/today");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    expect(rightClick(screen.getByRole("heading", { level: 1, name: en["nav.today"] }))).toBe(false);
    expect(rightClick(within(sidebar()).getByRole("tablist"))).toBe(false);
    expect(rightClick(sidebar())).toBe(false);
    expect(screen.queryByRole("menu")).toBeNull();
    // Quick capture's field: text being edited, where spelling and paste live.
    await userEvent.keyboard("q");
    const field = await screen.findByRole("combobox", { name: en["capture.label"] });
    expect(rightClick(field)).toBe(true);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("offers a recent note Open, Open in new tab, Open to the side, Copy link, Show in notes tree and Remove from Recent", async () => {
    rememberNote("v-personal", "Landing page.md");
    rememberNote("v-personal", PROJECT_PATH);
    const user = userEvent.setup();
    at("#/notes");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    const recent = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    const project = await within(recent).findByRole("link", { name: "Website relaunch" });
    const name = say(en["context.placeActions"], { name: "Website relaunch" });
    expect(rightClick(project)).toBe(false);
    expect(menuItems(name)).toEqual([...PLACE_ITEMS, en["link.copy"], en["context.showInTree"], en["context.removeFromRecent"]]);
    // Show in notes tree: the folders it is in open, and its row (its folder's, for an index.md) has the focus.
    const tree = await showInTree("Website relaunch");
    expect(within(tree).getByRole("treeitem", { name: "projects" })).toHaveAttribute("aria-expanded", "true");
    // Copy link says so.
    rightClick(within(recent).getByRole("link", { name: "Website relaunch" }));
    await user.click(screen.getByRole("menuitem", { name: en["link.copy"] }));
    expect(await screen.findByText(en["link.copied"])).toBeInTheDocument();
    // Remove from Recent: off the list; the note itself stays.
    rightClick(within(recent).getByRole("link", { name: "Website relaunch" }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["context.removeFromRecent"] }));
    await waitFor(() => {
      expect(within(recent).queryByRole("link", { name: "Website relaunch" })).toBeNull();
    });
    expect(recentNotes().map((n) => n.path)).toEqual(["Landing page.md"]);
    expect(within(tree).getByRole("treeitem", { name: "Website relaunch" })).toBeInTheDocument();
  });

  // Regression (review, 2026-12-03): a project page's Notes tab tree took the request too, and
  // the focus landed there, not in the sidebar's notes tree R-3.6.148 names.
  it("shows a recent note in the sidebar's notes tree, not in a project page's tree of its folder", async () => {
    const design = "projects/Website relaunch/Design notes.md" as NotePath;
    rememberNote("v-personal", design);
    const core = createDemoCore({ conflicts: false });
    core.data.noteList = [...core.data.noteList, { vault: "v-personal" as VaultId, path: design, title: "Design notes" }];
    at("#/projects/website?tab=notes");
    renderApp({ core });
    await ready();
    const main = present(document.querySelector("main"));
    const projectTree = await within(main).findByRole("tree");
    expect(await within(projectTree).findByRole("treeitem", { name: "Design notes" })).toBeInTheDocument();
    await userEvent.click(within(sidebar()).getByRole("tab", { name: en["nav.notes"] }));
    const recent = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    rightClick(await within(recent).findByRole("link", { name: "Design notes" }));
    const tree = await showInTree("Design notes");
    await settle();
    expect(within(tree).getByRole("treeitem", { name: "Design notes" })).toHaveFocus();
  });

  it("opens a task row's … menu by right-click and by the menu key in the list; its title being edited keeps the field's menu", async () => {
    const core = createDemoCore({ conflicts: false });
    const title = "Buy a birthday present for Mia";
    const list = await showInbox(core, title);
    const name = say(en["task.action.more"], { title });
    expect(rightClick(within(list).getByText(title))).toBe(false);
    expect(menuItems(name)).toContain(en["link.copy"]);
    expect(menuItems(name)).toContain(en["task.delete"]);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    // The menu key in the list: the selected row's "…".
    act(() => {
      list.focus();
    });
    await userEvent.keyboard("{ContextMenu}");
    expect(menuItems(name)).toContain(en["task.delete"]);
    // The browser's own contextmenu after the menu key lands on the focused menu item: the menu
    // stays a key-opened one, so Escape gives the list the focus back and its keys go on.
    const focusedItem = document.activeElement;
    expect(focusedItem).toHaveAttribute("role", "menuitem");
    rightClick(present(focusedItem));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(list).toHaveFocus();
    // Shift+F10 opens it too, and Escape gives the list the focus back.
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(menuItems(name)).toContain(en["task.delete"]);
    await userEvent.keyboard("{Escape}");
    expect(list).toHaveFocus();
    // Opened by a right-click: Escape leaves the list alone.
    rightClick(within(list).getByText(title));
    expect(menuItems(name)).toContain(en["task.delete"]);
    await userEvent.keyboard("{Escape}");
    expect(list).not.toHaveFocus();
    // Editing the title: the text field's own menu, no row menu.
    const row = rowOf(list, title);
    await userEvent.click(within(row).getByRole("button", { name: say(en["task.editTitleOf"], { title }) }));
    const field = present(row.querySelector("input"));
    expect(rightClick(field)).toBe(true);
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

describe("R-3.6.148: the context menus the app had keep opening as they did", () => {
  it("the notes tree's row menu, by right-click and by Shift+F10 (R-3.6.41)", async () => {
    at("#/notes");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    const tree = await within(sidebar()).findByRole("tree", { name: en["nav.notes"] });
    const row = await within(tree).findByRole("treeitem", { name: "Landing page" });
    expect(rightClick(row)).toBe(false);
    expect(menuItems(say(en["notes.actions"], { name: "Landing page" }))).toEqual(expect.arrayContaining([en["notes.rename"], en["notes.moveTo"], en["link.copy"], en["notes.delete"]]));
    await userEvent.keyboard("{Escape}");
    act(() => {
      row.focus();
    });
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(screen.getByRole("menuitem", { name: en["notes.rename"] })).toHaveFocus();
  });

  it("a sidebar project's menu, its own actions kept (R-3.6.61)", async () => {
    at("#/today");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await ready();
    const projects = await within(sidebar()).findByRole("list", { name: en["nav.projects"] });
    const link = await within(projects).findByRole("link", { name: "Website relaunch" });
    expect(rightClick(present(link.closest("li")))).toBe(false);
    const items = menuItems(say(en["project.menu"], { title: "Website relaunch" }));
    expect(items.slice(0, 3)).toEqual(PLACE_ITEMS);
    expect(items).toContain(en["project.markDone"]);
    expect(items).toContain(en["project.archive"]);
    // Regression (review, 2026-12-03): Escape gave the focus to the "…" button, not the project.
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    act(() => {
      link.focus();
    });
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(menuItems(say(en["project.menu"], { title: "Website relaunch" })).slice(0, 3)).toEqual(PLACE_ITEMS);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(link).toHaveFocus();
    await userEvent.keyboard("{ContextMenu}");
    await userEvent.keyboard("{Escape}");
    expect(link).toHaveFocus();
    // Opened by its "…": Escape gives the "…" the focus back.
    const more = within(present(link.closest("li"))).getByRole("button", { name: say(en["project.menu"], { title: "Website relaunch" }) });
    await userEvent.click(more);
    await userEvent.keyboard("{Escape}");
    expect(more).toHaveFocus();
  });

  it("a long press on touch still opens its menu, and holds back the web view's (the table rows' rule)", () => {
    vi.useFakeTimers();
    const stopRule = installContextMenuRule(document);
    try {
      const cell = document.createElement("td");
      put(cell);
      const pressed = vi.fn();
      const stop = onLongPress(cell, pressed);
      const down = new MouseEvent("pointerdown", { bubbles: true }) as MouseEvent & { pointerType: string };
      Object.defineProperty(down, "pointerType", { value: "touch" });
      cell.dispatchEvent(down);
      const held = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
      cell.dispatchEvent(held);
      expect(held.defaultPrevented).toBe(true);
      vi.advanceTimersByTime(LONG_PRESS_MS);
      expect(pressed).toHaveBeenCalledTimes(1);
      stop();
    } finally {
      stopRule();
      vi.useRealTimers();
    }
  });
});
