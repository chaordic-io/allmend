// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.107, R-3.6.108, R-3.6.110: the panes and tabs as pure state.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { DEFAULT_ROUTE, formatHash, type Route } from "../../routing/routes";
import * as L from "./layout";

const note = (path: string): Route => ({ section: "notes", path });
const routes = (layout: L.Layout) => layout.panes.map((p) => p.tabs.map((t) => formatHash(t.route)));

describe("R-3.6.107: tabs and panes", () => {
  it("starts with one pane of one tab, and opens a new tab right of the active one, shown", () => {
    let layout = L.initialLayout({ section: "today" });
    layout = L.openTab(layout, note("a.md"));
    layout = L.activateTab(layout, layout.panes[0]?.tabs[0]?.id ?? "");
    layout = L.openTab(layout, note("b.md"));
    expect(routes(layout)).toEqual([["#/today", "#/notes/b.md", "#/notes/a.md"]]);
    expect(formatHash(L.activeTab(layout).route)).toBe("#/notes/b.md");
    expect(L.isValidLayout(layout)).toBe(true);
  });

  it("follows a link in the active tab only", () => {
    let layout = L.openTab(L.initialLayout({ section: "today" }), note("a.md"));
    layout = L.navigate(layout, note("c.md"));
    expect(routes(layout)).toEqual([["#/today", "#/notes/c.md"]]);
    expect(L.navigate(layout, note("c.md"))).toBe(layout);
  });

  it("closes a tab, showing the one to its right, else its left; the last tab leaves Today", () => {
    let layout = L.initialLayout(note("a.md"));
    layout = L.openTab(layout, note("b.md"));
    layout = L.openTab(layout, note("c.md"));
    const [a, b] = layout.panes[0]?.tabs ?? [];
    layout = L.activateTab(layout, b?.id ?? "");
    layout = L.closeTab(layout, b?.id ?? "");
    expect(formatHash(L.activeTab(layout).route)).toBe("#/notes/c.md");
    layout = L.closeTab(layout, L.activeTab(layout).id);
    expect(formatHash(L.activeTab(layout).route)).toBe("#/notes/a.md");
    layout = L.closeTab(layout, a?.id ?? "");
    expect(routes(layout)).toEqual([[formatHash(DEFAULT_ROUTE)]]);
    expect(L.isValidLayout(layout)).toBe(true);
  });

  it("opens beside in a second pane only where there is room, at most two panes", () => {
    const one = L.initialLayout(note("a.md"));
    expect(routes(L.openBeside(one, note("b.md"), false))).toEqual([["#/notes/a.md", "#/notes/b.md"]]);
    const two = L.openBeside(one, note("b.md"), true);
    expect(routes(two)).toEqual([["#/notes/a.md"], ["#/notes/b.md"]]);
    expect(two.focus).toBe(two.panes[1]?.id);
    // A third "beside" opens a tab in the other pane, never a third pane.
    const back = L.focusPane(two, two.panes[1]?.id ?? "");
    const more = L.openBeside(back, note("c.md"), true);
    expect(routes(more)).toEqual([["#/notes/a.md", "#/notes/c.md"], ["#/notes/b.md"]]);
    expect(more.focus).toBe(more.panes[0]?.id);
  });

  it("splits with Mod+\\ showing the same place beside, and joins the panes again", () => {
    const split = L.toggleSplit(L.initialLayout(note("a.md")), true);
    expect(routes(split)).toEqual([["#/notes/a.md"], ["#/notes/a.md"]]);
    const joined = L.toggleSplit(L.openTab(split, note("b.md")), true);
    expect(joined.panes).toHaveLength(1);
    // The active (right) pane stays, the other's tabs after its own.
    expect(routes(joined)).toEqual([["#/notes/a.md", "#/notes/b.md", "#/notes/a.md"]]);
    expect(L.toggleSplit(L.initialLayout(note("a.md")), false).panes).toHaveLength(1);
  });

  it("moves a tab to the other pane; a pane left empty closes", () => {
    let layout = L.openBeside(L.initialLayout(note("a.md")), note("b.md"), true);
    const b = L.activeTab(layout);
    layout = L.moveTab(layout, b.id, true, 0);
    expect(routes(layout)).toEqual([["#/notes/b.md", "#/notes/a.md"]]);
    expect(L.activeTab(layout).id).toBe(b.id);
    // One pane, one tab: there is nothing to split off.
    expect(L.moveTab(L.initialLayout(note("a.md")), "t2", true)).toEqual(L.initialLayout(note("a.md")));
  });

  it("cycles the active pane's tabs round the ends", () => {
    let layout = L.openTab(L.openTab(L.initialLayout(note("a.md")), note("b.md")), note("c.md"));
    layout = L.cycleTab(layout, 1);
    expect(formatHash(L.activeTab(layout).route)).toBe("#/notes/a.md");
    layout = L.cycleTab(layout, -1);
    expect(formatHash(L.activeTab(layout).route)).toBe("#/notes/c.md");
  });

  it("keeps the divider between its bounds", () => {
    const layout = L.initialLayout();
    expect(L.setDivider(layout, 0).divider).toBe(L.DIVIDER_MIN);
    expect(L.setDivider(layout, 2).divider).toBe(L.DIVIDER_MAX);
    expect(L.setDivider(layout, Number.NaN).divider).toBe(0.5);
  });

  it("remembers a note tab's cursor line only for the place it was left at", () => {
    const layout = L.initialLayout(note("a.md"));
    const id = L.activeTab(layout).id;
    expect(L.activeTab(L.rememberLine(layout, id, "#/notes/a.md", 7)).line).toBe(7);
    expect(L.rememberLine(layout, id, "#/notes/other.md", 7)).toBe(layout);
    expect(L.activeTab(L.navigate(L.rememberLine(layout, id, "#/notes/a.md", 7), note("b.md"))).line).toBeUndefined();
  });

  it("follows a renamed note in every tab, and shows the Notes place for a deleted one", () => {
    let layout = L.openBeside(L.initialLayout(note("a.md")), note("a.md"), true);
    layout = L.openTab(layout, note("b.md"));
    const renamed = L.retarget(layout, (r) => (r.section === "notes" && r.path === "a.md" ? note("z.md") : r));
    expect(routes(renamed)).toEqual([["#/notes/z.md"], ["#/notes/z.md", "#/notes/b.md"]]);
    expect(routes(L.dropTabs(layout, (r) => r.section === "notes" && r.path === "b.md"))).toEqual([["#/notes/a.md"], ["#/notes/a.md"]]);
  });
});

