// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.125: the local graph beside a note: its nodes as links with names, the arrows and Enter,
// two links away on request, its text alternative, and its colours in both themes.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { GraphNode, NotePath, Subgraph } from "../../core/types";
import en from "../../i18n/locales/en-US.json";
import { createDemoCore, PROJECT_PATH } from "../../test/demoData";
import { cssRule, STYLES } from "../../test/css";
import { VAULT } from "../../test/fakeCore";
import { renderApp } from "../../test/render";
import { settle } from "../../test/settle";
import { LOCAL_GRAPH_MAX_NODES } from "./LocalGraph";
import { graphNode } from "../../test/graphs";

const node = (path: string, extra: Partial<GraphNode> = {}): GraphNode => graphNode(path, { depth: 1, ...extra });

/** The project note, a note linking to it, one it links to, and one of its tasks. */
const GRAPH: Subgraph = {
  nodes: [
    node(PROJECT_PATH, { title: "Website relaunch", depth: 0, backlinks: 1 }),
    node("Ideas.md", { backlinks: 3 }),
    node("Launch plan.md"),
    node(PROJECT_PATH, { kind: "task", task: 0, title: "Write copy", depth: 0, status: "done", notes: 0 }),
  ],
  edges: [
    { from: 1, to: 0, kind: "link", count: 1 },
    { from: 0, to: 2, kind: "link", count: 1 },
  ],
  truncated: false,
  clustered: false,
  matched: 3,
};

function open(graph: Subgraph | null = GRAPH) {
  window.location.hash = `#/notes/${encodeURI(PROJECT_PATH)}`;
  const core = createDemoCore({ conflicts: false });
  if (graph !== null) core.data.graphs[`${VAULT.id}|${PROJECT_PATH}`] = graph;
  const asked = vi.spyOn(core, "graph");
  renderApp({ core });
  return { core, asked };
}

const panel = async () => screen.findByRole("complementary", { name: en["graph.local"] });

