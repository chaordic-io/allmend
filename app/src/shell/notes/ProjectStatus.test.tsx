// R-3.6.60 (the Projects filter, the notes tree, the pickers, closed projects still reachable) and
// R-3.6.61 (a project's menus and their confirmation)
// (docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md). The
// sidebar's filter is a menu button, the Projects page's a segmented control
// (docs/decisions/2026-11-28-the-sidebar-s-projects-filter-is-a-menu-button.md).
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { cssRule } from "../../test/css";
import type { NotePath, ProjectStatus, ProjectSummary, RankedHit } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { emptyPreview, okResult, task, VAULT, type FakeCore } from "../../test/fakeCore";
import { folder } from "../../test/fakeFolders";
import { present, renderApp } from "../../test/render";

const say = (key: keyof typeof en, values: Record<string, string> = {}) => Object.entries(values).reduce((text, [k, v]) => text.replace(`{${k}}`, v), en[key]);
const at = (hash: string) => {
  window.location.hash = hash;
};

const project = (key: string, title: string, status: ProjectStatus, open = 0): ProjectSummary => ({
  vault: VAULT.id,
  key,
  title,
  path: `projects/${title}/index.md` as NotePath,
  open_tasks: open,
  status,
  folder: `projects/${title}`,
  index: `projects/${title}/index.md` as NotePath,
});

/** The demo vault with a paused, a done and an archived project beside Website relaunch and Garden. */
function withClosed(core: FakeCore): void {
  core.data.projects = [
    ...core.data.projects,
    project("kitchen", "Kitchen", "paused", 1),
    project("trip", "Trip", "done", 0),
    project("birthday", "Birthday", "archived", 3),
  ];
  core.data.folders = [
    ...core.data.folders.filter((f) => f.path !== "projects"),
    folder(VAULT.id, "projects", [], ["projects/Birthday", "projects/Garden", "projects/Kitchen", "projects/Trip", "projects/Website relaunch"]),
    folder(VAULT.id, "projects/Birthday", [["index", "Birthday"], "Guests"]),
    folder(VAULT.id, "projects/Garden", [["index", "Garden"]]),
    folder(VAULT.id, "projects/Kitchen", [["index", "Kitchen"]]),
    folder(VAULT.id, "projects/Trip", [["index", "Trip"]]),
  ];
}

async function sidebarProjects(hash = "#/today", prepare: (core: FakeCore) => void = withClosed) {
  at(hash);
  const core = createDemoCore({ conflicts: false });
  prepare(core);
  const view = renderApp({ core });
  const list = await screen.findByRole("list", { name: en["nav.projects"] });
  return { ...view, core, list };
}

const sidebar = () => present(document.getElementById("sidebar"));
const filterIn = (root: HTMLElement) => within(root).getByRole("radiogroup", { name: en["projects.filter.label"] });
/** The sidebar's Projects filter: a menu button named for the current choice. */
const sidebarFilter = (choice: string) => within(sidebar()).getByRole("button", { name: say("projects.filter.menu", { filter: choice }) });
/** Picks `choice` in the sidebar's filter, now showing `current`. */
async function pickInSidebar(current: string, choice: string) {
  await userEvent.click(sidebarFilter(current));
  await userEvent.click(within(sidebar()).getByRole("menuitemradio", { name: choice }));
}
const titles = (list: HTMLElement) => within(list).getAllByRole("link").map((l) => l.textContent);
const lastOps = (core: FakeCore) => core.applied.at(-1)?.ops ?? [];

afterEach(() => {
  window.localStorage.clear();
});