describe("R-3.6.110: the address and the tabs", () => {
  it("shows an address made for an open tab in that tab, any other in the active tab", () => {
    let layout = L.openBeside(L.initialLayout(note("a.md")), note("b.md"), true);
    const [left, right] = layout.panes;
    const a = left?.tabs[0]?.id ?? "";
    // Back to an entry of the left tab: it becomes active again, with that place.
    layout = L.fromAddress(layout, note("old.md"), a);
    expect(layout.focus).toBe(left?.id);
    expect(routes(layout)).toEqual([["#/notes/old.md"], ["#/notes/b.md"]]);
    // A link followed, or an entry of a closed tab: the active tab.
    layout = L.fromAddress(layout, note("c.md"), null);
    layout = L.fromAddress(layout, note("d.md"), "t999");
    expect(routes(layout)).toEqual([["#/notes/d.md"], ["#/notes/b.md"]]);
    expect(right?.tabs).toHaveLength(1);
  });
});

/** An action on the layout, for the property below. */
type Action =
  | { readonly kind: "open" | "beside" | "navigate"; readonly path: string; readonly room: boolean }
  | { readonly kind: "close" | "activate" | "move" | "focus"; readonly at: number; readonly room: boolean }
  | { readonly kind: "cycle"; readonly step: 1 | -1 }
  | { readonly kind: "split"; readonly room: boolean }
  | { readonly kind: "divider"; readonly share: number }
  | { readonly kind: "address"; readonly path: string; readonly at: number };

