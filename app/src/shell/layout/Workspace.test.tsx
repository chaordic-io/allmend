// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.107 to R-3.6.111: tabs and split view in the app — the strip, its keys, the panes and
// their divider, the shortcuts, the address, restoring the layout, print per pane and phones.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { undo } from "@codemirror/commands";
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import de from "../../i18n/locales/de-DE.json";
import en from "../../i18n/locales/en-US.json";
import { LOCALE_NAMES } from "../../i18n/locales";
import { REPOSITORY_URL } from "../../product";
import { CoreError } from "../../core/errors";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { noteEditors } from "../../test/noteEditors";
import { createFakePlatform, present, renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { media, resizeWindow } from "../../test/setup";
import type { NotePath, VaultId } from "../../core/types";
import { formatHash, type Route } from "../../routing/routes";
import * as L from "./layout";
import { LAYOUT_KEY } from "./useLayout";
import { MAIN_HEADING_ID } from "./pane";
import { keptTabs } from "./Workspace";
import { coreParse } from "../../test/coreParse";
import { contextCommands } from "../contextCommands";
import { VAULT } from "../../test/fakeCore";

const note = (path: string): Route => ({ section: "notes", path });

/** Keeps `layout` on the device, as a previous run of the app left it. */
function store(layout: L.Layout): void {
  window.localStorage.setItem(LAYOUT_KEY, L.serializeLayout(layout));
}

/** The layout kept on the device now. */
function stored(): L.Layout | null {
  return L.parseLayout(window.localStorage.getItem(LAYOUT_KEY));
}

const strip = (name = en["tabs.label"]) => screen.getByRole("tablist", { name });
const tabNames = (list: HTMLElement) => within(list).getAllByRole("tab").map((tab) => tab.textContent);
const selected = (list: HTMLElement) => within(list).getAllByRole("tab").find((tab) => tab.getAttribute("aria-selected") === "true")?.textContent;
const heading = () => screen.getAllByRole("heading", { level: 1 }).map((h) => h.textContent);
/**
 * Mod+\ with Today shown leaves one pane: no divider (the sidebar's edge is a separator of its
 * own, R-3.6.150) and Today twice in the one strip.
 */
async function splitKeyLeavesOnePane(): Promise<void> {
  await userEvent.keyboard("{Control>}\\{/Control}");
  await settle();
  expect(screen.queryByRole("separator", { name: en["pane.resize"] })).toBeNull();
  expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.today"]]);
}

/** Two panes, Today and Inbox; their divider and the workspace, its box `box`. */
async function splitWithBox(box: () => DOMRect): Promise<{ readonly divider: HTMLElement; readonly workspace: HTMLElement }> {
  await start(L.openBeside(L.initialLayout({ section: "today" }), { section: "inbox" }, true));
  const divider = screen.getByRole("separator", { name: en["pane.resize"] });
  const workspace = present(divider.parentElement);
  workspace.getBoundingClientRect = box;
  return { divider, workspace };
}

/** The next animation frame, when a handle draws the moves since the last (R-3.6.107). */
const nextFrame = () =>
  act(
    () =>
      new Promise<void>((resolve) => {
        requestAnimationFrame(() => {
          resolve();
        });
      }),
  );

/** Waits for the main area's first page (two panes have two headings), then lets its loads land. */
async function shown(): Promise<void> {
  await screen.findAllByRole("heading", { level: 1 });
  await settle();
}

async function start(layout: L.Layout | null, options: { readonly web?: boolean; readonly hash?: string; readonly core?: ReturnType<typeof createDemoCore> } = {}) {
  if (layout !== null) store(layout);
  window.location.hash = options.hash ?? "";
  const view = renderApp({ core: options.core ?? createDemoCore(), ...(options.web === true ? { platform: createFakePlatform("web") } : {}) });
  await shown();
  return view;
}

/** Closes the Today tab with its close button, named by its title; one tab left, the strip goes. */
async function closeTodayTab(): Promise<void> {
  await userEvent.click(screen.getByRole("button", { name: en["tabs.close"].replace("{title}", en["nav.today"]) }));
  await settle();
  expect(screen.queryByRole("tablist", { name: en["tabs.label"] })).toBeNull();
}

describe("R-3.6.107: the tab strip", () => {
  it("shows no strip with one tab, and one once Mod+click opens a second", async () => {
    await start(null, { hash: "#/today" });
    expect(screen.queryByRole("tablist", { name: en["tabs.label"] })).toBeNull();
    const sidebar = screen.getByRole("navigation", { name: en["nav.label"] });
    fireEvent.click(within(sidebar).getByRole("link", { name: en["nav.inbox"] }), { ctrlKey: true });
    await settle();
    expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.inbox"]]);
    expect(selected(strip())).toBe(en["nav.inbox"]);
    expect(window.location.hash).toBe("#/inbox");
    // A middle click opens one too; a plain click follows the link in the shown tab.
    fireEvent(within(sidebar).getByRole("link", { name: en["nav.upcoming"] }), new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 }));
    await settle();
    expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.inbox"], en["nav.upcoming"]]);
  });

  it("follows the tabs pattern: arrows, Home and End move, Enter shows, Delete closes", async () => {
    let layout = L.initialLayout({ section: "today" });
    layout = L.openTab(layout, { section: "inbox" });
    layout = L.openTab(layout, { section: "upcoming" });
    layout = L.activateTab(layout, layout.panes[0]?.tabs[0]?.id ?? "");
    await start(layout);
    const list = strip();
    const tabs = within(list).getAllByRole("tab");
    expect(tabs.map((tab) => tab.tabIndex)).toEqual([0, -1, -1]);
    expect(tabs[0]).toHaveAttribute("aria-controls", screen.getByRole("tabpanel", { name: en["nav.today"] }).id);
    act(() => {
      tabs[0]?.focus();
    });
    await userEvent.keyboard("{ArrowRight}");
    expect(tabs[1]).toHaveFocus();
    // Manual activation: moving the focus shows nothing yet.
    expect(selected(list)).toBe(en["nav.today"]);
    await userEvent.keyboard("{Enter}");
    await settle();
    expect(selected(list)).toBe(en["nav.inbox"]);
    expect(heading()).toEqual([en["nav.inbox"]]);
    await userEvent.keyboard("{End}");
    expect(within(list).getAllByRole("tab")[2]).toHaveFocus();
    await userEvent.keyboard("{Home}");
    expect(within(list).getAllByRole("tab")[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(within(list).getAllByRole("tab")[2]).toHaveFocus();
    await userEvent.keyboard("{Delete}");
    await settle();
    expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.inbox"]]);
    expect(within(strip()).getAllByRole("tab")[1]).toHaveFocus();
    // Its close button, named by its title.
    await closeTodayTab();
    expect(heading()).toEqual([en["nav.inbox"]]);
  });

  it("names a note's tab by its title", async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), note(PROJECT_PATH)));
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.today"], "Website relaunch"]);
    });
    await settle();
  });
});

