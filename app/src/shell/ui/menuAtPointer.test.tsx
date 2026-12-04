// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.157 (product owner, 2026-12-04: "in the task view, the context menu always pops up at the
// far end of the task, not where the cursor is"): a menu a right-click opens opens where the
// pointer was, kept inside the window, on task rows and every other place with the app's own
// right-click menu (R-3.6.148); opened by a key or by its "…", it stays where it was. Its keys,
// Escape and where the focus goes back are as before.
import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { notesTreeRow, present, showInbox } from "../../test/render";

const say = (message: string, values: Record<string, string>) => Object.entries(values).reduce((text, [key, value]) => text.replace(`{${key}}`, value), message);
const sidebar = () => present(document.getElementById("sidebar"));
/** The gap between the anchor and a menu (AnchoredPopover's GAP). */
const GAP = 4;

afterEach(() => {
  window.localStorage.clear();
  window.location.hash = "";
});

/** The open menu named `name`, and its place as its style says it. */
function placed(name: string) {
  const menu = screen.getByRole("menu", { name });
  return { menu, left: parseFloat(menu.style.left), top: parseFloat(menu.style.top), bottom: menu.style.bottom };
}

describe("R-3.6.157: a right-click's menu opens where the pointer was", () => {
  it("on a task row, not at the row's end; its keys, Escape and focus as before", async () => {
    const title = "Buy a birthday present for Mia";
    const list = await showInbox(createDemoCore({ conflicts: false }), title);
    const name = say(en["task.action.more"], { title });
    fireEvent.contextMenu(within(list).getByText(title), { clientX: 180, clientY: 140 });
    const { menu, left, top } = placed(name);
    expect([left, top]).toEqual([180, 140 + GAP]);
    expect(menu).toHaveClass("row-menu__list--at");
    // Portalled out of the row: nothing around it clips or moves it.
    expect(menu.closest('[role="treeitem"]')).toBeNull();
    // The arrows move through it, wrapping, from its first item.
    const items = within(menu).getAllByRole("menuitem");
    expect(items[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowUp}");
    expect(items.at(-1)).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(items[1]).toHaveFocus();
    // Escape closes it; as before for a right-click, the focus goes to the row's "…".
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.getByRole("button", { name })).toHaveFocus();
    // A choice in it acts as from the "…".
    fireEvent.contextMenu(within(list).getByText(title), { clientX: 60, clientY: 90 });
    await userEvent.click(within(screen.getByRole("menu", { name })).getByRole("menuitem", { name: en["task.delete"] }));
    expect(await screen.findByText(en["task.deleted"])).toBeInTheDocument();
  });

  it("opened by the menu key or the \"…\", a task row's menu stays below its button", async () => {
    const title = "Buy a birthday present for Mia";
    const list = await showInbox(createDemoCore({ conflicts: false }), title);
    const name = say(en["task.action.more"], { title });
    act(() => {
      list.focus();
    });
    await userEvent.keyboard("{ContextMenu}");
    let menu = screen.getByRole("menu", { name });
    expect(menu).toHaveClass("row-menu__list");
    expect(menu).not.toHaveClass("row-menu__list--at");
    expect(menu.closest('[role="treeitem"]')).not.toBeNull();
    await userEvent.keyboard("{Escape}");
    expect(list).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name }));
    menu = screen.getByRole("menu", { name });
    expect(menu).not.toHaveClass("row-menu__list--at");
    expect(menu.closest('[role="treeitem"]')).not.toBeNull();
  });

  it("stays inside the window near its right and bottom edges", async () => {
    const title = "Buy a birthday present for Mia";
    const list = await showInbox(createDemoCore({ conflicts: false }), title);
    const name = say(en["task.action.more"], { title });
    fireEvent.contextMenu(within(list).getByText(title), { clientX: window.innerWidth - 5, clientY: window.innerHeight - 5 });
    const { left, bottom } = placed(name);
    // Moved left by its width; above the pointer, its bottom edge at it.
    expect(left).toBeLessThan(window.innerWidth - 200);
    expect(left).toBeGreaterThanOrEqual(GAP);
    expect(bottom).toBe(`${String(5 + GAP)}px`);
  });

  it("on a sidebar project, a notes-tree row and a sidebar place", async () => {
    // A notes-tree row (R-3.6.41).
    const row = await notesTreeRow(createDemoCore({ conflicts: false }), "Landing page");
    fireEvent.contextMenu(row, { clientX: 120, clientY: 200 });
    expect(placed(say(en["notes.actions"], { name: "Landing page" })).left).toBe(120);
    expect(placed(say(en["notes.actions"], { name: "Landing page" })).top).toBe(200 + GAP);
    await userEvent.keyboard("{Escape}");
    expect(row).toHaveFocus();
    // From the keyboard it hangs below the row, as before.
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    const box = row.getBoundingClientRect();
    expect(placed(say(en["notes.actions"], { name: "Landing page" })).top).toBe(box.bottom + GAP);
    await userEvent.keyboard("{Escape}");
    // A sidebar project (R-3.6.61): at the pointer when right-clicked, below its "…" otherwise.
    window.location.hash = "#/today";
    const projects = await within(sidebar()).findByRole("list", { name: en["nav.projects"] });
    const link = await within(projects).findByRole("link", { name: "Website relaunch" });
    const projectMenu = say(en["project.menu"], { title: "Website relaunch" });
    fireEvent.contextMenu(present(link.closest("li")), { clientX: 90, clientY: 300 });
    expect([placed(projectMenu).left, placed(projectMenu).top]).toEqual([90, 300 + GAP]);
    expect(placed(projectMenu).menu).toHaveClass("row-menu__list--at");
    await userEvent.keyboard("{Escape}");
    expect(link).toHaveFocus();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    expect(placed(projectMenu).menu).not.toHaveClass("row-menu__list--at");
    await userEvent.keyboard("{Escape}");
    // A sidebar place (R-3.6.148) opened there already.
    const today = within(sidebar()).getByRole("link", { name: new RegExp(en["nav.today"]) });
    fireEvent.contextMenu(today, { clientX: 70, clientY: 50 });
    const place = screen.getByRole("menu");
    expect([parseFloat(place.style.left), parseFloat(place.style.top)]).toEqual([70, 50 + GAP]);
  });
});
