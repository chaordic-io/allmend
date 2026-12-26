// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.60 (the sidebar's Projects list, the Projects page's filter and status menu, the notes
// tree's closed project folders, the pickers, closed projects still reachable) and R-3.6.61 (a
// project's menus and their confirmation)
// (docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md). The
// sidebar has no Projects filter, the Notes menu shows or leaves out closed projects' folders, and
// the Projects page's filter is its own, with a status menu on each row
// (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md,
// which replaces the sidebar's menu button of
// docs/decisions/2026-11-28-the-sidebar-s-projects-filter-is-a-menu-button.md).
import { fireEvent, isInaccessible, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { cssMedia, cssRule } from "../../test/css";
import type { NotePath, ProjectSummary, RankedHit } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, project, withClosed } from "../../test/demoData";
import { emptyPreview, okResult, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { folder } from "../../test/fakeFolders";
import { present, ready, renderApp, spokenText } from "../../test/render";
import { settle } from "../../test/settle";
import * as L from "../layout/layout";
import { LAYOUT_KEY } from "../layout/useLayout";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const at = (hash: string) => {
  window.location.hash = hash;
};

async function sidebarProjects(hash = "#/today", prepare: (core: FakeCore) => void = withClosed) {
  at(hash);
  const core = createDemoCore({ conflicts: false });
  prepare(core);
  const view = renderApp({ core });
  const list = await screen.findByRole("list", { name: en["nav.projects"] });
  // The loads the first render started (the main view's tasks, the sidebar's lists) finish
  // inside act before the test goes on: a short test could otherwise end with one in flight,
  // landing outside act (the flaky act warning of "the sidebar row's right-click opens its menu").
  await settle();
  return { ...view, core, list };
}

const sidebar = () => present(document.getElementById("sidebar"));
const filterIn = (root: HTMLElement) => within(root).getByRole("radiogroup", { name: en["projects.filter.label"] });
/** The Projects page's row of the project titled `title`. */
const pageRow = (title: string) => present(within(screen.getByRole("main")).getByRole("link", { name: title }).closest("li"));
/** A row's status menu button on the Projects page, naming the shown status. */
const statusButton = (title: string, status: string) => within(pageRow(title)).getByRole("button", { name: say("project.statusMenu", { title, status }) });
/** The Projects page with the demo's projects and the closed ones, the page's filter at `filter`. */
async function projectsPage(filter: "active" | "done" | "archived" | "all" = "all", prepare: (core: FakeCore) => void = withClosed) {
  if (filter !== "active") window.localStorage.setItem("projectFilter", filter);
  const view = await sidebarProjects("#/projects", prepare);
  await within(screen.getByRole("main")).findByRole("link", { name: "Garden" });
  return view;
}
/** The notes tree's folder names, in order. */
const folderNames = (tree: HTMLElement) =>
  within(tree)
    .queryAllByRole("treeitem")
    .filter((r) => r.hasAttribute("aria-expanded"))
    .map((r) => r.querySelector(".tree__name")?.textContent);
/** The sidebar's notes tree with the closed projects, "projects" open. */
async function notesTree() {
  window.localStorage.setItem("notes-tree-open:v-personal|", JSON.stringify(["projects"]));
  at("#/notes");
  const core = createDemoCore({ conflicts: false });
  withClosed(core);
  const view = renderApp({ core });
  const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
  await within(tree).findByRole("treeitem", { name: /^Kitchen/ });
  return { ...view, core, tree };
}
const optionsButton = () => within(sidebar()).getByRole("button", { name: say("notes.options", { name: en["nav.notes"] }) });
/** The sidebar list's project titles, without each row's count of open tasks (R-3.6.60). */
const titles = (list: HTMLElement) => within(list).getAllByRole("link").map(spokenText);
const lastOps = (core: FakeCore) => core.applied.at(-1)?.ops ?? [];

afterEach(() => {
  window.localStorage.clear();
});

describe("R-3.6.60: the sidebar's Projects list", () => {
  it("R-3.6.60: lists the active and paused projects only, the paused one named so, with no filter, whatever the Projects page's filter remembers", async () => {
    // docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md:
    // the sidebar's filter menu button ("Active ▾") is gone; nothing stored changes the list.
    window.localStorage.setItem("projectFilter", "archived");
    const { list } = await sidebarProjects();
    expect(titles(list)).toEqual(["Website relaunch", "Garden", "Kitchen Paused"]);
    expect(within(sidebar()).queryByRole("radiogroup")).toBeNull();
    expect(within(sidebar()).queryByRole("button", { name: /^Projects shown/ })).toBeNull();
    expect(within(sidebar()).queryByRole("button", { name: en["projects.filter.active"] })).toBeNull();
    expect(document.querySelector(".project-filter-menu")).toBeNull();
  });

  it("R-3.6.60: with every project closed it lists none and says nothing of a filter", async () => {
    // Replaces the sidebar's "No done projects" (a filter choice that left none), which went with
    // the filter (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md).
    at("#/today");
    const core = createDemoCore({ conflicts: false });
    core.data.projects = [project("trip", "Trip", "done", 0), project("birthday", "Birthday", "archived", 3)];
    renderApp({ core });
    expect(await within(sidebar()).findByRole("link", { name: en["nav.projects"] })).toBeInTheDocument();
    await ready();
    expect(within(sidebar()).queryByRole("list", { name: en["nav.projects"] })).toBeNull();
    expect(within(sidebar()).queryByText(en["projects.filterEmptyBody"])).toBeNull();
  });

  it("R-3.6.61: with a pointer a project's row is as high as its name: its \"…\" sits inside the row's end, not beside it at the 44 px touch size", () => {
    // Three projects stood a button's height apart (product owner 2026-12-04: "far too much space
    // between the project names vertically"); bookmarks place their "…" the same way.
    const pointer = cssMedia("(hover: hover)", ".nav__project-menu");
    expect(cssRule(".nav__project", pointer)).toContain("position: relative;");
    expect(cssRule(".nav__project-menu", pointer)).toContain("position: absolute;");
    expect(cssRule(".nav__project .nav__subitem", pointer)).toContain("padding-inline-end: 36px;");
    expect(cssRule(".nav__project-menu .row-menu__button", pointer)).toContain("height: 28px;");
  });
});

describe("R-3.6.60: the Projects page's filter", () => {
  it("R-3.6.60: shows active and paused projects by default; Done, Archived and All bring the others back; the choice is the page's own, kept on the device", async () => {
    const { list } = await sidebarProjects("#/projects");
    const main = screen.getByRole("main");
    await within(main).findByRole("radiogroup", { name: en["projects.filter.label"] });
    expect(within(filterIn(main)).getAllByRole("radio").map((r) => r.closest("label")?.textContent)).toEqual(["Active", "Done", "Archived", "All"]);
    expect(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.active"] })).toBeChecked();
    expect(titles(within(main).getByRole("list"))).toEqual(["Website relaunch", "Garden", "Kitchen"]);
    await userEvent.click(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.archived"] }));
    await waitFor(() => {
      expect(titles(within(main).getByRole("list"))).toEqual(["Birthday"]);
    });
    // The row names the status with its status menu and the open tasks as its detail.
    expect(statusButton("Birthday", "Archived")).toHaveTextContent("Archived");
    expect(pageRow("Birthday").querySelector(".list__detail")?.textContent).toBe("3 open tasks");
    expect(window.localStorage.getItem("projectFilter")).toBe("archived");
    // The sidebar does not follow it.
    expect(titles(list)).toEqual(["Website relaunch", "Garden", "Kitchen Paused"]);
    await userEvent.click(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.done"] }));
    await waitFor(() => {
      expect(titles(within(main).getByRole("list"))).toEqual(["Trip"]);
    });
    await userEvent.click(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.all"] }));
    await waitFor(() => {
      expect(titles(within(main).getByRole("list"))).toEqual(["Website relaunch", "Garden", "Kitchen", "Trip", "Birthday"]);
    });
    expect(titles(list)).toEqual(["Website relaunch", "Garden", "Kitchen Paused"]);
  });

  it("R-3.6.60: says so when the filter shows no project", async () => {
    window.localStorage.setItem("projectFilter", "done");
    at("#/projects");
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    const page = await screen.findByRole("main");
    expect(await within(page).findByText("No done projects")).toBeInTheDocument();
    expect(within(page).getByText(en["projects.filterEmptyBody"])).toBeInTheDocument();
  });
});

describe("R-3.6.60: the Projects page's status menu", () => {
  it("R-3.6.60: each row's button names its status; its menu offers Active, Paused, Done and Archived, its own checked, by keyboard as the app's other menus", async () => {
    await projectsPage();
    expect(statusButton("Website relaunch", "Active")).toHaveTextContent("Active");
    expect(statusButton("Kitchen", "Paused")).toHaveTextContent("Paused");
    expect(statusButton("Trip", "Done")).toHaveTextContent("Done");
    const button = statusButton("Kitchen", "Paused");
    expect(button).toHaveAttribute("aria-haspopup", "menu");
    button.focus();
    await userEvent.keyboard("{Enter}");
    const menu = screen.getByRole("menu", { name: say("project.statusMenu", { title: "Kitchen", status: "Paused" }) });
    const options = within(menu).getAllByRole("menuitemradio");
    expect(options.map((o) => [o.textContent, o.getAttribute("aria-checked")])).toEqual([
      ["Active", "false"],
      ["Paused", "true"],
      ["Done", "false"],
      ["Archived", "false"],
    ]);
    expect(options[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(options[1]).toHaveFocus();
    await userEvent.keyboard("{ArrowUp}{ArrowUp}");
    expect(options[3]).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(button).toHaveFocus();
  });

  it("R-3.6.60: Paused switches directly, with a toast whose Undo takes it back; its own status again changes nothing", async () => {
    const { core } = await projectsPage();
    core.result = () => okResult({ change: "c-9", changes: ["c-9"] });
    await userEvent.click(statusButton("Website relaunch", "Active"));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Active" }));
    expect(core.applied).toEqual([]);
    await userEvent.click(statusButton("Website relaunch", "Active"));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Paused" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Website relaunch", status: "paused", complete_open: false }]);
    expect(await screen.findByText(say("project.paused", { title: "Website relaunch" }))).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-9"]);
    });
  });

  it("R-3.6.60: Active switches a paused project back directly, and reopens a done one", async () => {
    const { core } = await projectsPage();
    await userEvent.click(statusButton("Kitchen", "Paused"));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Active" }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Kitchen", status: "active", complete_open: false }]);
    expect(await screen.findByText(say("project.resumed", { title: "Kitchen" }))).toBeInTheDocument();
    await userEvent.click(statusButton("Trip", "Done"));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Active" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Trip", status: "active", complete_open: false }]);
    expect(await screen.findByText(say("project.reopened", { title: "Trip" }))).toBeInTheDocument();
  });

  it("R-3.6.60, R-3.6.61: Archived goes through the confirmation, naming the open tasks; Keep them open archives, Cancel changes nothing", async () => {
    const { core } = await projectsPage();
    const ask = async () => {
      await userEvent.click(statusButton("Kitchen", "Paused"));
      await userEvent.click(screen.getByRole("menuitemradio", { name: "Archived" }));
      return screen.getByRole("dialog", { name: say("project.confirmArchiveTitle", { title: "Kitchen" }) });
    };
    let dialog = await ask();
    expect(core.applied).toEqual([]);
    expect(within(dialog).getByText("1 open task will be hidden.")).toBeInTheDocument();
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual([en["capture.cancel"], en["project.completeOpen"], en["project.keepOpen"]]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(core.applied).toEqual([]);
    dialog = await ask();
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.keepOpen"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Kitchen", status: "archived", complete_open: false }]);
    expect(await screen.findByText(say("project.archived", { title: "Kitchen" }))).toBeInTheDocument();
  });

  it("R-3.6.60, R-3.6.61: Done goes through the confirmation; Complete them completes the open tasks first", async () => {
    const { core } = await projectsPage();
    await userEvent.click(statusButton("Website relaunch", "Active"));
    await userEvent.click(screen.getByRole("menuitemradio", { name: "Done" }));
    const dialog = screen.getByRole("dialog", { name: say("project.confirmDoneTitle", { title: "Website relaunch" }) });
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.completeOpen"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Website relaunch", status: "done", complete_open: true }]);
    expect(await screen.findByText(say("project.markedDone", { title: "Website relaunch" }))).toBeInTheDocument();
  });

  it("R-3.6.60, R-3.6.61: a project closed only through an outer one shows its shown status, no own-status actions, and names the outer project", async () => {
    const cake: ProjectSummary = { ...project("cake", "Cake", "active", 2), folder: "projects/Birthday/Cake", path: "projects/Birthday/Cake/index.md" as NotePath, index: "projects/Birthday/Cake/index.md" as NotePath };
    const { core } = await projectsPage("all", (c) => {
      withClosed(c);
      c.data.projects = [...c.data.projects, cake];
    });
    await within(screen.getByRole("main")).findByRole("link", { name: "Cake" });
    await userEvent.click(statusButton("Cake", "Archived"));
    const menu = screen.getByRole("menu", { name: say("project.statusMenu", { title: "Cake", status: "Archived" }) });
    const lines = within(menu).getAllByRole("menuitem");
    expect(lines.map((i) => [i.textContent, i.getAttribute("aria-disabled")])).toEqual([["Archived as part of “Birthday”", "true"]]);
    expect(within(menu).queryAllByRole("menuitemradio")).toEqual([]);
    await userEvent.click(present(lines[0]));
    expect(core.applied).toEqual([]);
    expect(screen.queryByRole("dialog")).toBeNull();
    // Birthday, archived by its own status, keeps its choices.
    await userEvent.keyboard("{Escape}");
    await userEvent.click(statusButton("Birthday", "Archived"));
    expect(within(screen.getByRole("menu", { name: say("project.statusMenu", { title: "Birthday", status: "Archived" }) })).getAllByRole("menuitemradio")).toHaveLength(4);
  });

  it("R-3.6.60: the button keeps to its row and cuts a long word with an ellipsis", () => {
    expect(cssRule(".project-status-menu__button")).toContain("max-width: 12rem;");
    const label = cssRule(".project-status-menu__button > span:first-child");
    expect(label).toContain("white-space: nowrap;");
    expect(label).toContain("text-overflow: ellipsis;");
    expect(label).toContain("overflow: hidden;");
  });
});