describe("R-3.6.107: the tab shortcuts", () => {
  const three = () => L.activateTab(L.openTab(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }), { section: "upcoming" }), "t2");

  it("on the desktop, Ctrl+Tab and Ctrl+Shift+Tab move between tabs and Mod+W closes one", async () => {
    await start(three());
    await userEvent.keyboard("{Control>}{Tab}{/Control}");
    await settle();
    expect(selected(strip())).toBe(en["nav.inbox"]);
    await userEvent.keyboard("{Control>}{Shift>}{Tab}{/Shift}{/Control}");
    await userEvent.keyboard("{Control>}{Shift>}{Tab}{/Shift}{/Control}");
    await settle();
    expect(selected(strip())).toBe(en["nav.upcoming"]);
    await userEvent.keyboard("{Control>}w{/Control}");
    await settle();
    expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.inbox"]]);
  });

  /** The app on macOS at `hash`; its menu, once the page has sent it the English labels. */
  async function macMenu(hash: string) {
    window.location.hash = hash;
    const platform = createFakePlatform();
    renderApp({ core: createDemoCore(), platform, keyboard: "mac" });
    await shown();
    const menu = present(platform.menu);
    // The menu speaks the UI's language: its labels come from the catalogue.
    await waitFor(() => {
      expect(menu.labels.at(-1)).toMatchObject({ closeTab: en["menu.closeTab"], closeWindow: en["menu.closeWindow"], copy: en["menu.copy"] });
    });
    return menu;
  }

  it("on macOS the menu's Close Tab (Cmd+W) closes the shown tab, and the window when one tab is left", async () => {
    // docs/decisions/2026-12-01-on-macos-cmd-w-closes-the-active-tab-and-the-window-only-whe.md
    store(three());
    const menu = await macMenu("");
    // The page leaves Cmd+W to the menu, which takes the key first: a keydown reaching the page closes nothing.
    const closing = new KeyboardEvent("keydown", { key: "w", code: "KeyW", metaKey: true, bubbles: true, cancelable: true });
    act(() => {
      window.dispatchEvent(closing);
    });
    expect(closing.defaultPrevented).toBe(false);
    expect(tabNames(strip())).toHaveLength(3);
    const shownTab = selected(strip());
    act(() => {
      menu.fireCloseTab();
    });
    await settle();
    expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.inbox"], en["nav.upcoming"]].filter((name) => name !== shownTab));
    act(() => {
      menu.fireCloseTab();
    });
    await settle();
    expect(screen.queryByRole("tablist", { name: en["tabs.label"] })).toBeNull();
    expect(menu.closedWindows).toBe(0);
    // One tab left: the window closes, the tab stays.
    act(() => {
      menu.fireCloseTab();
    });
    await settle();
    expect(menu.closedWindows).toBe(1);
    expect(heading()).toHaveLength(1);
  });

  /** The app on macOS on the project's note, its editor made: one tab, or the `layout` kept. */
  async function macNote(layout?: L.Layout) {
    if (layout !== undefined) store(layout);
    window.location.hash = layout === undefined ? formatHash(note(PROJECT_PATH)) : "";
    const platform = createFakePlatform();
    const core = createDemoCore();
    renderApp({ core, platform, keyboard: "mac" });
    await shown();
    const [view] = await noteEditors(1);
    if (view === undefined) throw new Error("an editor");
    await settle();
    const menu = present(platform.menu);
    const writes = () => core.applied.flatMap((a) => a.ops).filter((op) => op.kind === "write_note");
    // How many notes were written when the window closed.
    const writtenAtClose: number[] = [];
    const close = menu.closeWindow.bind(menu);
    vi.spyOn(menu, "closeWindow").mockImplementation(() => {
      writtenAtClose.push(writes().length);
      return close();
    });
    return { core, view, menu, writes, writtenAtClose };
  }

  /** Types into the note, then Cmd+W while the core refuses the save. */
  async function typeThenCloseRefused({ core, view, menu }: Awaited<ReturnType<typeof macNote>>) {
    act(() => {
      view.dispatch({ changes: { from: 0, insert: "Typed " } });
    });
    core.failNext("applyOps", new CoreError("io"));
    act(() => {
      menu.fireCloseTab();
    });
    await settle();
  }

  it("on macOS Cmd+W right after typing saves the note before the window closes (E13)", async () => {
    const { view, menu, writes, writtenAtClose } = await macNote();
    act(() => {
      view.dispatch({ changes: { from: 0, insert: "Typed " } });
    });
    // Within the typing's save delay: nothing written yet.
    expect(writes()).toHaveLength(0);
    act(() => {
      menu.fireCloseTab();
    });
    await waitFor(() => {
      expect(writtenAtClose).toEqual([1]);
    });
    expect(writes()[0]).toMatchObject({ text: expect.stringMatching(/^Typed /u) as unknown });
  });

  it("on macOS Cmd+W keeps the window open when the note's text can't be saved (E13)", async () => {
    const app = await macNote();
    const { menu, writes, writtenAtClose } = app;
    await typeThenCloseRefused(app);
    expect(writes()).toHaveLength(0);
    expect(writtenAtClose).toEqual([]);
    // Saved on the next try, the window closes.
    act(() => {
      menu.fireCloseTab();
    });
    await waitFor(() => {
      expect(writtenAtClose).toEqual([1]);
    });
  });

  it("on macOS Cmd+W keeps the window open over text a closed tab's editor couldn't save (E13)", async () => {
    // The note's tab closes while its save fails: its text is kept, a toast says so. Cmd+W with
    // the one tab left tries it again; the window stays open while it can't be saved.
    const app = await macNote(L.openTab(L.initialLayout({ section: "today" }), note(PROJECT_PATH)));
    const { core, menu, writes } = app;
    await typeThenCloseRefused(app);
    expect(heading()).toEqual([en["nav.today"]]);
    const toast = en["editor.leftUnsaved"].replace("{title}", "Website relaunch").replace("{reason}", en["error.io"]);
    expect(await screen.findByText(toast)).toBeInTheDocument();
    expect(writes()).toHaveLength(0);
    // One tab left: Cmd+W tries the kept text again; refused, the window stays open.
    core.failNext("applyOps", new CoreError("io"));
    act(() => {
      menu.fireCloseTab();
    });
    await settle();
    expect(writes()).toHaveLength(0);
    expect(menu.closedWindows).toBe(0);
    // Saved on the next try, the window closes.
    act(() => {
      menu.fireCloseTab();
    });
    await waitFor(() => {
      expect(menu.closedWindows).toBe(1);
    });
    expect(writes()).toHaveLength(1);
    expect(writes()[0]).toMatchObject({ text: expect.stringMatching(/^Typed /u) as unknown });
  });

  it("on macOS the menu's labels follow a change of the app's language", async () => {
    const menu = await macMenu("#/settings");
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["language.label"] }), LOCALE_NAMES["de-DE"]);
    await waitFor(() => {
      expect(menu.labels.at(-1)).toMatchObject({ closeTab: de["menu.closeTab"], copy: de["menu.copy"] });
    });
    // The About box's lines too, the source line with the repository's address (R-3.6.145).
    expect(menu.labels.at(-1)).toMatchObject({
      aboutLicence: de["about.licence"],
      aboutSource: de["about.sourceAt"].replace("{url}", REPOSITORY_URL),
      aboutNotices: de["about.noticesInSettings"],
    });
  });

  it("on Linux and Windows Mod+W closes the last tab to Today and never the window", async () => {
    store(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }));
    window.location.hash = "";
    const platform = createFakePlatform();
    renderApp({ core: createDemoCore(), platform, keyboard: "other" });
    await shown();
    await userEvent.keyboard("{Control>}w{/Control}");
    await settle();
    await userEvent.keyboard("{Control>}w{/Control}");
    await settle();
    expect(heading()).toEqual([en["nav.today"]]);
    // No menu takes the key there: the page never wires one in, nor closes the window.
    expect(platform.menu?.closedWindows).toBe(0);
    expect(platform.menu?.labels).toEqual([]);
  });

  it("on the web leaves Mod+W and Ctrl+Tab to the browser: the commands do it there", async () => {
    await start(three(), { web: true });
    const closing = new KeyboardEvent("keydown", { key: "w", code: "KeyW", ctrlKey: true, bubbles: true, cancelable: true });
    act(() => {
      window.dispatchEvent(closing);
    });
    const next = new KeyboardEvent("keydown", { key: "Tab", code: "Tab", ctrlKey: true, bubbles: true, cancelable: true });
    act(() => {
      window.dispatchEvent(next);
    });
    expect(closing.defaultPrevented).toBe(false);
    expect(next.defaultPrevented).toBe(false);
    expect(tabNames(strip())).toHaveLength(3);
    await userEvent.keyboard("{Control>}k{/Control}");
    await userEvent.type(screen.getByRole("combobox", { name: en["palette.title"] }), en["tabs.closeCommand"]);
    fireEvent.mouseDown(await screen.findByRole("option", { name: en["tabs.closeCommand"] }));
    await settle();
    expect(tabNames(strip())).toEqual([en["nav.inbox"], en["nav.upcoming"]]);
  });
});

