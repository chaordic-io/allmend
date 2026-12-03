// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.127 to R-3.6.130: the Insights page: its place in the sidebar, its tabs, the global graph
// (clusters expanded, its text alternative, the keyboard), note health paged, task stats and the
// people-and-agents table with names from the people list.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { GraphNode, HealthItem, HealthRequest, NotePath, Person, Stats, Subgraph, VaultId } from "../../core/types";
import { DATE_FORMAT_STORAGE_KEY } from "../../i18n/dateFormat";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore } from "../../test/demoData";
import { VAULT, type FakeCore, vaultSummary } from "../../test/fakeCore";
import { present, renderApp } from "../../test/render";
import { beginResize, endResize } from "../layout/resizing";
import { nodeAt } from "./GraphCanvas";
import { LIST_PAGE, OVERVIEW_MAX_NODES } from "./InsightsPage";
import { startLayout } from "./layoutClient";
import type * as LayoutClient from "./layoutClient";
import { graphNode } from "../../test/graphs";

// The real layout, counted: a focus move or a zoom never lays the graph out again.
vi.mock("./layoutClient", async (importOriginal) => {
  const real = await importOriginal<typeof LayoutClient>();
  return { ...real, startLayout: vi.fn(real.startLayout) };
});

const node = (path: string, extra: Partial<GraphNode> = {}): GraphNode => graphNode(path, extra);

/** The whole vault, clustered: two folders and a note at the top. */
const TOP: Subgraph = {
  nodes: [node("projects", { kind: "cluster", notes: 2400, backlinks: 30 }), node("journal", { kind: "cluster", notes: 300 }), node("Home.md", { backlinks: 4 })],
  edges: [
    { from: 2, to: 0, kind: "link", count: 12 },
    { from: 1, to: 0, kind: "link", count: 3 },
  ],
  truncated: false,
  clustered: true,
  matched: 2701,
};

/** The projects folder, its notes. */
const PROJECTS: Subgraph = {
  nodes: [node("projects/Web.md", { backlinks: 2 }), node("projects/App.md")],
  edges: [{ from: 1, to: 0, kind: "link", count: 1 }],
  truncated: false,
  clustered: false,
  matched: 2,
};

/** A 2D context that draws nothing (the test DOM has none) and remembers the labels it wrote and the fonts it set (12px over the view's scale). */
function fakeContext(): { context: CanvasRenderingContext2D; labels: string[]; fonts: string[] } {
  const labels: string[] = [];
  const fonts: string[] = [];
  const context = new Proxy(
    {},
    {
      get: (_, prop) => (prop === "fillText" ? (text: string) => labels.push(text) : () => undefined),
      set: (_, prop, value) => {
        if (prop === "font") fonts.push(String(value));
        return true;
      },
    },
  ) as CanvasRenderingContext2D;
  return { context, labels, fonts };
}

let drawn: ReturnType<typeof fakeContext>;

beforeEach(() => {
  drawn = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => drawn.context);
});

afterEach(() => {
  vi.restoreAllMocks();
});

function open(tab: string, setup: (core: FakeCore) => void = () => undefined) {
  window.location.hash = tab === "" ? "#/insights" : `#/insights?tab=${tab}`;
  const core = createDemoCore({ conflicts: false });
  core.data.graphs[`${VAULT.id}|`] = TOP;
  core.data.graphs[`${VAULT.id}|projects`] = PROJECTS;
  setup(core);
  renderApp({ core });
  return core;
}

/** The graph tab with the keyboard on its first node, the graph requests watched. */
async function onFirstNode() {
  const core = open("graph");
  const asked = vi.spyOn(core, "graph");
  const canvas = await screen.findByRole("img", { name: /Link graph/ });
  act(() => {
    canvas.focus();
  });
  fireEvent.keyDown(canvas, { key: "Home" });
  return { core, asked, canvas };
}