describe("R-3.6.60: the Notes menu's Show done and archived projects", () => {
  it("R-3.6.60: off by default: the tree leaves out the folders of done and archived projects with everything in them; plain folders and active and paused projects show", async () => {
    // The Projects page's filter does not reach the tree.
    window.localStorage.setItem("projectFilter", "all");
    const { tree } = await notesTree();
    expect(folderNames(tree)).toEqual(["daily", "projects", "Garden", "Kitchen", "Website relaunch", "Work"]);
    expect(within(tree).queryByText("Guests")).toBeNull();
    await userEvent.click(optionsButton());
    const item = screen.getByRole("menuitemcheckbox", { name: en["notes.showClosedProjects"] });
    expect(item).toHaveAttribute("aria-checked", "false");
    await userEvent.keyboard("{Escape}");
    expect(window.localStorage.getItem("notesShowClosedProjects")).toBeNull();
  });

  it("R-3.6.60: on: the folders show, dimmed, labelled Done or Archived, heard with the folder's name; their folder menu keeps the status actions; the choice is remembered", async () => {
    const { tree, unmount } = await notesTree();
    await userEvent.click(optionsButton());
    await userEvent.click(screen.getByRole("menuitemcheckbox", { name: en["notes.showClosedProjects"] }));
    await within(tree).findByRole("treeitem", { name: /^Birthday/ });
    expect(folderNames(tree)).toEqual(["daily", "projects", "Birthday", "Garden", "Kitchen", "Trip", "Website relaunch", "Work"]);
    const birthday = within(tree).getByRole("treeitem", { name: /^Birthday Archived/ });
    const trip = within(tree).getByRole("treeitem", { name: /^Trip Done/ });
    expect(birthday).toHaveClass("tree__row--closed");
    expect(trip).toHaveClass("tree__row--closed");
    expect(within(tree).getByRole("treeitem", { name: /^Garden/ })).not.toHaveClass("tree__row--closed");
    expect(within(tree).getByRole("treeitem", { name: /^projects/ })).not.toHaveClass("tree__row--closed");
    expect(present(birthday.querySelector(".chip")).textContent).toBe("Archived");
    await userEvent.click(within(birthday).getByRole("button", { name: say("notes.actions", { name: "Birthday" }) }));
    const lines = within(screen.getByRole("menu", { name: say("notes.actions", { name: "Birthday" }) })).getAllByRole("menuitem").map((i) => i.textContent);
    expect(lines).toContain(en["project.unarchive"]);
    await userEvent.keyboard("{Escape}");
    expect(window.localStorage.getItem("notesShowClosedProjects")).toBe("true");
    expect(cssRule('.tree__row--closed:not([aria-current="page"])')).toContain("color: var(--muted);");
    // Remembered: the app opened again shows them.
    unmount();
    const again = await notesTree();
    expect(await within(again.tree).findByRole("treeitem", { name: /^Birthday Archived/ })).toBeInTheDocument();
    await userEvent.click(optionsButton());
    const item = screen.getByRole("menuitemcheckbox", { name: en["notes.showClosedProjects"] });
    expect(item).toHaveAttribute("aria-checked", "true");
    await userEvent.click(item);
    await waitFor(() => {
      expect(folderNames(again.tree)).toEqual(["daily", "projects", "Garden", "Kitchen", "Website relaunch", "Work"]);
    });
    expect(window.localStorage.getItem("notesShowClosedProjects")).toBeNull();
  });

  it("R-3.6.60: what is in a closed project's folder is dimmed with it", async () => {
    window.localStorage.setItem("notesShowClosedProjects", "true");
    window.localStorage.setItem("notes-tree-open:v-personal|", JSON.stringify(["projects", "projects/Birthday"]));
    at("#/notes");
    const core = createDemoCore({ conflicts: false });
    withClosed(core);
    renderApp({ core });
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    const guests = await within(tree).findByRole("treeitem", { name: /^Guests/ });
    expect(guests).toHaveClass("tree__row--closed");
    expect(guests.querySelector(".chip")).toBeNull();
  });
});