describe("R-3.6.107: two panes", () => {
  it("splits with Mod+\\, each pane a region with its strip, the divider a separator the keys move", async () => {
    await start(null, { hash: "#/today" });
    await userEvent.keyboard("{Control>}\\{/Control}");
    await settle();
    const left = screen.getByRole("region", { name: en["pane.left"] });
    const right = screen.getByRole("region", { name: en["pane.right"] });
    // The new pane has the focus (WCAG 2.4.3) and shows the same place.
    expect(right).toHaveFocus();
    expect(within(left).getByRole("tablist", { name: en["tabs.labelLeft"] })).toBeInTheDocument();
    expect(within(right).getByRole("heading", { level: 1 })).toHaveTextContent(en["nav.today"]);
    // Each heading names its own page.
    const ids = screen.getAllByRole("heading", { level: 1 }).map((h) => h.id);
    expect(new Set(ids).size).toBe(2);
    const divider = screen.getByRole("separator", { name: en["pane.resize"] });
    expect(divider).toHaveAttribute("aria-valuenow", "50");
    act(() => {
      divider.focus();
    });
    await userEvent.keyboard("{ArrowRight}");
    expect(divider).toHaveAttribute("aria-valuenow", "55");
    await userEvent.keyboard("{Home}");
    expect(divider).toHaveAttribute("aria-valuenow", "20");
    expect(stored()?.divider).toBe(L.DIVIDER_MIN);
    // A link followed in the left pane opens there: a click makes it the active one.
    fireEvent.pointerDown(within(left).getByRole("heading", { level: 1 }));
    await settle();
    expect(left).toHaveClass("pane--active");
    await splitKeyLeavesOnePane();
    // Joining moves the focus back to the main area (WCAG 2.4.3).
    expect(document.getElementById("main")).toHaveFocus();
  });

  it("moves the focus to the remaining main area when a pane's last tab is closed (WCAG 2.4.3)", async () => {
    await start(L.openBeside(L.initialLayout({ section: "today" }), { section: "inbox" }, true));
    const right = screen.getByRole("region", { name: en["pane.right"] });
    await userEvent.click(within(right).getByRole("button", { name: en["tabs.close"].replace("{title}", en["nav.inbox"]) }));
    await settle();
    expect(screen.queryByRole("region", { name: en["pane.right"] })).toBeNull();
    expect(document.activeElement).not.toBe(document.body);
    expect(document.getElementById("main")).toHaveFocus();
  });

  it("names a project's tab by its title, as its page heading", async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), { section: "projects", key: "website" }));
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.today"], "Website relaunch"]);
    });
    expect(screen.getByRole("button", { name: en["tabs.close"].replace("{title}", "Website relaunch") })).toBeInTheDocument();
    await settle();
  });

  it("opens a note from the one field beside the open one with Mod+Enter", async () => {
    await start(null, { hash: "#/today" });
    await userEvent.keyboard("{Control>}k{/Control}");
    // The field's first row: the vault's note, listed while the field is empty.
    await within(await screen.findByRole("group", { name: en["nav.notes"] })).findByRole("option", { name: /Website relaunch/ });
    fireEvent.keyDown(screen.getByRole("combobox", { name: en["palette.title"] }), { key: "Enter", ctrlKey: true });
    const right = await screen.findByRole("region", { name: en["pane.right"] });
    expect(await within(right).findByRole("heading", { level: 1, name: "Website relaunch" })).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: en["pane.left"] })).getByRole("heading", { level: 1 })).toHaveTextContent(en["nav.today"]);
    await settle();
  });

  it("opens a tab instead where the window has no room for two panes", async () => {
    media.width = 1200;
    await start(null, { hash: "#/today" });
    await splitKeyLeavesOnePane();
  });
});