describe("R-3.6.127: the Insights page and its global graph", () => {
  it("is reached from the sidebar, below Changes, and opens on the graph", async () => {
    window.location.hash = "#/today";
    renderApp({ core: createDemoCore({ conflicts: false }) });
    const link = await screen.findByRole("link", { name: en["nav.insights"] });
    expect(link).toHaveAttribute("href", "#/insights");
    await userEvent.click(link);
    expect(await screen.findByRole("heading", { level: 1, name: en["nav.insights"] })).toBeInTheDocument();
    const tabs = screen.getByRole("navigation", { name: en["insights.tabs"] });
    expect(within(tabs).getAllByRole("link").map((a) => a.textContent)).toEqual([en["insights.graph"], en["insights.notes"], en["insights.tasks"], en["insights.people"]]);
    expect(within(tabs).getByRole("link", { name: en["insights.graph"] })).toHaveAttribute("aria-current", "page");
  });

  it("draws the overview clustered by folder, says so, and lists it as text", async () => {
    const core = open("graph");
    const asked = vi.spyOn(core, "graph");
    const canvas = await screen.findByRole("img", { name: /^Link graph\. 2,701 notes; 2 folders drawn as one node each\.$/ });
    expect(canvas).toHaveAttribute("tabindex", "0");
    expect(screen.getByText(/Folders hold their notes when there are more than 2,000/)).toBeInTheDocument();
    await waitFor(() => {
      expect(drawn.labels).toEqual(expect.arrayContaining(["projects", "journal", "Home"]));
    });
    await userEvent.click(screen.getByText(en["graph.asList"]));
    const projects = screen.getByRole("button", { name: "Folder projects, 2,400 notes" });
    expect(screen.getByRole("link", { name: "Home" })).toHaveAttribute("href", "#/notes/Home.md");
    // Opening a cluster asks for its folder, as the same request (R-3.2.37).
    await userEvent.click(projects);
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { filter: { folder: "projects", tag: null }, max_nodes: OVERVIEW_MAX_NODES });
    expect(await screen.findByRole("img", { name: /^Link graph\. 2 notes\.$/ })).toBeInTheDocument();
    const crumbs = screen.getByRole("navigation", { name: en["graph.folders"] });
    expect(within(crumbs).getByText("projects")).toHaveAttribute("aria-current", "location");
    await userEvent.click(within(crumbs).getByRole("button", { name: en["graph.allNotes"] }));
    expect(await screen.findByRole("img", { name: /2,701 notes/ })).toBeInTheDocument();
  });

  it("filters by tag", async () => {
    const core = open("graph");
    const asked = vi.spyOn(core, "graph");
    await screen.findByRole("img", { name: /Link graph/ });
    await userEvent.type(screen.getByRole("searchbox", { name: en["graph.tag"] }), "#research");
    await userEvent.click(screen.getByRole("button", { name: en["graph.apply"] }));
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { filter: { folder: null, tag: "research" }, max_nodes: OVERVIEW_MAX_NODES });
    expect(await screen.findByText(en["graph.overviewEmpty"])).toBeInTheDocument();
  });

  it("moves between nodes with the arrows, announcing each, and Enter opens a folder or a note", async () => {
    const { asked, canvas } = await onFirstNode();
    expect(screen.getByText("Folder projects, 2,400 notes", { selector: "p" })).toHaveAttribute("aria-live", "polite");
    fireEvent.keyDown(canvas, { key: "End" });
    expect(screen.getByText("Home, 4 links in", { selector: "p" })).toBeInTheDocument();
    fireEvent.keyDown(canvas, { key: "+" });
    fireEvent.keyDown(canvas, { key: "-" });
    fireEvent.keyDown(canvas, { key: "Enter" });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Home.md");
    });
    expect(asked).not.toHaveBeenCalledWith(VAULT.id, expect.objectContaining({ filter: expect.objectContaining({ folder: "projects" }) as unknown }));
  });

  it("zooms with its buttons and fits back to the view", async () => {
    open("graph");
    await screen.findByRole("img", { name: /Link graph/ });
    const tools = screen.getByRole("group", { name: en["graph.zoom"] });
    for (const name of [en["graph.zoomIn"], en["graph.zoomOut"], en["graph.fit"]]) await userEvent.click(within(tools).getByRole("button", { name }));
    expect(screen.getByRole("img", { name: /Link graph/ })).toBeInTheDocument();
  });

  it("lights the node pointed at, opens it on a click, and pans on a drag instead", async () => {
    // One note: the view fits it to the middle of the drawing (800 × 480 in the test DOM).
    open("graph", (core) => {
      core.data.graphs[`${VAULT.id}|`] = { nodes: [node("Home.md", { backlinks: 4 })], edges: [], truncated: false, clustered: false, matched: 1 };
    });
    const canvas = await screen.findByRole("img", { name: /^Link graph\. 1 note\.$/ });
    await waitFor(() => {
      expect(drawn.labels).toContain("Home");
    });
    // A drag moves the view and opens nothing.
    fireEvent.pointerDown(canvas, { clientX: 400, clientY: 240 });
    fireEvent.pointerMove(canvas, { clientX: 420, clientY: 250 });
    fireEvent.pointerUp(canvas, { clientX: 420, clientY: 250 });
    expect(window.location.hash).toBe("#/insights?tab=graph");
    await userEvent.click(screen.getByRole("button", { name: en["graph.fit"] }));
    await waitFor(() => {
      fireEvent.pointerMove(canvas, { clientX: 400, clientY: 240 });
      expect(canvas).toHaveClass("graph-canvas--pointing");
    });
    fireEvent.wheel(canvas, { deltaY: -100, clientX: 400, clientY: 240 });
    fireEvent.wheel(canvas, { deltaY: 100, clientX: 400, clientY: 240 });
    fireEvent.pointerDown(canvas, { clientX: 400, clientY: 240 });
    fireEvent.pointerUp(canvas, { clientX: 400, clientY: 240 });
    await waitFor(() => {
      expect(window.location.hash).toBe("#/notes/Home.md");
    });
  });

  it("stops lighting when the pointer leaves", async () => {
    open("graph", (core) => {
      core.data.graphs[`${VAULT.id}|`] = { nodes: [node("Home.md")], edges: [], truncated: false, clustered: false, matched: 1 };
    });
    const canvas = await screen.findByRole("img", { name: /Link graph/ });
    await waitFor(() => {
      expect(drawn.labels).toContain("Home");
    });
    await waitFor(() => {
      fireEvent.pointerMove(canvas, { clientX: 400, clientY: 240 });
      expect(canvas).toHaveClass("graph-canvas--pointing");
    });
    fireEvent.pointerLeave(canvas);
    fireEvent.pointerMove(canvas, { clientX: 10, clientY: 10 });
    expect(canvas).not.toHaveClass("graph-canvas--pointing");
  });

  it("keeps the zoom and the layout when the arrows move between nodes", async () => {
    open("graph");
    const canvas = await screen.findByRole("img", { name: /Link graph/ });
    await waitFor(() => {
      expect(drawn.labels).toContain("Home");
    });
    const layouts = vi.mocked(startLayout).mock.calls.length;
    const fit = drawn.fonts.at(-1);
    act(() => {
      canvas.focus();
    });
    fireEvent.keyDown(canvas, { key: "+" });
    fireEvent.keyDown(canvas, { key: "+" });
    await waitFor(() => {
      expect(drawn.fonts.at(-1)).not.toBe(fit);
    });
    const zoomed = drawn.fonts.at(-1);
    const drawsBefore = drawn.fonts.length;
    fireEvent.keyDown(canvas, { key: "Home" });
    fireEvent.keyDown(canvas, { key: "ArrowRight" });
    fireEvent.keyDown(canvas, { key: "End" });
    fireEvent.blur(canvas);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(vi.mocked(startLayout).mock.calls.length).toBe(layouts);
    // Drawn again for the focus ring, at the zoom the person chose.
    expect(drawn.fonts.length).toBeGreaterThan(drawsBefore);
    expect(drawn.fonts.slice(drawsBefore).every((font) => font === zoomed)).toBe(true);
  });

  it("draws again at a new width once, when a resize handle's drag ends, not on every frame of it (R-3.6.107)", async () => {
    // A ResizeObserver the test reports through: jsdom has none.
    const observers: { callback: ResizeObserverCallback; observed: Set<Element> }[] = [];
    let widthNow = 800;
    class FakeResizeObserver {
      readonly observed = new Set<Element>();
      readonly callback: ResizeObserverCallback;
      constructor(callback: ResizeObserverCallback) {
        this.callback = callback;
        observers.push(this);
      }
      observe(el: Element) {
        this.observed.add(el);
        // As a browser does, a new observation reports the size it starts with.
        this.callback([{ target: el, contentRect: { width: widthNow } } as unknown as ResizeObserverEntry], {} as ResizeObserver);
      }
      unobserve(el: Element) {
        this.observed.delete(el);
      }
      disconnect() {
        this.observed.clear();
      }
    }
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    try {
      open("graph");
      const canvas = await screen.findByRole("img", { name: /Link graph/ });
      const observer = present(observers.find((o) => o.observed.has(present(canvas.parentElement))));
      const report = (width: number) => {
        widthNow = width;
        act(() => {
          observer.callback([{ target: present(canvas.parentElement), contentRect: { width } } as unknown as ResizeObserverEntry], {} as ResizeObserver);
        });
      };
      expect(canvas).toHaveAttribute("width", "800");
      beginResize();
      for (const width of [780, 700, 640, 600]) report(width);
      // Not drawn at a new width during the drag.
      expect(canvas).toHaveAttribute("width", "800");
      act(() => {
        endResize();
      });
      expect(canvas).toHaveAttribute("width", "600");
      // Outside a drag it follows at once.
      report(620);
      expect(canvas).toHaveAttribute("width", "620");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("keeps the keyboard on its node when a new answer reorders the nodes", async () => {
    const { core, asked, canvas } = await onFirstNode();
    expect(screen.getByText("Folder projects, 2,400 notes", { selector: "p" })).toBeInTheDocument();
    // A save elsewhere: the same notes, in another order.
    core.data.graphs[`${VAULT.id}|`] = { ...TOP, nodes: [TOP.nodes[2], TOP.nodes[1], TOP.nodes[0]].filter((n) => n !== undefined), edges: [{ from: 0, to: 2, kind: "link", count: 12 }] };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Other.md" as NotePath] });
    });
    await waitFor(() => {
      expect(asked).toHaveBeenCalled();
    });
    await waitFor(() => {
      expect(screen.getByText("Folder projects, 2,400 notes", { selector: "p" })).toBeInTheDocument();
    });
    fireEvent.keyDown(canvas, { key: "Enter" });
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { filter: { folder: "projects", tag: null }, max_nodes: OVERVIEW_MAX_NODES });
    expect(await screen.findByRole("img", { name: /^Link graph\. 2 notes\.$/ })).toBeInTheDocument();
  });

  it("lists the overview as text 100 at a time, Show more for the next", async () => {
    const many: Subgraph = { nodes: Array.from({ length: 150 }, (_, i) => node(`n${String(i).padStart(3, "0")}.md`)), edges: [], truncated: false, clustered: false, matched: 150 };
    open("graph", (core) => {
      core.data.graphs[`${VAULT.id}|`] = many;
    });
    await screen.findByRole("img", { name: /Link graph/ });
    await userEvent.click(screen.getByText(en["graph.asList"]));
    const list = () => screen.getByText(en["graph.asList"]).closest("details")?.querySelectorAll("li") ?? [];
    expect(list()).toHaveLength(LIST_PAGE);
    await userEvent.click(screen.getByRole("button", { name: en["health.showMore"] }));
    expect(list()).toHaveLength(150);
    expect(screen.queryByRole("button", { name: en["health.showMore"] })).toBeNull();
  });

  it("with several vaults open, shows the one chosen in its Vault field, its filters its own", async () => {
    const team = "v-team" as VaultId;
    const core = open("graph", (c) => {
      c.data.vaults = [...c.data.vaults, vaultSummary(team, "Team", { statuses: [] })];
      c.data.graphs[`${team}|`] = PROJECTS;
    });
    const asked = vi.spyOn(core, "graph");
    await screen.findByRole("img", { name: /2,701 notes/ });
    await userEvent.type(screen.getByRole("searchbox", { name: en["graph.tag"] }), "research");
    await userEvent.click(screen.getByRole("button", { name: en["graph.apply"] }));
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { filter: { folder: null, tag: "research" }, max_nodes: OVERVIEW_MAX_NODES });
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["insights.vault"] }), team);
    expect(await screen.findByRole("img", { name: /^Link graph\. 2 notes\.$/ })).toBeInTheDocument();
    expect(asked).toHaveBeenLastCalledWith(team, { filter: { folder: null, tag: null }, max_nodes: OVERVIEW_MAX_NODES });
    expect(screen.getByRole("searchbox", { name: en["graph.tag"] })).toHaveValue("");
    // The other tabs ask the chosen vault too.
    const stats = vi.spyOn(core, "stats");
    await userEvent.click(screen.getByRole("link", { name: en["insights.tasks"] }));
    await waitFor(() => {
      expect(stats).toHaveBeenLastCalledWith(team, expect.objectContaining({ kind: "tasks" }));
    });
  });

  it("finds the node under a point: the nearest within its radius", () => {
    const positions = new Float64Array([0, 0, 30, 0, 32, 0]);
    expect(nodeAt(PROJECTS.nodes.length === 2 ? { ...PROJECTS, nodes: [...PROJECTS.nodes, node("c.md")] } : PROJECTS, positions, 31.5, 0, 1)).toBe(2);
    expect(nodeAt(PROJECTS, positions, 100, 100, 1)).toBeNull();
  });
});

