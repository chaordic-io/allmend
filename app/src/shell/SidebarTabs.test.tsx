// SPDX-License-Identifier: AGPL-3.0-or-later
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cssRule } from "../test/css";
import en from "../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH, withAgents } from "../test/demoData";
import { present, ready, renderApp, toggleOf } from "../test/render";
import { RECENT_LIMIT, rememberNote } from "./notes/recent";
import { initialTab, SIDEBAR_TAB_KEY, tabOfRoute } from "./sidebarItems";

// R-3.6.1, R-3.6.3, R-3.6.11, R-3.6.41 (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md).

const at = (hash: string) => {
  window.location.hash = hash;
};
const sidebar = () => present(document.getElementById("sidebar"));
const tab = (name: string) => within(sidebar()).getByRole("tab", { name });
const demo = () => createDemoCore({ conflicts: false });

afterEach(() => {
  window.localStorage.clear();
  at("");
});

describe("R-3.6.1: the sidebar's Tasks and Notes tabs", () => {
  it("shows the task places in Tasks and the notes in Notes, switched by a click", async () => {
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    expect(within(sidebar()).getByRole("tablist", { name: en["sidebar.tabs"] })).toBeInTheDocument();
    expect(tab(en["sidebar.tasks"])).toHaveAttribute("aria-selected", "true");
    expect(within(sidebar()).getByRole("tabpanel")).toHaveAttribute("aria-labelledby", tab(en["sidebar.tasks"]).id);
    expect(within(sidebar()).getByRole("link", { name: en["nav.inbox"] })).toBeInTheDocument();
    expect(within(sidebar()).queryByRole("tree")).toBeNull();
    await userEvent.click(tab(en["nav.notes"]));
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    expect(await within(sidebar()).findByRole("tree", { name: en["nav.notes"] })).toBeInTheDocument();
    // No filter field: the tree filters by typing, or from the filter icon beside its heading.
    expect(within(sidebar()).getByRole("button", { name: en["notes.filter"] })).toBeInTheDocument();
    expect(within(sidebar()).queryByRole("searchbox")).toBeNull();
    expect(within(sidebar()).queryByRole("link", { name: en["nav.inbox"] })).toBeNull();
    // Changes and Settings stay below both tabs.
    expect(within(sidebar()).getByRole("link", { name: en["nav.changes"] })).toBeInTheDocument();
    expect(within(sidebar()).getByRole("link", { name: en["settings.title"] })).toBeInTheDocument();
  });

  it("moves between the tabs with the arrow keys, Home and End", async () => {
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    act(() => {
      tab(en["sidebar.tasks"]).focus();
    });
    await userEvent.keyboard("{ArrowRight}");
    expect(tab(en["nav.notes"])).toHaveFocus();
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    expect(tab(en["nav.notes"])).toHaveAttribute("tabindex", "0");
    expect(tab(en["sidebar.tasks"])).toHaveAttribute("tabindex", "-1");
    await userEvent.keyboard("{Home}");
    expect(tab(en["sidebar.tasks"])).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{End}");
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowLeft}");
    expect(tab(en["sidebar.tasks"])).toHaveAttribute("aria-selected", "true");
  });

  it("R-3.6.3: switches with Mod+1 and Mod+2, also from a field, and names them on the tabs", async () => {
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    expect(tab(en["sidebar.tasks"])).toHaveAttribute("aria-keyshortcuts", "Control+1");
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-keyshortcuts", "Control+2");
    await userEvent.keyboard("{Control>}2{/Control}");
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    await within(sidebar()).findByRole("treeitem", { name: "Inbox" });
    // In a field, too: a chord with the modifier is the app's (the tree's filter field here).
    await userEvent.click(within(sidebar()).getByRole("button", { name: en["notes.filter"] }));
    expect(within(sidebar()).getByRole("searchbox", { name: en["notes.filter"] })).toHaveFocus();
    await userEvent.keyboard("{Control>}1{/Control}");
    expect(tab(en["sidebar.tasks"])).toHaveAttribute("aria-selected", "true");
    // A layout whose 2 key needs Shift for the digit (French AZERTY: `é`) matches by physical key.
    fireEvent.keyDown(window, { key: "é", code: "Digit2", ctrlKey: true });
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    await within(sidebar()).findByRole("treeitem", { name: "Inbox" });
  });

  it("R-3.6.3: the palette lists both tabs with their shortcuts", async () => {
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    await userEvent.keyboard("{Control>}k{/Control}");
    const notes = screen.getByRole("option", { name: en["command.showNotes"] });
    expect(notes).toHaveTextContent("Ctrl+2");
    expect(screen.getByRole("option", { name: en["command.showTasks"] })).toHaveTextContent("Ctrl+1");
    fireEvent.mouseDown(notes);
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    await within(sidebar()).findByRole("treeitem", { name: "Inbox" });
  });

  it("remembers the last tab on this device and opens on it", async () => {
    const { unmount } = renderApp({ core: demo() });
    await ready();
    await userEvent.click(tab(en["nav.notes"]));
    expect(window.localStorage.getItem(SIDEBAR_TAB_KEY)).toBe("notes");
    unmount();
    at("");
    renderApp({ core: demo() });
    await ready();
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
  });

  it("shows Notes when a note is opened, and Tasks when a task place is", async () => {
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    act(() => {
      at("#/notes/Inbox.md");
    });
    await waitFor(() => {
      expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    });
    // Settings and Changes keep the tab shown.
    act(() => {
      at("#/settings");
    });
    await screen.findByRole("heading", { level: 1, name: en["settings.title"] });
    expect(tab(en["nav.notes"])).toHaveAttribute("aria-selected", "true");
    act(() => {
      at("#/upcoming");
    });
    await waitFor(() => {
      expect(tab(en["sidebar.tasks"])).toHaveAttribute("aria-selected", "true");
    });
  });

  it("picks the tab from the address it opens at, before the remembered one", () => {
    window.localStorage.setItem(SIDEBAR_TAB_KEY, "notes");
    expect(initialTab("")).toBe("notes");
    expect(initialTab("#/today")).toBe("tasks");
    expect(initialTab("#/settings")).toBe("notes");
    window.localStorage.setItem(SIDEBAR_TAB_KEY, "elsewhere");
    expect(initialTab("#/nowhere")).toBe("tasks");
    expect(initialTab("#/notes/Inbox.md")).toBe("notes");
    expect(tabOfRoute({ section: "projects", key: "website" })).toBe("tasks");
    expect(tabOfRoute({ section: "views" })).toBe("tasks");
    expect(tabOfRoute({ section: "changes" })).toBeNull();
    expect(tabOfRoute({ section: "conflicts" })).toBeNull();
  });
});