describe("R-3.6.52, R-3.6.107: print prints the active pane", () => {
  let printed: string[];
  let spy: { mockRestore: () => void } | null = null;
  beforeEach(() => {
    printed = [];
    spy = vi.spyOn(window, "print").mockImplementation(() => {
      printed.push(document.querySelector('[data-testid="print-view"] h1')?.textContent ?? "");
    });
  });
  afterEach(() => {
    spy?.mockRestore();
  });

  it("prints the list of the pane last clicked", async () => {
    await start(L.openBeside(L.initialLayout({ section: "today" }), { section: "inbox" }, true));
    await screen.findAllByRole("tree");
    await userEvent.keyboard("{Control>}p{/Control}");
    await waitFor(() => {
      expect(printed).toEqual([en["nav.inbox"]]);
    });
    fireEvent.pointerDown(within(screen.getByRole("region", { name: en["pane.left"] })).getByRole("heading", { level: 1 }));
    await userEvent.keyboard("{Control>}p{/Control}");
    await waitFor(() => {
      expect(printed).toEqual([en["nav.inbox"], en["nav.today"]]);
    });
    await settle();
  });
});

describe("R-3.6.108: the layout is kept on the device", () => {
  it("comes back after a restart, its active tab shown; a note gone since is dropped", async () => {
    let layout = L.openTab(L.initialLayout({ section: "today" }), note("Gone.md"));
    layout = L.openTab(layout, { section: "inbox" });
    layout = L.openBeside(layout, { section: "upcoming" }, true);
    const first = await start(layout);
    await waitFor(() => {
      expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelLeft"] }))).toEqual([en["nav.today"], en["nav.inbox"]]);
    });
    expect(screen.getByRole("region", { name: en["pane.right"] })).toHaveClass("pane--active");
    expect(window.location.hash).toBe("#/upcoming");
    first.unmount();
    window.location.hash = "";
    renderApp({ core: createDemoCore() });
    await shown();
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelLeft"] }))).toEqual([en["nav.today"], en["nav.inbox"]]);
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelRight"] }))).toEqual([en["nav.upcoming"]]);
    expect(stored()?.panes.map((p) => p.tabs.length)).toEqual([2, 1]);
  });

  it("drops a tab whose vault is no longer open; a tab without a vault is the first vault's", async () => {
    const core = createDemoCore();
    const personal = core.data.vaults[0];
    if (personal === undefined) throw new Error("the demo has a vault");
    const team = { ...personal, id: "v-team" as VaultId, name: "Team" };
    core.data.vaults = [...core.data.vaults, team];
    // A note only the second vault has: without a vault key the tab looks in the first and finds none.
    core.data.noteList = [...core.data.noteList, { vault: team.id, path: "Team plan.md" as NotePath, title: "Team plan" }];
    const kept: Route[] = [{ section: "today" }, note("Landing page.md"), { section: "notes", path: "Team plan.md", vault: team.id }];
    let layout = L.initialLayout(kept[0] ?? { section: "today" });
    for (const route of [kept[1], { section: "notes", path: "Landing page.md", vault: "v-gone" } as Route, note("Team plan.md"), kept[2]]) {
      if (route !== undefined) layout = L.openTab(layout, route);
    }
    store(layout);
    window.location.hash = "";
    renderApp({ core });
    await shown();
    await waitFor(() => {
      expect(L.allTabs(stored() ?? layout).map(({ tab }) => tab.route)).toEqual(kept);
    });
  });

  it("opens on Today as before when only one tab was left (R-3.6.2)", async () => {
    await start(L.initialLayout({ section: "inbox" }));
    expect(heading()).toEqual([en["nav.today"]]);
    expect(screen.queryByRole("tablist", { name: en["tabs.label"] })).toBeNull();
  });

  it("opens the address it starts at in the active tab (R-3.6.110)", async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }), { hash: "#/upcoming" });
    expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.upcoming"]]);
    expect(heading()).toEqual([en["nav.upcoming"]]);
  });
});