describe("R-3.6.128: note health on the Insights page", () => {
  const item = (path: string): HealthItem => ({ path: path as NotePath, title: path.replace(/\.md$/, ""), backlinks: null, link: null, last_change: null });

  it("shows the notes' counts and pages each list with Show more", async () => {
    const asked: HealthRequest[] = [];
    open("notes", (core) => {
      core.data.stats[`${VAULT.id}|notes`] = { kind: "notes", notes: 120, links: 340, broken: 2, orphans: 3 };
      core.noteHealth = (_vault, request) => {
        asked.push(request);
        if (request.kind === "orphans")
          return Promise.resolve(request.cursor === undefined ? { kind: "orphans", items: [item("A.md"), item("B.md")], next: "B.md" } : { kind: "orphans", items: [item("C.md")], next: null });
        if (request.kind === "broken")
          return Promise.resolve({ kind: "broken", items: [{ ...item("Plan.md"), link: { source: "Plan.md" as NotePath, link: 0, kind: "note", markdown: false, target: "Gone", line: 7 } }], next: null });
        if (request.kind === "hubs") return Promise.resolve({ kind: "hubs", items: [{ ...item("Home.md"), backlinks: 42 }], next: null });
        return Promise.resolve({ kind: "untouched", items: [item("Old.md"), { ...item("Older.md"), last_change: "2026-01-05T10:00:00Z" }], next: null });
      };
    });
    const tiles = await screen.findByText(en["stats.links"]);
    expect(tiles.nextElementSibling).toHaveTextContent("340");
    const orphans = screen.getByRole("region", { name: "Orphans (3)" });
    expect(await within(orphans).findByRole("link", { name: "A" })).toHaveAttribute("href", "#/notes/A.md");
    await userEvent.click(within(orphans).getByRole("button", { name: en["health.showMore"] }));
    expect(await within(orphans).findByRole("link", { name: "C" })).toBeInTheDocument();
    expect(within(orphans).getAllByRole("link").map((a) => a.textContent)).toEqual(["A", "B", "C"]);
    expect(within(orphans).queryByRole("button", { name: en["health.showMore"] })).toBeNull();
    expect(asked).toContainEqual({ kind: "orphans", cursor: "B.md" });

    const broken = screen.getByRole("region", { name: "Broken links (2)" });
    expect(within(broken).getByRole("link", { name: "Plan" })).toHaveAttribute("href", "#/notes/Plan.md?line=7");
    expect(within(broken).getByText("Gone on line 7")).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: en["health.hubs"] })).getByText("42 links in")).toBeInTheDocument();
    const untouched = screen.getByRole("region", { name: en["health.untouched"] });
    expect(within(untouched).getByText(en["health.neverChanged"])).toBeInTheDocument();
    expect(within(untouched).getByText("Last changed Jan 5, 2026")).toBeInTheDocument();
    await userEvent.selectOptions(within(untouched).getByRole("combobox", { name: en["health.untouchedFor"] }), "12");
    await waitFor(() => {
      expect(asked).toContainEqual({ kind: "untouched", months: 12 });
    });
  });

  it("starts each list over on a new revision, without the pages it had shown", async () => {
    let pages = 0;
    const core = open("notes", (c) => {
      c.noteHealth = (_vault, request) => {
        if (request.kind !== "orphans") return Promise.resolve({ kind: request.kind, items: [], next: null });
        pages += 1;
        return Promise.resolve(request.cursor === undefined ? { kind: "orphans", items: [item("A.md"), item("B.md")], next: "B.md" } : { kind: "orphans", items: [item("C.md")], next: null });
      };
    });
    const orphans = await screen.findByRole("region", { name: /^Orphans/ });
    await within(orphans).findByRole("link", { name: "A" });
    await userEvent.click(within(orphans).getByRole("button", { name: en["health.showMore"] }));
    await within(orphans).findByRole("link", { name: "C" });
    const before = pages;
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["C.md" as NotePath] });
    });
    await waitFor(() => {
      expect(pages).toBeGreaterThan(before);
    });
    await waitFor(() => {
      expect(within(orphans).getAllByRole("link").map((a) => a.textContent)).toEqual(["A", "B"]);
    });
    expect(within(orphans).getByRole("button", { name: en["health.showMore"] })).toBeInTheDocument();
  });

  it("writes the last change's day in the date format setting (R-3.6.7)", async () => {
    window.localStorage.setItem(DATE_FORMAT_STORAGE_KEY, "ymd");
    open("notes", (core) => {
      core.data.health[`${VAULT.id}|untouched`] = { kind: "untouched", items: [{ ...item("Older.md"), last_change: "2026-01-05T10:00:00Z" }], next: null };
    });
    const untouched = await screen.findByRole("region", { name: en["health.untouched"] });
    expect(await within(untouched).findByText("Last changed 2026-01-05")).toBeInTheDocument();
  });

  it("says when a list is empty", async () => {
    open("notes");
    const hubs = await screen.findByRole("region", { name: en["health.hubs"] });
    expect(await within(hubs).findByText(en["health.empty"])).toBeInTheDocument();
  });
});