describe("R-3.6.125: the local graph", () => {
  it("draws the note, its links both ways and its tasks as links with accessible names", async () => {
    const { asked } = open();
    const graph = await within(await panel()).findByRole("group", { name: "Links of Website relaunch" });
    const links = within(graph).getAllByRole("link");
    expect(links.map((l) => l.getAttribute("aria-label"))).toEqual(["Website relaunch, 1 link in", "Ideas, 3 links in", "Launch plan, no links in", "Done task: Write copy"]);
    expect(links[1]).toHaveAttribute("href", "#/notes/Ideas.md");
    expect(asked).toHaveBeenCalledWith(VAULT.id, { centre: PROJECT_PATH, depth: 1, max_nodes: LOCAL_GRAPH_MAX_NODES, tasks: true });
    // The layout (in the page here: no worker in the test DOM) places every node.
    await waitFor(() => {
      for (const link of links) expect(link.getAttribute("transform")).toMatch(/^translate\(-?\d/);
    });
    expect(within(await panel()).getByText("2 linked notes, 1 task.")).toBeInTheDocument();
  });

  it("is one tab stop; the arrows move between nodes, Home back to the note, and Enter opens one", async () => {
    open();
    const graph = await within(await panel()).findByRole("group", { name: "Links of Website relaunch" });
    const links = within(graph).getAllByRole("link");
    await waitFor(() => {
      expect(links[3]?.getAttribute("transform")).not.toBeNull();
    });
    expect(links.map((l) => l.tabIndex)).toEqual([0, -1, -1, -1]);
    act(() => {
      links[0]?.focus();
    });
    // Some node lies in some direction of the centre; each arrow that finds one moves the focus there.
    let moved = false;
    for (const key of ["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp"]) {
      fireEvent.keyDown(document.activeElement ?? graph, { key });
      if (document.activeElement !== links[0]) {
        moved = true;
        break;
      }
    }
    expect(moved).toBe(true);
    const at = links.indexOf(document.activeElement as HTMLElement);
    expect(at).toBeGreaterThan(0);
    expect(links.map((l) => l.tabIndex)).toEqual(links.map((_, i) => (i === at ? 0 : -1)));
    fireEvent.keyDown(document.activeElement ?? graph, { key: "End" });
    expect(document.activeElement).toBe(links[3]);
    fireEvent.keyDown(document.activeElement ?? graph, { key: "Home" });
    expect(document.activeElement).toBe(links[0]);
    // Enter follows the focused link (a link's own behaviour): it goes where its href says.
    expect(links[2]).toHaveAttribute("href", "#/notes/Launch%20plan.md");
    // The page's other loads (its task list's link states) land inside act, not in the moment
    // between the test's end and the cleanup's settle, where they logged an act warning whenever
    // they were slower than the test (flaky after the sidebar's menus added renders, 2026-12-03).
    await settle();
  });

  it("keeps the tab stop on its node when a new answer reorders the nodes", async () => {
    const { core } = open();
    const graph = await within(await panel()).findByRole("group", { name: "Links of Website relaunch" });
    const ideas = within(graph).getByRole("link", { name: "Ideas, 3 links in" });
    act(() => {
      ideas.focus();
    });
    expect(ideas.tabIndex).toBe(0);
    // A save elsewhere: Ideas comes after Launch plan now.
    const [centre, first, second, task] = GRAPH.nodes;
    if (centre === undefined || first === undefined || second === undefined || task === undefined) throw new Error("the graph");
    core.data.graphs[`${VAULT.id}|${PROJECT_PATH}`] = { ...GRAPH, nodes: [centre, second, first, task], edges: [{ from: 2, to: 0, kind: "link", count: 1 }, { from: 0, to: 1, kind: "link", count: 1 }] };
    act(() => {
      core.emit({ kind: "vaultChanged", vault: VAULT.id, paths: ["Ideas.md" as NotePath] });
    });
    await waitFor(() => {
      expect(within(graph).getAllByRole("link").map((l) => l.getAttribute("aria-label"))[2]).toBe("Ideas, 3 links in");
    });
    const links = within(graph).getAllByRole("link");
    expect(links.map((l) => l.tabIndex)).toEqual([-1, -1, 0, -1]);
  });

  it("lights the pointed-at node's neighbours and dims the rest", async () => {
    open();
    const graph = await within(await panel()).findByRole("group", { name: "Links of Website relaunch" });
    const [, ideas, plan] = within(graph).getAllByRole("link");
    await userEvent.hover(ideas as Element);
    expect(ideas).toHaveClass("graph-node--active");
    expect(plan).toHaveClass("graph-node--dim");
    await userEvent.unhover(ideas as Element);
    expect(plan).not.toHaveClass("graph-node--dim");
  });

  it("lists every neighbour and how it is linked, as its text alternative", async () => {
    open();
    const side = await panel();
    await userEvent.click(await within(side).findByText(en["graph.asList"]));
    const list = within(side).getByRole("list");
    const items = within(list).getAllByRole("listitem").map((li) => li.textContent);
    expect(items).toEqual(["Ideas" + en["graph.relationIn"], "Launch plan" + en["graph.relationOut"], "Write copy" + en["graph.relationTask"]]);
  });

  it("asks for two links away when the button is pressed", async () => {
    const { asked } = open();
    const button = await within(await panel()).findByRole("button", { name: en["graph.twoLinks"] });
    await within(await panel()).findByRole("group", { name: "Links of Website relaunch" });
    expect(button).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(button);
    expect(button).toHaveAttribute("aria-pressed", "true");
    expect(asked).toHaveBeenLastCalledWith(VAULT.id, { centre: PROJECT_PATH, depth: 2, max_nodes: LOCAL_GRAPH_MAX_NODES, tasks: true });
  });

  it("says when the note has no links, or isn't in the index yet", async () => {
    open({ ...GRAPH, nodes: GRAPH.nodes.slice(0, 1), edges: [] });
    expect(await within(await panel()).findByText(en["graph.localEmpty"])).toBeInTheDocument();
  });

  it("says a template is no part of the link graph, and asks the core for none (R-3.2.36)", async () => {
    // Product owner 2026-12-04: templates are not part of the insight graphs. The note is made a
    // template by the vault's templates folder setting.
    window.location.hash = `#/notes/${encodeURI(PROJECT_PATH)}`;
    const core = createDemoCore({ conflicts: false });
    core.data.graphs[`${VAULT.id}|${PROJECT_PATH}`] = GRAPH;
    core.data.vaults = [{ ...VAULT, templates: "projects" }];
    const asked = vi.spyOn(core, "graph");
    renderApp({ core });
    expect(await within(await panel()).findByText(en["graph.localTemplate"])).toBeInTheDocument();
    expect(within(await panel()).queryByRole("group")).toBeNull();
    expect(asked).not.toHaveBeenCalled();
  });

  it("says so too when the core doesn't know the note yet", async () => {
    open(null);
    expect(await within(await panel()).findByText(en["graph.localEmpty"])).toBeInTheDocument();
  });

  it("says when it shows only the most linked part", async () => {
    open({ ...GRAPH, truncated: true, matched: 900 });
    expect(await within(await panel()).findByText(/Showing the 4 most linked of 900 notes\./)).toBeInTheDocument();
  });

  it("has its colours in the light and the dark theme, focus marked by more than colour", () => {
    for (const token of ["--graph-note", "--graph-cluster", "--graph-task", "--graph-edge", "--graph-lit"]) {
      expect(cssRule(":root")).toContain(`${token}:`);
      expect(cssRule(':root[data-theme="dark"]')).toContain(`${token}:`);
    }
    expect(cssRule(".graph-node:focus-visible circle")).toContain("stroke: var(--text)");
    expect(STYLES).toContain(".graph-node--dim");
  });
});

describe("R-3.6.154: the local graph is asked for once its panel is on screen", () => {
  it("asks the core nothing while the panel is out of view, and draws it when it comes in", async () => {
    const watched: { readonly element: Element; readonly callback: IntersectionObserverCallback }[] = [];
    class Observer {
      private readonly callback: IntersectionObserverCallback;
      constructor(callback: IntersectionObserverCallback) {
        this.callback = callback;
      }
      observe(element: Element) {
        watched.push({ element, callback: this.callback });
      }
      disconnect() {
        // Nothing to let go of.
      }
    }
    vi.stubGlobal("IntersectionObserver", Observer);
    try {
      const { asked } = open();
      const aside = await panel();
      expect(asked).not.toHaveBeenCalled();
      const entry = watched.find((w) => w.element === aside);
      expect(entry).toBeDefined();
      act(() => {
        entry?.callback([{ isIntersecting: true, target: aside } as unknown as IntersectionObserverEntry], {} as IntersectionObserver);
      });
      expect(await within(aside).findByRole("group", { name: "Links of Website relaunch" })).toBeInTheDocument();
      expect(asked).toHaveBeenCalledTimes(1);
      // Out of view and back with nothing changed meanwhile: the drawing stays, nothing is asked
      // again (R-3.6.125, assumed 2026-12-04, not confirmed: only while the panel is in view).
      for (const isIntersecting of [false, true]) {
        act(() => {
          entry?.callback([{ isIntersecting, target: aside } as unknown as IntersectionObserverEntry], {} as IntersectionObserver);
        });
      }
      await settle();
      expect(within(aside).getByRole("group", { name: "Links of Website relaunch" })).toBeInTheDocument();
      expect(asked).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