describe("R-3.6.107, R-3.6.110: a search in the inactive pane", () => {
  // The search page keeps its words in the address; drawn in the pane that is not active (a
  // restored split, or a window widened from narrow), it neither moves the active tab to the
  // search nor takes the focus, which would make its own pane the active one.
  const layout = () => L.openBeside(L.initialLayout({ section: "search", q: "plan" }), { section: "upcoming" }, true);
  const right = () => screen.getByRole("region", { name: en["pane.right"] });
  async function keepsTheActiveTab(): Promise<void> {
    await settle();
    expect(window.location.hash).toBe("#/upcoming");
    expect(right()).toHaveClass("pane--active");
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelRight"] }))).toEqual([en["nav.upcoming"]]);
    expect(L.activeTab(stored() ?? layout()).route).toEqual({ section: "upcoming" });
  }

  it("leaves the active tab and pane as they were left after a restart", async () => {
    await start(layout());
    await keepsTheActiveTab();
  });

  it("leaves them when the window is widened from narrow", async () => {
    media.width = 500;
    // At a phone's width an address that names no place opens Today (R-3.6.2, app-sync §3.19):
    // the address names the shown tab's place, as a reload's does.
    await start(layout(), { hash: "#/upcoming" });
    expect(heading()).toEqual([en["nav.upcoming"]]);
    act(() => {
      resizeWindow(1440);
    });
    await screen.findByRole("tablist", { name: en["tabs.labelLeft"] });
    await keepsTheActiveTab();
  });
});

describe("R-3.6.110: the address and Back", () => {
  it("keeps the address the active tab's, and Back returns to the tab a step was made in", async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }));
    expect(window.location.hash).toBe("#/inbox");
    // Following a link changes the shown tab only.
    window.location.hash = "#/upcoming";
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.upcoming"]]);
    });
    // Showing the first tab is a step of its own.
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    expect(window.location.hash).toBe("#/today");
    act(() => {
      window.history.back();
    });
    await waitFor(() => {
      expect(selected(strip())).toBe(en["nav.upcoming"]);
    });
    act(() => {
      window.history.back();
    });
    await waitFor(() => {
      expect(tabNames(strip())).toEqual([en["nav.today"], en["nav.inbox"]]);
    });
    expect(selected(strip())).toBe(en["nav.inbox"]);
    expect(formatHash({ section: "inbox" })).toBe(window.location.hash);
    await settle();
  });
});

describe("R-3.6.111: phones", () => {
  it("draw no strip and no split, and list the open tabs in the empty one field", async () => {
    media.width = 500;
    // The address names the shown tab's place: without one a phone opens Today (R-3.6.2, app-sync §3.19).
    await start(L.openBeside(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }), { section: "upcoming" }, true), { hash: "#/upcoming" });
    expect(screen.queryByRole("tablist", { name: en["tabs.label"] })).toBeNull();
    expect(screen.queryByRole("separator")).toBeNull();
    expect(heading()).toEqual([en["nav.upcoming"]]);
    await userEvent.keyboard("{Control>}k{/Control}");
    const open = await screen.findByRole("group", { name: en["tabs.open"] });
    expect(within(open).getAllByRole("option").map((o) => o.textContent)).toEqual([en["nav.today"], en["nav.inbox"], `${en["nav.upcoming"]}${en["tabs.current"]}`]);
    fireEvent.mouseDown(within(open).getByRole("option", { name: en["nav.inbox"] }));
    await settle();
    expect(heading()).toEqual([en["nav.inbox"]]);
    // The split is kept for a wider window.
    expect(stored()?.panes).toHaveLength(2);
  });
});

describe("R-3.6.109: a layout change keeps the shown note's editor", () => {
  it("keeps its view, and its undo, when the hidden tab closes and when the view splits", async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), note(PROJECT_PATH)));
    const [view] = await noteEditors(1);
    if (view === undefined) throw new Error("an editor");
    const before = view.state.doc.toString();
    act(() => {
      view.dispatch({ changes: { from: 0, insert: "Typed " } });
    });
    // Closing the tab not shown takes the strip away.
    await closeTodayTab();
    expect((await noteEditors(1))[0]).toBe(view);
    act(() => {
      view.contentDOM.blur();
    });
    await userEvent.keyboard("{Control>}\\{/Control}");
    await settle();
    const left = screen.getByRole("region", { name: en["pane.left"] });
    const [first] = await noteEditors(2);
    expect(first).toBe(view);
    const root = view.dom.getRootNode();
    expect(root instanceof ShadowRoot && left.contains(root.host)).toBe(true);
    // Its own history still holds the typing.
    act(() => {
      undo(view);
    });
    expect(view.state.doc.toString()).toBe(before);
    await settle();
  });
});

describe("R-3.6.107: F6 moves between the sidebar and the panes", () => {
  it("goes from the sidebar to each pane and round, Shift+F6 back", async () => {
    await start(L.openBeside(L.initialLayout({ section: "today" }), { section: "inbox" }, true));
    const sidebarTab = screen.getByRole("tab", { name: en["sidebar.tasks"] });
    act(() => {
      sidebarTab.focus();
    });
    await userEvent.keyboard("{F6}");
    expect(screen.getByRole("region", { name: en["pane.left"] })).toHaveFocus();
    await userEvent.keyboard("{F6}");
    expect(screen.getByRole("region", { name: en["pane.right"] })).toHaveFocus();
    await userEvent.keyboard("{F6}");
    expect(sidebarTab).toHaveFocus();
    await userEvent.keyboard("{Shift>}{F6}{/Shift}");
    expect(screen.getByRole("region", { name: en["pane.right"] })).toHaveFocus();
    await settle();
  });

  it("leaves the focus in an open dialog", async () => {
    await start(L.openBeside(L.initialLayout({ section: "today" }), { section: "inbox" }, true));
    await userEvent.keyboard("{Control>}k{/Control}");
    const field = await screen.findByRole("combobox", { name: en["palette.title"] });
    expect(field).toHaveFocus();
    await userEvent.keyboard("{F6}");
    expect(field).toHaveFocus();
    await userEvent.keyboard("{Shift>}{F6}{/Shift}");
    expect(field).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await settle();
  });


});