describe("R-3.6.129: task stats on the Insights page", () => {
  // The device's clock says 2026, so the days of 2026 show without their year (R-3.6.13).
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-11-25T12:00:00Z"));
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  const TASKS: Stats = {
    kind: "tasks",
    from: "2026-11-23",
    to: "2026-11-25",
    project: null,
    totals: { open: 12, done: 40, cancelled: 2, overdue: 3 },
    done_per_day: [
      { day: "2026-11-23", count: 1 },
      { day: "2026-11-24", count: 0 },
      { day: "2026-11-25", count: 4 },
    ],
  };

  it("shows the counts as tiles and done per day as bars with a table", async () => {
    const core = open("tasks", (c) => {
      c.data.stats[`${VAULT.id}|tasks`] = TASKS;
    });
    const asked = vi.spyOn(core, "stats");
    expect(await screen.findByText(en["stats.overdue"])).toBeInTheDocument();
    expect(screen.getByText("Done in the last 3 days").nextElementSibling).toHaveTextContent("5");
    expect(screen.getByRole("img", { name: "Tasks done per day: 5 in total from Nov 23 to Nov 25, at most 4 on a day." })).toBeInTheDocument();
    await userEvent.click(screen.getByText(en["chart.asTable"]));
    const table = screen.getByRole("table");
    expect(within(table).getAllByRole("row").map((r) => r.textContent)).toEqual(["DayCompleted", "Nov 23, 20261", "Nov 24, 20260", "Nov 25, 20264"]);
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["stats.window"] }), "90");
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { kind: "tasks", days: 90, project: null });
    const projects = screen.getByRole("combobox", { name: en["stats.project"] });
    const website = await within(projects).findByRole("option", { name: "Website relaunch" });
    await userEvent.selectOptions(projects, website);
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { kind: "tasks", days: 90, project: (website as HTMLOptionElement).value });
  });

  it("shows the year of a chart's days outside this one, and its days in the date format setting", async () => {
    window.localStorage.setItem(DATE_FORMAT_STORAGE_KEY, "dmy-dot");
    open("tasks", (c) => {
      c.data.stats[`${VAULT.id}|tasks`] = { ...TASKS, from: "2025-12-31", to: "2026-01-01", done_per_day: [{ day: "2025-12-31", count: 2 }, { day: "2026-01-01", count: 1 }] };
    });
    expect(await screen.findByRole("img", { name: "Tasks done per day: 3 in total from 31.12.2025 to 01.01.2026, at most 2 on a day." })).toBeInTheDocument();
    await userEvent.click(screen.getByText(en["chart.asTable"]));
    expect(within(screen.getByRole("table")).getAllByRole("rowheader").map((r) => r.textContent)).toEqual(["31.12.2025", "01.01.2026"]);
  });

  it("follows the language's words for the chart's days, the year only outside this one", async () => {
    open("tasks", (c) => {
      c.data.stats[`${VAULT.id}|tasks`] = { ...TASKS, from: "2025-12-31", to: "2026-01-01", done_per_day: [{ day: "2025-12-31", count: 2 }, { day: "2026-01-01", count: 1 }] };
    });
    expect(await screen.findByRole("img", { name: "Tasks done per day: 3 in total from Dec 31, 2025 to Jan 1, at most 2 on a day." })).toBeInTheDocument();
  });

  it("goes back to all projects when the chosen project is gone", async () => {
    const core = open("tasks", (c) => {
      c.data.stats[`${VAULT.id}|tasks`] = TASKS;
    });
    const asked = vi.spyOn(core, "stats");
    await screen.findByText(en["stats.overdue"]);
    const projects = screen.getByRole("combobox", { name: en["stats.project"] });
    const website = await within(projects).findByRole("option", { name: "Website relaunch" });
    const key = (website as HTMLOptionElement).value;
    await userEvent.selectOptions(projects, website);
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { kind: "tasks", days: 28, project: key });
    // Its folder is deleted elsewhere.
    core.data.projects = core.data.projects.filter((p) => p.key !== key);
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Other.md" as NotePath] });
    });
    await waitFor(() => {
      expect(asked).toHaveBeenLastCalledWith(VAULT.id, { kind: "tasks", days: 28, project: null });
    });
    expect(screen.getByRole("combobox", { name: en["stats.project"] })).toHaveValue("");
    expect(await screen.findByText(en["stats.overdue"])).toBeInTheDocument();
  });
});