describe("R-3.6.60: the pickers offer only active and paused projects", () => {
  it("R-3.6.60: triage p and Move to project", async () => {
    const { list } = await sidebarProjects();
    expect(list).toBeInTheDocument();
    const tasks = await screen.findByRole("tree", { name: en["nav.today"] });
    tasks.focus();
    await userEvent.keyboard("p");
    const dialog = screen.getByRole("dialog", { name: en["task.triageTitle"] });
    await within(dialog).findByRole("button", { name: "Kitchen" });
    // The task has a project, so No project comes first (docs/proposals/open-vaults-and-unknown-projects.md §3).
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual([en["task.noProject"], "Website relaunch", "Garden", "Kitchen"]);
  });

  it("R-3.6.60: capture's # suggestions leave closed projects out; a closed one's exact name still resolves, its chip naming its status", async () => {
    const { core } = await sidebarProjects("#/today", (c) => {
      withClosed(c);
      c.preview = (text, ignored) => {
        const at = text.indexOf("#Birthday");
        if (at < 0) return emptyPreview(text, ignored);
        return { ...emptyPreview(text, ignored), chips: [{ span: { start: at, end: at + 9 }, field: "project" }], project: { name: "Birthday", key: "birthday", exists: true } };
      };
    });
    await userEvent.keyboard("q");
    const input = screen.getByRole("combobox", { name: en["capture.label"] });
    await userEvent.type(input, "Cake #");
    const picker = await screen.findByRole("listbox", { name: en["capture.pickProject"] });
    await within(picker).findByRole("button", { name: "Kitchen" });
    expect(within(picker).getAllByRole("button").map((b) => b.textContent)).toEqual(["Website relaunch", "Garden", "Kitchen"]);
    await userEvent.type(input, "Birthday");
    const chips = await screen.findByRole("group", { name: en["capture.chips"] });
    await waitFor(() => {
      expect(within(chips).getByRole("button").textContent).toContain("#Birthday · Archived");
    });
    expect(core.captured).toEqual([]);
  });
});