describe("R-3.6.107: the pointer on tabs and the divider", () => {
  it("moves a tab dragged onto the other pane's strip, and closes one with a middle click", async () => {
    await start(L.openBeside(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }), { section: "upcoming" }, true));
    const leftStrip = screen.getByRole("tablist", { name: en["tabs.labelLeft"] });
    const rightStrip = screen.getByRole("tablist", { name: en["tabs.labelRight"] });
    const carried = new Map<string, string>();
    const data = {
      effectAllowed: "",
      dropEffect: "",
      get types() {
        return [...carried.keys()];
      },
      setData: (type: string, value: string) => carried.set(type, value),
      getData: (type: string) => carried.get(type) ?? "",
    };
    fireEvent.dragStart(within(leftStrip).getByRole("tab", { name: en["nav.inbox"] }), { dataTransfer: data });
    // Dropping it back onto its own strip moves nothing.
    fireEvent.drop(leftStrip, { dataTransfer: data });
    const over = fireEvent.dragOver(rightStrip, { dataTransfer: data });
    expect(over).toBe(false);
    fireEvent.drop(rightStrip, { dataTransfer: data });
    await settle();
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelRight"] }))).toEqual([en["nav.upcoming"], en["nav.inbox"]]);
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelLeft"] }))).toEqual([en["nav.today"]]);
    // A drag that carries no tab is left alone.
    expect(fireEvent.dragOver(rightStrip, { dataTransfer: { types: ["Files"] } })).toBe(true);
    fireEvent(within(screen.getByRole("tablist", { name: en["tabs.labelRight"] })).getByRole("tab", { name: en["nav.upcoming"] }), new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 }));
    await settle();
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelRight"] }))).toEqual([en["nav.inbox"]]);
  });

  it("follows the pointer dragging the divider, within its bounds", async () => {
    // The workspace's box is read once, when the drag starts (R-3.6.107).
    const box = vi.fn(() => new DOMRect(100, 0, 1000, 800));
    const { divider, workspace } = await splitWithBox(box);
    fireEvent.pointerDown(divider, { button: 0, clientX: 600 });
    expect(document.documentElement).toHaveAttribute("data-resizing");
    // Moves are drawn once per frame, the last one of the frame (R-3.6.107).
    fireEvent.pointerMove(window, { clientX: 700 });
    fireEvent.pointerMove(window, { clientX: 400 });
    expect(divider).toHaveAttribute("aria-valuenow", "50");
    await nextFrame();
    expect(divider).toHaveAttribute("aria-valuenow", "30");
    expect(workspace.style.gridTemplateColumns).toBe("minmax(0px, 0.3fr) auto minmax(0px, 0.7fr)");
    fireEvent.pointerMove(window, { clientX: 1090 });
    await nextFrame();
    expect(divider).toHaveAttribute("aria-valuenow", "80");
    expect(box).toHaveBeenCalledTimes(1);
    // A move writes nothing to the device; letting go keeps the share once (R-3.6.107, R-3.6.108).
    expect(stored()?.divider).toBe(0.5);
    // Let go before the frame: the last move still counts.
    fireEvent.pointerMove(window, { clientX: 1000 });
    fireEvent.pointerUp(window);
    expect(document.documentElement).not.toHaveAttribute("data-resizing");
    expect(stored()?.divider).toBe(L.DIVIDER_MAX);
    expect(divider).toHaveAttribute("aria-valuenow", "80");
    fireEvent.pointerMove(window, { clientX: 400 });
    await nextFrame();
    expect(divider).toHaveAttribute("aria-valuenow", "80");
    // Another button than the main one doesn't drag.
    fireEvent.pointerDown(divider, { button: 2, clientX: 600 });
    fireEvent.pointerMove(window, { clientX: 400 });
    await nextFrame();
    expect(divider).toHaveAttribute("aria-valuenow", "80");
    expect(document.documentElement).not.toHaveAttribute("data-resizing");
    // A double click centres it again.
    fireEvent.doubleClick(divider);
    await settle();
    expect(divider).toHaveAttribute("aria-valuenow", "50");
    expect(stored()?.divider).toBe(0.5);
  });

  it("ends a drag when the pointer is lost (cancelled), keeping where it got to", async () => {
    const { divider, workspace } = await splitWithBox(() => new DOMRect(0, 0, 1000, 800));
    const capture = vi.fn();
    divider.setPointerCapture = capture;
    fireEvent.pointerDown(divider, { button: 0, clientX: 500, pointerId: 7 });
    expect(capture).toHaveBeenCalledWith(7);
    fireEvent.pointerMove(window, { clientX: 350 });
    fireEvent(divider, new Event("lostpointercapture"));
    expect(document.documentElement).not.toHaveAttribute("data-resizing");
    await settle();
    expect(stored()?.divider).toBe(0.35);
    // A box with no width (not laid out) starts no drag.
    workspace.getBoundingClientRect = () => new DOMRect(0, 0, 0, 0);
    fireEvent.pointerDown(divider, { button: 0, clientX: 500 });
    expect(document.documentElement).not.toHaveAttribute("data-resizing");
  });
});

describe("R-3.6.55, R-3.6.107: the search shortcut acts on the active pane", () => {
  it("focuses the active pane's field when both panes show the search, and keeps that pane active", async () => {
    await start(null, { hash: "#/search" });
    await userEvent.keyboard("{Control>}\\{/Control}");
    await settle();
    const left = screen.getByRole("region", { name: en["pane.left"] });
    const right = screen.getByRole("region", { name: en["pane.right"] });
    expect(right).toHaveClass("pane--active");
    const fields = [left, right].map((pane) => within(pane).getByRole("searchbox", { name: en["search.field"] }));
    // Each pane's field has an id of its own.
    expect(new Set(fields.map((f) => f.id)).size).toBe(2);
    await userEvent.keyboard("{Control>}{Shift>}f{/Shift}{/Control}");
    await settle();
    expect(fields[1]).toHaveFocus();
    expect(right).toHaveClass("pane--active");
    expect(left).not.toHaveClass("pane--active");
  });
});