describe("R-3.6.60: the Projects filter", () => {
  it("R-3.6.60: shows the active and paused projects by default, the paused one named so", async () => {
    const { list } = await sidebarProjects();
    const button = sidebarFilter(en["projects.filter.active"]);
    expect(button).toHaveTextContent(en["projects.filter.active"]);
    await userEvent.click(button);
    const menu = within(sidebar()).getByRole("menu");
    expect(within(menu).getAllByRole("menuitemradio").map((r) => r.textContent)).toEqual(["Active", "Done", "Archived", "All"]);
    expect(within(menu).getByRole("menuitemradio", { name: en["projects.filter.active"] })).toHaveAttribute("aria-checked", "true");
    await userEvent.keyboard("{Escape}");
    expect(titles(list)).toEqual(["Website relaunch", "Garden", "Kitchen Paused"]);
  });

  it("R-3.6.60: Done, Archived and All bring the others back, each named, and the choice is one for the sidebar and the page, kept on the device", async () => {
    const { list } = await sidebarProjects("#/projects");
    await pickInSidebar(en["projects.filter.active"], en["projects.filter.archived"]);
    await waitFor(() => {
      expect(titles(list)).toEqual(["Birthday Archived"]);
    });
    expect(window.localStorage.getItem("projectFilter")).toBe("archived");
    // The Projects page follows the same choice.
    const main = screen.getByRole("main");
    await within(main).findByRole("radiogroup", { name: en["projects.filter.label"] });
    expect(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.archived"] })).toBeChecked();
    expect(within(main).getByRole("link", { name: "Birthday" }).closest("li")?.textContent).toContain("Archived · 3 open tasks");
    await userEvent.click(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.done"] }));
    await waitFor(() => {
      expect(titles(list)).toEqual(["Trip Done"]);
    });
    // The sidebar's button follows the page's choice.
    expect(sidebarFilter(en["projects.filter.done"])).toBeInTheDocument();
    await userEvent.click(within(filterIn(main)).getByRole("radio", { name: en["projects.filter.all"] }));
    await waitFor(() => {
      expect(titles(list)).toEqual(["Website relaunch", "Garden", "Kitchen Paused", "Trip Done", "Birthday Archived"]);
    });
  });

  it("R-3.6.60: says so when the filter shows no project", async () => {
    window.localStorage.setItem("projectFilter", "done");
    at("#/projects");
    const core = createDemoCore({ conflicts: false });
    renderApp({ core });
    // On the page itself (the sidebar says so too).
    const page = await screen.findByRole("main");
    expect(await within(page).findByText("No done projects")).toBeInTheDocument();
    expect(within(page).getByText(en["projects.filterEmptyBody"])).toBeInTheDocument();
  });

  it("R-3.6.60: the sidebar's Projects list says so too when the filter shows no project, and points to the filter", async () => {
    // Regression: the sidebar's list just disappeared under the filter.
    window.localStorage.setItem("projectFilter", "done");
    at("#/today");
    renderApp({ core: createDemoCore({ conflicts: false }) });
    await within(sidebar()).findByRole("button", { name: say("projects.filter.menu", { filter: en["projects.filter.done"] }) });
    expect(await within(sidebar()).findByText("No done projects")).toBeInTheDocument();
    expect(within(sidebar()).getByText(en["projects.filterEmptyBody"])).toBeInTheDocument();
    expect(within(sidebar()).queryByRole("list", { name: en["nav.projects"] })).toBeNull();
  });

  it("R-3.6.60: the sidebar's notes tree hides a project folder the filter leaves out, with everything in it", async () => {
    window.localStorage.setItem("notes-tree-open:v-personal|", JSON.stringify(["projects"]));
    at("#/notes");
    const core = createDemoCore({ conflicts: false });
    withClosed(core);
    renderApp({ core });
    const tree = await screen.findByRole("tree", { name: en["nav.notes"] });
    await within(tree).findByRole("treeitem", { name: "Kitchen" });
    const names = () => within(tree).queryAllByRole("treeitem").map((r) => r.querySelector(".tree__name")?.textContent);
    expect(names()).not.toContain("Birthday");
    expect(names()).not.toContain("Trip");
    expect(names()).toContain("Garden");
    // The filter is in the Tasks tab; its choice reaches the tree.
    window.localStorage.setItem("projectFilter", "all");
    await userEvent.click(within(sidebar()).getByRole("tab", { name: en["sidebar.tasks"] }));
    await pickInSidebar(en["projects.filter.all"], en["projects.filter.all"]);
    await userEvent.click(within(sidebar()).getByRole("tab", { name: en["nav.notes"] }));
    const again = await screen.findByRole("tree", { name: en["nav.notes"] });
    expect(await within(again).findByRole("treeitem", { name: "Birthday" })).toBeInTheDocument();
  });
});

describe("R-3.6.60: the sidebar's Projects filter fits the sidebar in every locale", () => {
  // jsdom lays nothing out, so the fit is pinned two ways: the sidebar holds one button, never the
  // four segments that overflowed it (product owner, test build 1), and the button's CSS can only
  // shrink. Measured in Chromium in all 12 locales at the 220px and 260px sidebars, light and dark
  // (docs/decisions/2026-11-28-the-sidebar-s-projects-filter-is-a-menu-button.md). The layout itself
  // is measured in every locale by src/test/e2e/shell.e2e.ts.

  it("R-3.6.60: the sidebar has the menu button and no radio group; the Projects page keeps its segments", async () => {
    await sidebarProjects("#/projects");
    expect(within(sidebar()).queryByRole("radiogroup")).toBeNull();
    expect(sidebarFilter(en["projects.filter.active"])).toBeInTheDocument();
    // The page loads apart from the sidebar's list: wait for it (it was read before it rendered
    // under the full gate's load, 2026-11-28).
    expect(await within(screen.getByRole("main")).findByRole("radiogroup", { name: en["projects.filter.label"] })).toBeInTheDocument();
  });

  it("R-3.6.60: the button never grows past the sidebar and cuts a long word with an ellipsis", () => {
    expect(cssRule(".project-filter-menu__button")).toContain("max-width: 100%;");
    const label = cssRule(".project-filter-menu__button > span:first-child");
    expect(label).toContain("white-space: nowrap;");
    expect(label).toContain("text-overflow: ellipsis;");
    expect(label).toContain("overflow: hidden;");
    // Its menu opens from the button's start, inside the sidebar, not off its left edge.
    expect(cssRule(".project-filter-menu .row-menu__list")).toContain("inset-inline-start: 0;");
  });
});

describe("R-3.6.60: the pickers offer only active and paused projects", () => {
  it("R-3.6.60: triage p and Move to project", async () => {
    const { list } = await sidebarProjects();
    expect(list).toBeInTheDocument();
    const tasks = await screen.findByRole("listbox", { name: en["nav.today"] });
    tasks.focus();
    await userEvent.keyboard("p");
    const dialog = screen.getByRole("dialog", { name: en["task.triageTitle"] });
    await within(dialog).findByRole("button", { name: "Kitchen" });
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual(["Website relaunch", "Garden", "Kitchen"]);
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
    const hit = (extra: Partial<RankedHit>): RankedHit => ({ kind: "note", vault: VAULT.id, path: "projects/Birthday/Guests.md" as NotePath, line: 1, title: "Guests", snippet: "cake", highlights: [], score: 1, task: null, ...extra });
    const row = task("Order the cake", { project: { key: "trip", title: "Trip" }, path: "projects/Trip/index.md" as NotePath });
    core.data.ranked["cake"] = [hit({}), hit({ kind: "task", path: row.path, title: row.title, task: row }), hit({ path: "Landing page.md" as NotePath, title: "Landing page" })];
    renderApp({ core });
    const notes = await screen.findByRole("region", { name: en["nav.notes"] });
    await waitFor(() => {
      expect(within(notes).getAllByRole("listitem")[0]?.textContent).toContain("Archived");
    });
    expect(within(notes).getAllByRole("listitem")[1]?.textContent).not.toMatch(/Archived|Done/);
    const tasks = screen.getByRole("listbox", { name: en["sidebar.tasks"] });
    expect(present(tasks.querySelector(".search-hit__project")).textContent).toBe("Done");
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
    window.localStorage.setItem("projectFilter", "all");
    await sidebarProjects();
    const menuOf = async (title: string) => {
      await userEvent.click(screen.getByRole("button", { name: say("project.menu", { title }) }));
      const menu = screen.getByRole("menu", { name: say("project.menu", { title }) });
      const labels = within(menu).getAllByRole("menuitem").map((i) => i.textContent);
      await userEvent.keyboard("{Escape}");
      return labels;
    };
    expect(await menuOf("Website relaunch")).toEqual([en["project.markDone"], en["project.archive"]]);
    expect(await menuOf("Kitchen")).toEqual([en["project.markDone"], en["project.archive"]]);
    expect(await menuOf("Trip")).toEqual([en["project.reopen"], en["project.archive"]]);
    expect(await menuOf("Birthday")).toEqual([en["project.unarchive"]]);
  });

  // docs/decisions/2026-11-28-new-vaults-write-their-statuses-in-the-creator-s-language-a-pr.md:
  // the menus follow the shown status; one closed only through an outer project offers nothing
  // and names that project, while the outer one, closed by its own status, keeps its actions.
  it("R-3.6.61: an active project inside an archived one offers no actions in any of its menus and names the outer project", async () => {
    window.localStorage.setItem("projectFilter", "all");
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
    // The sidebar row: labelled Archived, its menu one line that is not chosen.
    expect(within(list).getByRole("link", { name: "Cake Archived" })).toBeInTheDocument();
    await userEvent.click(within(list).getByRole("button", { name: say("project.menu", { title: "Cake" }) }));
    const rowMenu = screen.getByRole("menu", { name: say("project.menu", { title: "Cake" }) });
    expect(linesOf(rowMenu)).toEqual([[note, "true"]]);
    await userEvent.click(within(rowMenu).getByRole("menuitem", { name: note }));
    expect(core.applied).toEqual([]);
    await userEvent.keyboard("{Escape}");
    // Birthday, archived by its own status, keeps its action.
    await userEvent.click(within(list).getByRole("button", { name: say("project.menu", { title: "Birthday" }) }));
    expect(linesOf(screen.getByRole("menu", { name: say("project.menu", { title: "Birthday" }) }))).toEqual([[en["project.unarchive"], null]]);
    await userEvent.keyboard("{Escape}");
    // The project page's "…".
    const main = screen.getByRole("main");
    await screen.findByRole("heading", { level: 1, name: "Cake" });
    await userEvent.click(within(main).getByRole("button", { name: say("project.menu", { title: "Cake" }) }));
    expect(linesOf(screen.getByRole("menu", { name: say("project.menu", { title: "Cake" }) }))).toEqual([[note, "true"]]);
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
    // It leaves the list (the filter shows Active).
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

  it("R-3.6.61: reopening and unarchiving ask nothing; the row's right-click opens its menu", async () => {
    window.localStorage.setItem("projectFilter", "all");
    const { core, list } = await sidebarProjects();
    fireEvent.contextMenu(present(within(list).getByRole("link", { name: "Trip Done" }).closest("li")));
    await userEvent.click(screen.getByRole("menuitem", { name: en["project.reopen"] }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Trip", status: "active", complete_open: false }]);
    expect(await screen.findByText(say("project.reopened", { title: "Trip" }))).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: say("project.menu", { title: "Birthday" }) }));
    await userEvent.click(screen.getByRole("menuitem", { name: en["project.unarchive"] }));
    expect(lastOps(core)).toEqual([{ kind: "set_project_status", folder: "projects/Birthday", status: "active", complete_open: false }]);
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