describe("R-3.6.60: capture's > suggestions", () => {
  it("R-3.6.60: leave a closed project's note out", async () => {
    await sidebarProjects("#/today", (c) => {
      withClosed(c);
      c.data.search = [
        { kind: "notes", vault: VAULT.id, path: "projects/Birthday/index.md" as NotePath, label: "Birthday plans", insert: "Birthday plans" },
        { kind: "notes", vault: VAULT.id, path: "projects/Kitchen/index.md" as NotePath, label: "Kitchen plans", insert: "Kitchen plans" },
      ];
    });
    await userEvent.keyboard("q");
    await userEvent.type(screen.getByRole("combobox", { name: en["capture.label"] }), "Cake >plans");
    const picker = await screen.findByRole("listbox", { name: en["capture.pickTarget"] });
    await within(picker).findByRole("button", { name: "Kitchen plans" });
    expect(within(picker).getAllByRole("button").map((b) => b.textContent)).toEqual(["Kitchen plans"]);
  });
});

describe("R-3.6.60: a closed project stays reachable", () => {
  it("R-3.6.60: a search hit in a done or archived project is labelled so", async () => {
    at("#/search?q=cake");
    const core = createDemoCore({ conflicts: false });
    withClosed(core);
    const hit = (extra: Partial<RankedHit>): RankedHit => ({ kind: "note", vault: VAULT.id, path: "projects/Birthday/Guests.md" as NotePath, line: 1, title: "Guests", snippet: "cake", highlights: [], score: 1, task: null, page: null, more_pages: [], ...extra });
    const row = task("Order the cake", { project: { key: "trip", title: "Trip" }, path: "projects/Trip/index.md" as NotePath });
    core.data.ranked["cake"] = [
      hit({}),
      hit({ kind: "task", path: row.path, title: row.title, task: row }),
      hit({ path: "Landing page.md" as NotePath, title: "Landing page" }),
      // A PDF in the archived project's folder, and one outside any closed project.
      hit({ kind: "file", path: "projects/Birthday/Quote.pdf" as NotePath, title: "Quote.pdf", page: 2 }),
      hit({ kind: "file", path: "Menu.pdf" as NotePath, title: "Menu.pdf", page: 1 }),
    ];
    renderApp({ core });
    const notes = await screen.findByRole("region", { name: en["nav.notes"] });
    await waitFor(() => {
      expect(within(notes).getAllByRole("listitem")[0]?.textContent).toContain("Archived");
    });
    expect(within(notes).getAllByRole("listitem")[1]?.textContent).not.toMatch(/Archived|Done/);
    const tasks = screen.getByRole("tree", { name: en["sidebar.tasks"] });
    expect(present(tasks.querySelector(".search-hit__project")).textContent).toBe("Done");
    const files = screen.getByRole("region", { name: en["search.kind.files"] });
    const [quote, menu] = within(files).getAllByRole("listitem");
    expect(quote?.textContent).toContain("Archived");
    expect(menu?.textContent).not.toMatch(/Archived|Done/);
  });

  it("R-3.6.60: a closed project's page opens from its link, named Archived", async () => {
    at("#/projects/birthday");
    const core = createDemoCore({ conflicts: false });
    withClosed(core);
    renderApp({ core });
    const heading = await screen.findByRole("heading", { level: 1, name: "Birthday" });
    await waitFor(() => {
      expect(present(heading.parentElement).textContent).toContain("Archived");
    });
  });
});