describe("R-3.6.108, R-3.6.109: a note tab opens again at its cursor's line", () => {
  const LINE = 6;
  const cursorLine = (view: { state: { doc: { lineAt: (at: number) => { number: number } }; selection: { main: { head: number } } } }) => view.state.doc.lineAt(view.state.selection.main.head).number;

  /** The note opened with its cursor on LINE, then Today's tab shown: the note's editor, as it was then. */
  const noteLeftForToday = async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), note(PROJECT_PATH)));
    const [view] = await noteEditors(1);
    if (view === undefined) throw new Error("an editor");
    await settle();
    act(() => {
      view.dispatch({ selection: { anchor: view.state.doc.line(LINE).from } });
    });
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    await settle();
    return view;
  };

  it("keeps a tab's editor drawn while another is shown, and shows it again as it was (R-3.6.154)", async () => {
    const view = await noteLeftForToday();
    // Kept, hidden: not on screen, not in the accessibility tree, and not the pane's (its heading id is its own).
    const kept = present(document.querySelector<HTMLElement>(".note__editor")?.closest<HTMLElement>("[hidden]") ?? undefined);
    expect(kept).not.toBeVisible();
    expect(screen.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
    expect(document.querySelectorAll(`#${MAIN_HEADING_ID}`)).toHaveLength(1);
    await userEvent.click(within(strip()).getByRole("tab", { name: "Website relaunch" }));
    const [again] = await noteEditors(1);
    // The same editor: no note read again, the cursor, scroll and undo history as they were.
    expect(again).toBe(view);
    expect(cursorLine(view)).toBe(LINE);
    await settle();
  });

  it("remembers a kept tab's line as it is hidden, so a restart opens it there (R-3.6.108)", async () => {
    await noteLeftForToday();
    // Its editor is still drawn, and the layout already has its line.
    expect(document.querySelector(".note__editor")).not.toBeNull();
    expect(stored()?.panes[0]?.tabs.find((tab) => tab.route.section === "notes")?.line).toBe(LINE);
  });

  /** The note shown again after Today and scrolled to 1234 in the shared scroller: that scroller. */
  const noteScrolledAfterToday = async () => {
    await noteLeftForToday();
    await userEvent.click(within(strip()).getByRole("tab", { name: "Website relaunch" }));
    await noteEditors(1);
    await settle();
    const main = present(document.getElementById("main") ?? undefined);
    main.scrollTop = 1234;
    fireEvent.scroll(main);
    return main;
  };

  it("shows a kept tab again at its own scroll, not the one the page shown meanwhile left", async () => {
    const main = await noteScrolledAfterToday();
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    // Today's shorter page scrolls the shared scroller back.
    main.scrollTop = 0;
    fireEvent.scroll(main);
    await settle();
    await userEvent.click(within(strip()).getByRole("tab", { name: "Website relaunch" }));
    expect(main.scrollTop).toBe(1234);
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    expect(main.scrollTop).toBe(0);
    await settle();
  });

  it("shows a kept tab never scrolled again at the top, though the page shown meanwhile left the scroller lower", async () => {
    const main = await noteScrolledAfterToday();
    // Today was never scrolled; nothing scrolls the shared scroller back for it.
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    expect(main.scrollTop).toBe(0);
    await settle();
  });

  it("leaves the shared scroller alone in a split: a kept tab shown again in one pane never moves the other's place", async () => {
    // Today on the left; on the right the note, kept, behind Inbox.
    await start(L.openTab(L.openBeside(L.initialLayout({ section: "today" }), note(PROJECT_PATH), true), { section: "inbox" }));
    const right = screen.getByRole("region", { name: en["pane.right"] });
    // The note shown once, so it is kept, then Inbox again.
    await userEvent.click(within(right).getByRole("tab", { name: "Website relaunch" }));
    await noteEditors(1);
    await userEvent.click(within(right).getByRole("tab", { name: en["nav.inbox"] }));
    await settle();
    expect(document.querySelector(".note__editor")).not.toBeNull();
    const main = present(document.getElementById("main") ?? undefined);
    // The left pane is read further down.
    main.scrollTop = 1234;
    fireEvent.scroll(main);
    await userEvent.click(within(right).getByRole("tab", { name: "Website relaunch" }));
    await settle();
    expect(main.scrollTop).toBe(1234);
  });

  it("keeps the remaining pane's place once a split is joined: its tab comes back there after another is shown", async () => {
    // On the left Inbox shown, then Today, so both are kept; Upcoming on the right.
    await start(L.openBeside(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }), { section: "upcoming" }, true));
    const left = screen.getByRole("region", { name: en["pane.left"] });
    await userEvent.click(within(left).getByRole("tab", { name: en["nav.today"] }));
    await settle();
    // Today read further down while split, then the right pane closed.
    const main = present(document.getElementById("main") ?? undefined);
    main.scrollTop = 2000;
    const right = screen.getByRole("region", { name: en["pane.right"] });
    await userEvent.click(within(right).getByRole("button", { name: en["tabs.close"].replace("{title}", en["nav.upcoming"]) }));
    await settle();
    expect(screen.queryByRole("region", { name: en["pane.right"] })).toBeNull();
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.inbox"] }));
    await settle();
    expect(main.scrollTop).toBe(0);
    fireEvent.scroll(main);
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    expect(main.scrollTop).toBe(2000);
    await settle();
  });

  it("keeps at most KEPT tabs drawn: the one shown longest ago goes (R-3.6.154)", async () => {
    const sections = ["inbox", "upcoming", "views", "projects"] as const;
    let layout = L.initialLayout({ section: "today" });
    for (const section of sections) layout = L.openTab(layout, { section });
    // The note last: the tab shown at the start.
    await start(L.openTab(layout, note(PROJECT_PATH)));
    await noteEditors(1);
    await settle();
    expect(keptTabs.count).toBe(4);
    const names = { inbox: en["nav.inbox"], upcoming: en["nav.upcoming"], views: en["nav.views"], projects: en["nav.projects"] };
    for (const [i, section] of sections.entries()) {
      await userEvent.click(within(strip()).getByRole("tab", { name: names[section] }));
      await settle();
      // Shown with up to three before it: the note is kept until the fourth other tab is shown.
      expect(document.querySelector(".note__editor") === null).toBe(i >= 3);
    }
  });

  it("comes back at the line its cursor was left on after another tab was shown, once its editor went", async () => {
    // A pane that keeps only the shown tab drawn: the note's editor goes when Today is shown (R-3.6.109).
    keptTabs.count = 1;
    onTestFinished(() => {
      keptTabs.count = 4;
    });
    const view = await noteLeftForToday();
    expect(document.querySelector(".note__editor")).toBeNull();
    expect(stored()?.panes[0]?.tabs.find((tab) => tab.route.section === "notes")?.line).toBe(LINE);
    await userEvent.click(within(strip()).getByRole("tab", { name: "Website relaunch" }));
    const [again] = await noteEditors(1);
    if (again === undefined) throw new Error("an editor");
    expect(again).not.toBe(view);
    await waitFor(() => {
      expect(cursorLine(again)).toBe(LINE);
    });
    await settle();
  });

  it("opens a restored note tab at the line kept with the layout", async () => {
    const layout = L.openTab(L.initialLayout({ section: "today" }), note(PROJECT_PATH));
    const tab = L.activeTab(layout);
    await start(L.rememberLine(layout, tab.id, formatHash(tab.route), LINE));
    const [view] = await noteEditors(1);
    if (view === undefined) throw new Error("an editor");
    await waitFor(() => {
      expect(cursorLine(view)).toBe(LINE);
    });
    await settle();
  });
});