describe("R-3.6.130: people and agents on the Insights page", () => {
  const counts = (changes: number, completed = 0) => ({ changes, created: 0, completed, reopened: 0, cancelled: 0, removed: 0, claimed: 0, released: 0, outcomes: 0, undone_by_others: 0 });
  const ACTORS: Stats = {
    kind: "actors",
    from: "2026-11-24",
    to: "2026-11-25",
    actors: [
      { actor: "agent:claude", totals: counts(5, 2), days: [{ day: "2026-11-25", counts: counts(5, 2) }] },
      { actor: "user:sam", totals: counts(3), days: [{ day: "2026-11-24", counts: counts(3) }] },
    ],
  };

  it("lists each actor by the people list's name, with a chart per day for everyone or one", async () => {
    open("people", (core) => {
      core.data.stats[`${VAULT.id}|actors`] = ACTORS;
      core.people = () => Promise.resolve([{ vault: VAULT.id, handle: "sam", name: "Sam Rivera", kind: "person" } as Person, { vault: VAULT.id, handle: "agent:claude", name: "Claude", kind: "agent" } as Person]);
    });
    const [table = document.body] = await screen.findAllByRole("table");
    expect(within(table).getAllByRole("columnheader").map((h) => h.textContent)).toEqual([
      en["stats.actor"],
      en["stats.changes"],
      en["stats.created"],
      en["stats.completed"],
      en["stats.reopened"],
      en["stats.cancelledTasks"],
      en["stats.removed"],
      en["stats.claimed"],
      en["stats.released"],
      en["stats.outcomes"],
      en["stats.undoneByOthers"],
    ]);
    await waitFor(() => {
      expect(within(table).getAllByRole("rowheader").map((h) => h.textContent)).toEqual(["Claude", "Sam Rivera"]);
    });
    expect(screen.getByRole("img", { name: /^Changes per day: 8 in total/ })).toBeInTheDocument();
    expect(screen.getByText(en["stats.utcDays"])).toBeInTheDocument();
    await userEvent.selectOptions(screen.getByRole("combobox", { name: en["stats.actor"] }), "user:sam");
    const [actorTable = document.body] = screen.getAllByRole("table");
    expect(within(actorTable).getAllByRole("rowheader").map((h) => h.textContent)).toEqual(["Sam Rivera"]);
    expect(screen.getByRole("img", { name: /^Changes per day: 3 in total/ })).toBeInTheDocument();
  });

  it("says when nobody changed anything in the period", async () => {
    open("people");
    expect(await screen.findByText(en["stats.noActors"])).toBeInTheDocument();
  });
});