/** The Notes tab with the projects folder open; its Website relaunch row. */
async function openProjectsFolder() {
  at("#/notes");
  renderApp({ core: demo() });
  await ready();
  const tree = await within(sidebar()).findByRole("tree", { name: en["nav.notes"] });
  await userEvent.click(within(tree).getByRole("treeitem", { name: "projects" }));
  const website = await within(tree).findByRole("treeitem", { name: /^Website relaunch/ });
  return { tree, website };
}

describe("R-3.6.1: the Notes tab", () => {
  it("lists the notes opened lately, newest first, the open one marked, and filters them with the tree", async () => {
    rememberNote("v-personal", "Landing page.md");
    at(`#/notes/${encodeURI(PROJECT_PATH)}`);
    renderApp({ core: demo() });
    await ready();
    const recent = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    await waitFor(() => {
      expect(within(recent).getAllByRole("link").map((l) => l.textContent)).toEqual(["Website relaunch", "Landing page"]);
    });
    expect(within(recent).getByRole("link", { name: "Website relaunch" })).toHaveAttribute("aria-current", "page");
    // Typing in the tree filters it and "Recent" alike (R-3.6.41).
    const tree = within(sidebar()).getByRole("tree", { name: en["nav.notes"] });
    act(() => {
      within(tree).getAllByRole("treeitem")[0]?.focus();
    });
    await userEvent.keyboard("land");
    expect(within(sidebar()).getByRole("searchbox", { name: en["notes.filter"] })).toHaveValue("land");
    expect(within(recent).getAllByRole("link").map((l) => l.textContent)).toEqual(["Landing page"]);
    expect(within(tree).queryByRole("treeitem", { name: "Inbox" })).toBeNull();
    expect(within(tree).getByRole("treeitem", { name: /^Landing page/ })).toBeInTheDocument();
  });

  it("keeps the newest few, once each, and leaves out notes that are gone", async () => {
    rememberNote("v-personal", "Gone.md");
    for (let i = 0; i < RECENT_LIMIT + 2; i += 1) rememberNote("v-personal", `n${String(i)}.md`);
    rememberNote("v-personal", "Landing page.md");
    rememberNote("v-personal", "Landing page.md");
    const stored = JSON.parse(window.localStorage.getItem("recent-notes") ?? "[]") as { path: string }[];
    expect(stored.map((n) => n.path)).toEqual(["Landing page.md", "n6.md", "n5.md", "n4.md", "n3.md"]);
    at("#/notes");
    renderApp({ core: demo() });
    await ready();
    const recent = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    // Only the landing page still exists in the vault.
    expect(within(recent).getAllByRole("link").map((l) => l.textContent)).toEqual(["Landing page"]);
  });

  it("has the same + beside its heading as Projects, offering a new note or folder", async () => {
    at("#/notes");
    const { core } = renderApp({ core: demo() });
    await ready();
    const add = within(sidebar()).getByRole("button", { name: en["notes.new"] });
    expect(add).toHaveClass("add-button");
    expect(add).toHaveAttribute("title", en["notes.new"]);
    expect(add.closest(".section-head")?.querySelector("h2")?.textContent).toBe(en["nav.notes"]);
    await userEvent.click(add);
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.newNote"] }));
    await userEvent.type(screen.getByRole("textbox", { name: en["notes.name"] }), "Ideas{Enter}");
    expect(core.applied.at(-1)?.ops).toEqual([{ kind: "create_note", folder: "", name: "Ideas" }]);
    await userEvent.click(tab(en["sidebar.tasks"]));
    const projects = within(sidebar()).getByRole("button", { name: en["project.new"] });
    expect(projects).toHaveClass("add-button");
    expect(projects.closest(".nav__row")?.textContent).toContain(en["nav.projects"]);
  });

  it("R-3.6.41: shows the projects folder with a mark on each project folder that opens its page", async () => {
    const { tree, website } = await openProjectsFolder();
    const mark = within(website).getByRole("button", { name: "Open project “Website relaunch”" });
    // Its chevron shows its notes like any folder's; a click on the row opens its index.md
    // (docs/spec/06-ux.md "Notes tree", assumed 2026-11-27; it used to expand the folder).
    await userEvent.click(toggleOf(website));
    expect(within(tree).getByRole("treeitem", { name: /^Design notes/ })).toBeInTheDocument();
    await userEvent.click(website);
    expect(window.location.hash).toBe(`#/notes/${encodeURI(PROJECT_PATH)}`);
    await userEvent.click(mark);
    expect(window.location.hash).toBe("#/projects/website");
  });

  it("R-3.6.41: a project folder's menu opens its project", async () => {
    const { tree, website } = await openProjectsFolder();
    fireEvent.contextMenu(website);
    await userEvent.click(screen.getByRole("menuitem", { name: en["notes.openProjectItem"] }));
    expect(window.location.hash).toBe("#/projects/website");
    // A plain folder's menu has no such item.
    fireEvent.contextMenu(within(tree).getByRole("treeitem", { name: "daily" }));
    expect(screen.queryByRole("menuitem", { name: en["notes.openProjectItem"] })).toBeNull();
  });

  it("reads only the recent notes for their titles, never every note in the vault", async () => {
    // Regression: every change fetched the whole list of notes (10,000 in a large vault,
    // R-3.2.28) to show at most five titles.
    rememberNote("v-personal", "Landing page.md");
    at("#/notes");
    const core = demo();
    const listNotes = vi.spyOn(core, "listNotes");
    const readNote = vi.spyOn(core, "readNote");
    renderApp({ core });
    await ready();
    const recent = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    expect(within(recent).getByRole("link", { name: "Landing page" })).toBeInTheDocument();
    expect(listNotes).not.toHaveBeenCalled();
    expect(readNote.mock.calls.map((c) => c[1])).toContain("Landing page.md");
  });

  it("links a recent note to its address", async () => {
    rememberNote("v-personal", "daily/2026-11-25.md");
    at("#/notes");
    renderApp({ core: demo() });
    await ready();
    const recent = await within(sidebar()).findByRole("list", { name: en["notes.recent"] });
    expect(within(recent).getByRole("link", { name: "Daily 25 Nov" })).toHaveAttribute("href", "#/notes/daily/2026-11-25.md");
  });
});