/** A note `path` with `text` in `core`'s vault, for a tab to show. */
function withNote(core: ReturnType<typeof createDemoCore>, path: string, text: string): string {
  const at = path as NotePath;
  core.data.notes[at] = { text, parsed: coreParse(at, text), hash: `h-${path}` };
  core.data.noteList = [...core.data.noteList, { vault: VAULT.id, path: at, title: path.replace(/\.md$/, "") }];
  return path;
}

describe("R-3.6.109, R-3.6.154: a kept tab, hidden", () => {
  it("withdraws its note's table commands from the one field", async () => {
    const core = createDemoCore({ conflicts: false });
    const path = withNote(core, "Prices.md", "# Prices\n\n| Item | Cost |\n| ---- | ---- |\n| Tea  | 3    |\n");
    await start(L.openTab(L.initialLayout({ section: "today" }), note(path)), { core });
    const [view] = await noteEditors(1);
    await settle();
    const cell = await waitFor(() => present(view?.dom.querySelector<HTMLElement>('.cm-table [data-row="1"][data-cell="0"]') ?? undefined));
    act(() => {
      fireEvent.mouseDown(cell);
    });
    const tableCommands = () => contextCommands().filter((c) => c.id.startsWith("table-"));
    await waitFor(() => {
      expect(tableCommands()).not.toEqual([]);
    });
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    await settle();
    // Kept, hidden: its editor is there, its table commands are not.
    expect(document.querySelector(".note__editor")).not.toBeNull();
    expect(tableCommands()).toEqual([]);
    await userEvent.click(within(strip()).getByRole("tab", { name: "Prices" }));
    await waitFor(() => {
      expect(tableCommands()).not.toEqual([]);
    });
    await settle();
  });

  it("loads nothing while hidden, and catches up once shown again", async () => {
    const core = createDemoCore({ conflicts: false });
    const path = withNote(core, "Plain.md", "# Plain\n\nWords.\n");
    await start(L.openTab(L.initialLayout({ section: "today" }), note(path)), { core });
    await noteEditors(1);
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    await settle();
    await userEvent.click(within(strip()).getByRole("tab", { name: "Plain" }));
    await settle();
    const asked = vi.spyOn(core, "queryTasks");
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Inbox.md" as NotePath] });
    });
    await settle();
    // Today, kept hidden, asks for nothing.
    expect(document.querySelector(".tasks")).not.toBeNull();
    expect(asked).not.toHaveBeenCalled();
    await userEvent.click(within(strip()).getByRole("tab", { name: en["nav.today"] }));
    await waitFor(() => {
      expect(asked).toHaveBeenCalled();
    });
    await settle();
  });

  it("loads nothing for a kept note's query block while hidden, and catches up once shown again", async () => {
    const core = createDemoCore({ conflicts: false });
    const listed = withNote(core, "Listed.md", "# Listed\n\n```query\nis:open\n```\n");
    const plain = withNote(core, "Plain.md", "# Plain\n\nWords.\n");
    const asked = vi.spyOn(core, "queryTasks");
    await start(L.openTab(L.openTab(L.initialLayout({ section: "today" }), note(plain)), note(listed)), { core });
    await noteEditors(1);
    // The block's list asks for its tasks once drawn.
    await waitFor(() => {
      expect(asked).toHaveBeenCalled();
    });
    await userEvent.click(within(strip()).getByRole("tab", { name: "Plain" }));
    await noteEditors(2);
    await settle();
    asked.mockClear();
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Inbox.md" as NotePath] });
    });
    await settle();
    // The note with the query block, kept hidden, asks for nothing.
    expect(asked).not.toHaveBeenCalled();
    await userEvent.click(within(strip()).getByRole("tab", { name: "Listed" }));
    await waitFor(() => {
      expect(asked).toHaveBeenCalled();
    });
    await settle();
  });
});

describe("R-3.6.107: the one field's \"Move tab to the other pane\"", () => {
  const command = () => screen.queryByRole("option", { name: en["tabs.moveToOther"] });
  async function openField(): Promise<void> {
    await userEvent.keyboard("{Control>}k{/Control}");
    await screen.findByRole("combobox", { name: en["palette.title"] });
    await settle();
  }

  it("moves the active tab into a new pane beside, the other tab staying", async () => {
    await start(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }));
    await openField();
    fireEvent.mouseDown(present(command()));
    await settle();
    const right = screen.getByRole("region", { name: en["pane.right"] });
    expect(right).toHaveClass("pane--active");
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelRight"] }))).toEqual([en["nav.inbox"]]);
    expect(tabNames(screen.getByRole("tablist", { name: en["tabs.labelLeft"] }))).toEqual([en["nav.today"]]);
    // Split, it is offered with one tab per pane too.
    await openField();
    expect(command()).not.toBeNull();
    await userEvent.keyboard("{Escape}");
    await settle();
  });

  it("is not offered with one pane where the window has no room for two", async () => {
    media.width = 1200;
    await start(L.openTab(L.initialLayout({ section: "today" }), { section: "inbox" }));
    await openField();
    expect(screen.getAllByRole("option").length).toBeGreaterThan(0);
    expect(command()).toBeNull();
    await userEvent.keyboard("{Escape}");
    await settle();
  });
});