const actionArb: fc.Arbitrary<Action> = fc.oneof(
  fc.record({ kind: fc.constantFrom("open" as const, "beside" as const, "navigate" as const), path: fc.constantFrom("a.md", "b.md", "c.md", "d e.md"), room: fc.boolean() }),
  fc.record({ kind: fc.constantFrom("close" as const, "activate" as const, "move" as const, "focus" as const), at: fc.nat(8), room: fc.boolean() }),
  fc.record({ kind: fc.constant("cycle" as const), step: fc.constantFrom(1 as const, -1 as const) }),
  fc.record({ kind: fc.constant("split" as const), room: fc.boolean() }),
  fc.record({ kind: fc.constant("divider" as const), share: fc.double({ min: -1, max: 2, noNaN: true }) }),
  fc.record({ kind: fc.constant("address" as const), path: fc.constantFrom("a.md", "x.md"), at: fc.nat(8) }),
);

function apply(layout: L.Layout, action: Action): L.Layout {
  const tabs = L.allTabs(layout);
  const tabAt = (at: number) => tabs[at % tabs.length]?.tab.id ?? "";
  switch (action.kind) {
    case "open":
      return L.openTab(layout, note(action.path));
    case "beside":
      return L.openBeside(layout, note(action.path), action.room);
    case "navigate":
      return L.navigate(layout, note(action.path));
    case "close":
      return L.closeTab(layout, tabAt(action.at));
    case "activate":
      return L.activateTab(layout, tabAt(action.at));
    case "move":
      return L.moveTab(layout, tabAt(action.at), action.room);
    case "focus":
      return L.focusPane(layout, layout.panes[action.at % layout.panes.length]?.id ?? "");
    case "cycle":
      return L.cycleTab(layout, action.step);
    case "split":
      return L.toggleSplit(layout, action.room);
    case "divider":
      return L.setDivider(layout, action.share);
    case "address":
      return L.fromAddress(layout, note(action.path), action.at === 0 ? null : tabAt(action.at));
  }
}

describe("R-3.6.107, R-3.6.108: any sequence of actions", () => {
  it("leaves at least one tab, at most two panes, none empty, and survives storage unchanged", () => {
    fc.assert(
      fc.property(fc.array(actionArb, { maxLength: 40 }), (actions) => {
        let layout = L.initialLayout();
        for (const action of actions) {
          layout = apply(layout, action);
          expect(L.isValidLayout(layout)).toBe(true);
        }
        expect(L.parseLayout(L.serializeLayout(layout))).toEqual(layout);
      }),
    );
  });

  it("closes no tab but the one closed", () => {
    fc.assert(
      fc.property(fc.array(actionArb, { maxLength: 20 }), fc.nat(8), (actions, at) => {
        const layout = actions.reduce(apply, L.initialLayout());
        const before = L.allTabs(layout).map(({ tab }) => tab.id);
        const id = before[at % before.length] ?? "";
        const after = L.allTabs(L.closeTab(layout, id)).map(({ tab }) => tab.id);
        expect(after.filter((t) => t !== id && before.includes(t))).toEqual(before.filter((t) => t !== id));
      }),
    );
  });
});

describe("R-3.6.108: the stored layout, read back", () => {
  it("drops tabs whose address no longer parses, panes left empty, and anything malformed", () => {
    const stored = JSON.stringify({
      v: 1,
      panes: [
        { id: "p1", active: "t3", tabs: [{ id: "t2", hash: "#/today" }, { id: "t3", hash: "#/nowhere" }] },
        { id: "p4", active: "t5", tabs: [{ id: "t5", hash: "#/bad/%zz" }] },
      ],
      focus: "p4",
      divider: 9,
      next: 1,
    });
    const layout = L.parseLayout(stored);
    expect(layout).not.toBeNull();
    expect(layout === null ? null : routes(layout)).toEqual([["#/today"]]);
    expect(layout?.focus).toBe("p1");
    expect(layout?.divider).toBe(L.DIVIDER_MAX);
    expect(layout === null ? false : L.isValidLayout(layout)).toBe(true);
    for (const bad of [null, "", "{", "[]", JSON.stringify({ v: 2, panes: [] }), JSON.stringify({ v: 1, panes: [] })]) expect(L.parseLayout(bad)).toBeNull();
    // A repeated id counts once: the second tab with it and the pane named like a tab go.
    const twice = L.parseLayout(JSON.stringify({ v: 1, panes: [{ id: "p1", tabs: [{ id: "t1", hash: "#/today" }, { id: "t1", hash: "#/inbox" }] }, { id: "t1", tabs: [] }] }));
    expect(twice === null ? null : routes(twice)).toEqual([["#/today"]]);
  });
});