describe("R-3.6.1: the tabs fit the narrowest sidebar in every locale", () => {
  // jsdom lays nothing out: these pin the CSS; src/test/e2e/shell.e2e.ts measures the fit in a browser.

  it("never breaks a tab's word, and keeps each tab's name as its word alone", async () => {
    // fi "Muistiinpanot" broke into "Muistiinp/anot" when the two tabs were forced to equal halves
    // (product owner's test build 1, 2026-11-28); each tab now takes its word's width on one line.
    const tabRule = cssRule(".sidebar__tab");
    expect(tabRule).toContain("white-space: nowrap;");
    expect(tabRule).toContain("flex: 1 1 auto;");
    expect(cssRule(".sidebar__tab > span:first-child")).toContain("text-overflow: ellipsis;");
    // The bold copy that reserves the chosen tab's width is hidden from screen readers.
    expect(cssRule(".sidebar__tab-reserve")).toContain("visibility: hidden;");
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    const notes = tab(en["nav.notes"]);
    expect(notes.querySelector(".sidebar__tab-reserve")).toHaveAttribute("aria-hidden", "true");
  });
});

describe("R-3.6.82: the Agents place", () => {
  it("is in the Tasks tab, counts the decisions waiting on you, and opens the Agents page", async () => {
    at("#/today");
    const core = demo();
    withAgents(core);
    renderApp({ core });
    await ready();
    const link = await within(sidebar()).findByRole("link", { name: /^Agents/ });
    expect(within(link).getByLabelText("1 decision is waiting on you")).toHaveTextContent("1");
    // Its icon is the agent mark drawn on rows and cards (R-3.6.68).
    expect(link.querySelector("svg.nav__icon rect")).not.toBeNull();
    await userEvent.click(link);
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.agents"] })).toBeInTheDocument();
    expect(await screen.findByRole("article", { name: "Claude (agent)" })).toBeInTheDocument();
    expect(link).toHaveAttribute("aria-current", "page");
    expect(tabOfRoute({ section: "agents" })).toBe("tasks");
  });

  it("shows no badge while nothing waits on you", async () => {
    at("#/today");
    renderApp({ core: demo() });
    await ready();
    const link = within(sidebar()).getByRole("link", { name: en["nav.agents"] });
    expect(link.querySelector(".badge")).toBeNull();
  });
});