describe("R-3.6.61: a project's menus", () => {
  it("R-3.6.61: offers by status: Mark done and Archive, Reopen and Archive, Unarchive", async () => {
    // The sidebar lists active and paused projects (R-3.6.60); a closed one's menu is on its page.
    const { unmount } = await sidebarProjects();
    const menuOf = async (title: string, root: HTMLElement) => {
      await userEvent.click(within(root).getByRole("button", { name: say("project.menu", { title }) }));
      const menu = screen.getByRole("menu", { name: say("project.menu", { title }) });
      const labels = within(menu).getAllByRole("menuitem").map((i) => i.textContent);
      await userEvent.keyboard("{Escape}");
      return labels;
    };
    expect(await menuOf("Website relaunch", sidebar())).toEqual([en["project.markDone"], en["project.archive"]]);
    expect(await menuOf("Kitchen", sidebar())).toEqual([en["project.markDone"], en["project.archive"]]);
    unmount();
    for (const [key, title, want] of [
      ["trip", "Trip", [en["project.reopen"], en["project.archive"]]],
      ["birthday", "Birthday", [en["project.unarchive"]]],
    ] as const) {
      const view = await sidebarProjects(`#/projects/${key}`);
      await screen.findByRole("heading", { level: 1, name: title });
      expect(await menuOf(title, screen.getByRole("main"))).toEqual(want);
      view.unmount();
    }
  });

  // docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md:
  // the menus follow the shown status; one closed only through an outer project offers nothing
  // and names that project, while the outer one, closed by its own status, keeps its actions.
  it("R-3.6.61: an active project inside an archived one offers no actions in any of its menus and names the outer project", async () => {
    // Its folder shows in the notes tree when the Notes menu shows closed projects (R-3.6.60).
    window.localStorage.setItem("notesShowClosedProjects", "true");
    window.localStorage.setItem("notes-tree-open:v-personal|", JSON.stringify(["projects", "projects/Birthday"]));
    const cake: ProjectSummary = { ...project("cake", "Cake", "active", 2), folder: "projects/Birthday/Cake", path: "projects/Birthday/Cake/index.md" as NotePath, index: "projects/Birthday/Cake/index.md" as NotePath };
    const { core, list } = await sidebarProjects("#/projects/cake", (c) => {
      withClosed(c);
      c.data.projects = [...c.data.projects, cake];
      c.data.folders = [
        ...c.data.folders.filter((f) => f.path !== "projects/Birthday"),
        folder(VAULT.id, "projects/Birthday", [["index", "Birthday"], "Guests"], ["projects/Birthday/Cake"]),
        folder(VAULT.id, "projects/Birthday/Cake", [["index", "Cake"]]),
      ];
    });
    // en-US "project.closedThrough" with status archived.
    const note = "Archived as part of “Birthday”";
    const linesOf = (menu: HTMLElement) => within(menu).getAllByRole("menuitem").map((i) => [i.textContent, i.getAttribute("aria-disabled")]);
    // Closed, it is not in the sidebar's list (R-3.6.60), nor is Birthday.
    expect(titles(list)).toEqual(["Website relaunch", "Garden", "Kitchen Paused"]);
    // The project page's "…": one line that is not chosen.
    const main = screen.getByRole("main");
    await screen.findByRole("heading", { level: 1, name: "Cake" });
    await userEvent.click(within(main).getByRole("button", { name: say("project.menu", { title: "Cake" }) }));
    const pageMenu = screen.getByRole("menu", { name: say("project.menu", { title: "Cake" }) });
    expect(linesOf(pageMenu)).toEqual([[note, "true"]]);
    await userEvent.click(within(pageMenu).getByRole("menuitem", { name: note }));
    expect(core.applied).toEqual([]);
    await userEvent.keyboard("{Escape}");
    // The folder's menu in the notes tree: no status action, the line naming Birthday.
    await userEvent.click(within(sidebar()).getByRole("tab", { name: en["nav.notes"] }));
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    const row = await within(tree).findByRole("treeitem", { name: /^Cake/ });
    await userEvent.click(within(row).getByRole("button", { name: say("notes.actions", { name: "Cake" }) }));
    const treeLines = linesOf(screen.getByRole("menu", { name: say("notes.actions", { name: "Cake" }) }));
    expect(treeLines).toContainEqual([note, "true"]);
    for (const action of [en["project.markDone"], en["project.archive"], en["project.reopen"], en["project.unarchive"]]) {
      expect(treeLines.map(([text]) => text)).not.toContain(action);
    }
  });

  it("R-3.6.61: marking done asks first, names the open tasks to be hidden; Keep them open keeps them, and Undo takes every change back, newest first", async () => {
    const { core } = await sidebarProjects();
    core.result = () => okResult({ change: "c-2", changes: ["c-1", "c-2"] });
    await userEvent.click(screen.getByRole("button", { name: say("project.menu", { title: "Website relaunch" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["project.markDone"] }));
    const dialog = screen.getByRole("dialog", { name: say("project.confirmDoneTitle", { title: "Website relaunch" }) });
    expect(within(dialog).getByText(en["project.confirmDoneBody"])).toBeInTheDocument();
    expect(within(dialog).getByText("2 open tasks will be hidden.")).toBeInTheDocument();
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual([en["capture.cancel"], en["project.completeOpen"], en["project.keepOpen"]]);
    expect(core.applied).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.keepOpen"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Website relaunch", status: "done", complete_open: false }]);
    expect(await screen.findByText(say("project.markedDone", { title: "Website relaunch" }))).toBeInTheDocument();
    // It leaves the sidebar's list, which lists active and paused projects (R-3.6.60).
    await waitFor(() => {
      expect(titles(present(screen.getByRole("list", { name: en["nav.projects"] })))).toEqual(["Garden", "Kitchen Paused"]);
    });
    await userEvent.click(screen.getByRole("button", { name: en["toast.undo"] }));
    await waitFor(() => {
      expect(core.undone).toEqual(["c-2", "c-1"]);
    });
  });

  it("R-3.6.61: Complete them completes the open tasks first; one open task in the singular", async () => {
    const { core } = await sidebarProjects();
    await userEvent.click(screen.getByRole("button", { name: say("project.menu", { title: "Kitchen" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["project.archive"] }));
    const dialog = screen.getByRole("dialog", { name: say("project.confirmArchiveTitle", { title: "Kitchen" }) });
    expect(within(dialog).getByText(en["project.confirmArchiveBody"])).toBeInTheDocument();
    expect(within(dialog).getByText("1 open task will be hidden.")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.completeOpen"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Kitchen", status: "archived", complete_open: true }]);
    expect(await screen.findByText(say("project.archived", { title: "Kitchen" }))).toBeInTheDocument();
  });

  it("R-3.6.61: without open tasks the dialog offers the action itself; Cancel and Escape change nothing", async () => {
    const { core } = await sidebarProjects();
    const ask = async () => {
      await userEvent.click(screen.getByRole("button", { name: say("project.menu", { title: "Garden" }) }));
      await userEvent.click(screen.getByRole("menuitem", { name: en["project.archive"] }));
      return screen.getByRole("dialog", { name: say("project.confirmArchiveTitle", { title: "Garden" }) });
    };
    let dialog = await ask();
    expect(within(dialog).queryByText(/will be hidden/)).toBeNull();
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual([en["capture.cancel"], en["project.doArchive"]]);
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    dialog = await ask();
    await userEvent.click(within(dialog).getByRole("button", { name: en["capture.cancel"] }));
    expect(core.applied).toEqual([]);
    dialog = await ask();
    await userEvent.click(within(dialog).getByRole("button", { name: en["project.doArchive"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Garden", status: "archived", complete_open: false }]);
  });

  it("R-3.6.61: the sidebar row's right-click opens its menu", async () => {
    const { list } = await sidebarProjects();
    const row = present(within(list).getByRole("link", { name: "Garden" }).closest("li"));
    // Its own actions stay; since R-3.6.148 the place's Open items come first.
    expect(fireEvent.contextMenu(row)).toBe(false);
    const items = () => within(screen.getByRole("menu", { name: say("project.menu", { title: "Garden" }) })).getAllByRole("menuitem").map((i) => i.textContent);
    expect(items()).toEqual([en["context.open"], en["tabs.openInNew"], en["tabs.openBeside"], en["project.markDone"], en["project.archive"]]);
    // The "…" button opens its own actions only, as before.
    await userEvent.keyboard("{Escape}");
    await userEvent.click(within(row).getByRole("button", { name: say("project.menu", { title: "Garden" }) }));
    expect(items()).toEqual([en["project.markDone"], en["project.archive"]]);
  });

  it("R-3.6.61: reopening and unarchiving ask nothing", async () => {
    for (const [key, title, action, toast] of [
      ["trip", "Trip", "project.reopen", "project.reopened"],
      ["birthday", "Birthday", "project.unarchive", "project.unarchived"],
    ] as const) {
      const { core, unmount } = await sidebarProjects(`#/projects/${key}`);
      await screen.findByRole("heading", { level: 1, name: title });
      await userEvent.click(within(screen.getByRole("main")).getByRole("button", { name: say("project.menu", { title }) }));
      await userEvent.click(screen.getByRole("menuitem", { name: en[action] }));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: `projects/${title}`, status: "active", complete_open: false }]);
      expect(await screen.findByText(say(toast, { title }))).toBeInTheDocument();
      unmount();
    }
  });

  it("R-3.6.61: the project page's … and its folder's menu in the notes tree offer the same, and the page stays open", async () => {
    at("#/projects/website");
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    await screen.findByRole("heading", { level: 1, name: "Website relaunch" });
    // The folder's menu in the notes tree.
    await userEvent.click(within(sidebar()).getByRole("tab", { name: en["nav.notes"] }));
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    await userEvent.click(within(tree).getByRole("treeitem", { name: "projects" }));
    const row = await within(tree).findByRole("treeitem", { name: /^Website relaunch/ });
    await userEvent.click(within(row).getByRole("button", { name: say("notes.actions", { name: "Website relaunch" }) }));
    const menu = screen.getByRole("menu", { name: say("notes.actions", { name: "Website relaunch" }) });
    const labels = within(menu).getAllByRole("menuitem").map((i) => i.textContent);
    expect(labels).toEqual(expect.arrayContaining([en["project.markDone"], en["project.archive"]]));
    expect(labels.indexOf(en["project.markDone"])).toBe(labels.indexOf(en["notes.openProjectItem"]) + 1);
    await userEvent.keyboard("{Escape}");
    // The page's "…".
    const main = screen.getByRole("main");
    await userEvent.click(within(main).getByRole("button", { name: say("project.menu", { title: "Website relaunch" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["project.archive"] }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: en["project.keepOpen"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Website relaunch", status: "archived", complete_open: false }]);
    // The page stays open, now named Archived; the tree leaves the folder out (R-3.6.60).
    await waitFor(() => {
      expect(present(screen.getByRole("heading", { level: 1, name: "Website relaunch" }).parentElement).textContent).toContain("Archived");
    });
    expect(window.location.hash).toBe("#/projects/website");
    await waitFor(() => {
      expect(within(tree).queryByRole("treeitem", { name: /^Website relaunch/ })).toBeNull();
    });
  });
});

describe("R-3.6.61, R-3.6.154: a project's open tasks after a tick in one of its notes", () => {
  // Regression: the project lists reload for a change of the projects only, and a tick in a
  // project note other than its index.md is not one, so the count they held stayed as it was.
  const plan = "projects/Website relaunch/Plan.md" as NotePath;
  /** Today with two of Website relaunch's open tasks, in its Plan note; the core then counts `after`. */
  const ticking = (core: FakeCore) => {
    core.data.tasks["today"] = [task("Draft the sitemap", { path: plan, line: 3 }), task("Pick a font", { path: plan, line: 4 })];
  };
  const recount = (core: FakeCore, open: number) => {
    // As the core counts them once the tick is written (the fake does not count).
    core.data.projects = core.data.projects.map((p) => (p.key === "website" ? { ...p, open_tasks: open } : p));
  };
  const tick = async (core: FakeCore, title: string, open: number) => {
    recount(core, open);
    await userEvent.click(screen.getByRole("checkbox", { name: `Complete “${title}”` }));
    await waitFor(() => {
      expect(lastOps(core)).toMatchObject([{ kind: "complete", task: { path: plan } }]);
    });
    await settle();
  };

  it("the sidebar's Mark project done names the open tasks there are now, and offers no completing once there are none", async () => {
    const { core } = await sidebarProjects("#/today", ticking);
    await tick(core, "Draft the sitemap", 1);
    await tick(core, "Pick a font", 0);
    await userEvent.click(screen.getByRole("button", { name: say("project.menu", { title: "Website relaunch" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["project.markDone"] }));
    await settle();
    const dialog = screen.getByRole("dialog", { name: say("project.confirmDoneTitle", { title: "Website relaunch" }) });
    expect(within(dialog).queryByText(/will be hidden/)).toBeNull();
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual([en["capture.cancel"], en["project.doMarkDone"]]);
  });

  it("the Projects page beside the list says how many are open now", async () => {
    window.localStorage.setItem(LAYOUT_KEY, L.serializeLayout(L.openBeside(L.initialLayout({ section: "projects" }), { section: "today" }, true)));
    at("");
    const core = createDemoCore({ conflicts: false });
    ticking(core);
    renderApp({ core });
    // The page lists Website relaunch (2) and Garden (none): the count is Website relaunch's. The
    // page's own words, not the sidebar row's description of its count (R-3.6.60).
    const page = () => within(screen.getByRole("main"));
    expect(await page().findByText("2 open tasks")).toBeInTheDocument();
    await screen.findByRole("checkbox", { name: "Complete “Draft the sitemap”" });
    await tick(core, "Draft the sitemap", 1);
    expect(await page().findByText("1 open task")).toBeInTheDocument();
    expect(page().queryByText("2 open tasks")).toBeNull();
  });

  it("R-3.6.60: each sidebar row ends with its open tasks, none at zero, read out as the row's description, and follows a tick", async () => {
    // Product owner 2026-12-04: "an indicator of how many open tasks each project has".
    const { core, list } = await sidebarProjects("#/today", ticking);
    const row = (title: string) => within(list).getByRole("link", { name: title });
    expect(present(row("Website relaunch").querySelector(".nav__count")).textContent).toBe("2");
    expect(row("Website relaunch")).toHaveAccessibleDescription("2 open tasks");
    // Heard once, as the description: the sentence it comes from is not read again after the link.
    const sentence = present(document.getElementById(present(row("Website relaunch").getAttribute("aria-describedby"))));
    expect(isInaccessible(sentence)).toBe(true);
    expect(row("Garden").querySelector(".nav__count")).toBeNull();
    expect(row("Garden")).not.toHaveAttribute("aria-describedby");
    // Regression: the sidebar's list reloaded for a change of the projects only, so its counts
    // stayed as they were after a tick in a project note other than its index.md.
    await tick(core, "Draft the sitemap", 1);
    await waitFor(() => {
      expect(row("Website relaunch")).toHaveAccessibleDescription("1 open task");
    });
    expect(present(row("Website relaunch").querySelector(".nav__count")).textContent).toBe("1");
  });
});
