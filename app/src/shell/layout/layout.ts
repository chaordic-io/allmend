// SPDX-License-Identifier: AGPL-3.0-or-later
// Tabs and split view (R-3.6.107): the main area's panes, each with its tabs, as pure state. A
// tab holds any place the address can name (a route); at most two panes stand side by side. The
// address is the active pane's active tab's route (./useLayout.ts keeps the two in step). The
// layout is per-device UI state, kept in app storage, never in a vault (R-3.6.108).
import { DEFAULT_ROUTE, formatHash, parseHash, type Route } from "../../routing/routes";

export interface Tab {
  readonly id: string;
  readonly route: Route;
  /** The cursor's line when the tab's note was last left, for the route it was left at (R-3.6.107). */
  readonly line?: number;
}

export interface Pane {
  readonly id: string;
  /** Never empty. */
  readonly tabs: readonly Tab[];
  /** The id of the pane's shown tab, one of `tabs`. */
  readonly active: string;
}

export interface Layout {
  /** One or two panes, left to right. */
  readonly panes: readonly Pane[];
  /** The id of the active pane: the one the address, print and the one field act on. */
  readonly focus: string;
  /** The left pane's share of the width while split, between DIVIDER_MIN and DIVIDER_MAX. */
  readonly divider: number;
  /** The next id handed out to a tab or pane. */
  readonly next: number;
}

/** At most this many panes side by side (§Q21). */
export const MAX_PANES = 2;
export const DIVIDER_MIN = 0.2;
export const DIVIDER_MAX = 0.8;
/** How far one arrow key press moves the divider. */
export const DIVIDER_STEP = 0.05;

/** The item, which the layout's invariants guarantee (isValidLayout); a broken invariant is a bug. */
function must<T>(item: T | undefined): T {
  if (item === undefined) throw new Error("layout invariant broken");
  return item;
}

/** A share of the width kept between DIVIDER_MIN and DIVIDER_MAX (0.5 for a non-number). */
export const clampDivider = (value: number) => (Number.isFinite(value) ? Math.min(DIVIDER_MAX, Math.max(DIVIDER_MIN, value)) : 0.5);

/** One pane with one tab showing `route`. */
export function initialLayout(route: Route = DEFAULT_ROUTE): Layout {
  return { panes: [{ id: "p1", tabs: [{ id: "t2", route }], active: "t2" }], focus: "p1", divider: 0.5, next: 3 };
}

/** The active pane. */
export function activePane(layout: Layout): Pane {
  return layout.panes.find((p) => p.id === layout.focus) ?? must(layout.panes[0]);
}

/** A pane's shown tab. */
export function shownTab(pane: Pane): Tab {
  return pane.tabs.find((t) => t.id === pane.active) ?? must(pane.tabs[0]);
}

/** The active pane's shown tab: its route is the address. */
export function activeTab(layout: Layout): Tab {
  return shownTab(activePane(layout));
}

/** The pane that is not `id` while split; null with one pane. */
export function otherPane(layout: Layout, id: string = layout.focus): Pane | null {
  return layout.panes.find((p) => p.id !== id) ?? null;
}

/** Every open tab with its pane, left pane first. */
export function allTabs(layout: Layout): readonly { readonly pane: Pane; readonly tab: Tab }[] {
  return layout.panes.flatMap((pane) => pane.tabs.map((tab) => ({ pane, tab })));
}

const sameRoute = (a: Route, b: Route) => formatHash(a) === formatHash(b);

function replacePane(layout: Layout, pane: Pane): Layout {
  return { ...layout, panes: layout.panes.map((p) => (p.id === pane.id ? pane : p)) };
}

/** Shows `route` in the active tab: following a link, the sidebar, the address. */
export function navigate(layout: Layout, route: Route): Layout {
  const pane = activePane(layout);
  const tab = activeTab(layout);
  if (sameRoute(tab.route, route)) return layout;
  return replacePane(layout, { ...pane, tabs: pane.tabs.map((t) => (t.id === tab.id ? { id: t.id, route } : t)) });
}

/** Opens `route` in a new tab right of the active one, in the active pane, and shows it. */
export function openTab(layout: Layout, route: Route): Layout {
  const pane = activePane(layout);
  const id = `t${String(layout.next)}`;
  const at = pane.tabs.findIndex((t) => t.id === pane.active) + 1;
  const tabs = [...pane.tabs.slice(0, at), { id, route }, ...pane.tabs.slice(at)];
  return { ...replacePane(layout, { ...pane, tabs, active: id }), next: layout.next + 1 };
}

/**
 * Opens `route` beside the active pane (R-3.6.54's "opens beside"): in a new tab of the other
 * pane, which is made when there is one pane and `room` says the window has space for two;
 * without the room it opens a tab in the active pane. The pane it opens in becomes active.
 */
export function openBeside(layout: Layout, route: Route, room: boolean): Layout {
  const other = otherPane(layout);
  if (other !== null) return openTab({ ...layout, focus: other.id }, route);
  if (!room) return openTab(layout, route);
  const paneId = `p${String(layout.next)}`;
  const tabId = `t${String(layout.next + 1)}`;
  return { ...layout, panes: [...layout.panes, { id: paneId, tabs: [{ id: tabId, route }], active: tabId }], focus: paneId, next: layout.next + 2 };
}

/** Shows tab `id` and makes its pane the active one. */
export function activateTab(layout: Layout, id: string): Layout {
  const pane = layout.panes.find((p) => p.tabs.some((t) => t.id === id));
  if (pane === undefined || (pane.active === id && layout.focus === pane.id)) return layout;
  return { ...replacePane(layout, { ...pane, active: id }), focus: pane.id };
}

/** Makes pane `id` the active one. */
export function focusPane(layout: Layout, id: string): Layout {
  if (layout.focus === id || !layout.panes.some((p) => p.id === id)) return layout;
  return { ...layout, focus: id };
}

/** Removes `id` from its pane: the tab to its right is shown, else the one to its left. */
function without(pane: Pane, id: string): Pane | null {
  const at = pane.tabs.findIndex((t) => t.id === id);
  const tabs = pane.tabs.filter((t) => t.id !== id);
  if (tabs.length === 0) return null;
  if (pane.active !== id) return { ...pane, tabs };
  const shown = must(tabs[Math.min(at, tabs.length - 1)]);
  return { ...pane, tabs, active: shown.id };
}

/**
 * Closes tab `id`. A pane whose last tab closes closes too (the other becomes active); the last
 * tab of all leaves one tab showing Today (R-3.6.2).
 */
export function closeTab(layout: Layout, id: string): Layout {
  const pane = layout.panes.find((p) => p.tabs.some((t) => t.id === id));
  if (pane === undefined) return layout;
  const left = without(pane, id);
  if (left !== null) return replacePane(layout, left);
  const others = layout.panes.filter((p) => p.id !== pane.id);
  const first = others[0];
  if (first === undefined) {
    const tabId = `t${String(layout.next)}`;
    return { ...layout, panes: [{ ...pane, tabs: [{ id: tabId, route: DEFAULT_ROUTE }], active: tabId }], next: layout.next + 1 };
  }
  return { ...layout, panes: others, focus: layout.focus === pane.id ? first.id : layout.focus };
}

/** Shows the next (`step` 1) or previous (-1) tab of the active pane, round the ends. */
export function cycleTab(layout: Layout, step: 1 | -1): Layout {
  const pane = activePane(layout);
  const at = pane.tabs.findIndex((t) => t.id === pane.active);
  const next = must(pane.tabs[(at + step + pane.tabs.length) % pane.tabs.length]);
  return activateTab(layout, next.id);
}

/**
 * Moves tab `id` to the other pane (made when there is one pane and `room` allows; otherwise
 * nothing moves), at `index` (the end by default), shown there and active. A pane left without
 * tabs closes.
 */
export function moveTab(layout: Layout, id: string, room: boolean, index?: number): Layout {
  const from = layout.panes.find((p) => p.tabs.some((t) => t.id === id));
  if (from === undefined) return layout;
  const tab = must(from.tabs.find((t) => t.id === id));
  const to = otherPane(layout, from.id);
  if (to === null) {
    // Splitting a pane of one tab would leave it empty: nothing to move.
    if (!room || from.tabs.length < 2) return layout;
    const paneId = `p${String(layout.next)}`;
    const rest = must(without(from, id) ?? undefined);
    return { ...layout, panes: [rest, { id: paneId, tabs: [tab], active: tab.id }], focus: paneId, next: layout.next + 1 };
  }
  const at = Math.max(0, Math.min(index ?? to.tabs.length, to.tabs.length));
  const target: Pane = { ...to, tabs: [...to.tabs.slice(0, at), tab, ...to.tabs.slice(at)], active: tab.id };
  const rest = without(from, id);
  const panes = layout.panes.flatMap((p) => (p.id === to.id ? [target] : p.id === from.id ? (rest === null ? [] : [rest]) : [p]));
  return { ...layout, panes, focus: target.id };
}

/**
 * Mod+\ (R-3.6.107): with one pane, splits it, showing the active tab's place in a new pane
 * beside it (the same note in both shares one document, R-3.6.109); with two, joins them: the
 * other pane's tabs move after the active pane's, which stays.
 */
export function toggleSplit(layout: Layout, room: boolean): Layout {
  const other = otherPane(layout);
  if (other === null) return openBeside(layout, activeTab(layout).route, room);
  const pane = activePane(layout);
  return { ...layout, panes: [{ ...pane, tabs: [...pane.tabs, ...other.tabs] }], focus: pane.id };
}

/** Puts the divider at `share` of the width (clamped). */
export function setDivider(layout: Layout, share: number): Layout {
  const divider = clampDivider(share);
  return divider === layout.divider ? layout : { ...layout, divider };
}

/** Remembers the cursor `line` of tab `id`, left at the place `hash`: kept only while the tab still shows that place. */
export function rememberLine(layout: Layout, id: string, hash: string, line: number): Layout {
  const pane = layout.panes.find((p) => p.tabs.some((t) => t.id === id && formatHash(t.route) === hash && t.line !== line));
  if (pane === undefined) return layout;
  return replacePane(layout, { ...pane, tabs: pane.tabs.map((t) => (t.id === id ? { ...t, line } : t)) });
}

/** Gives every tab the route `change` returns for it (null closes the tab): a note renamed, moved or deleted. */
export function retarget(layout: Layout, change: (route: Route) => Route | null): Layout {
  let next = layout;
  for (const { tab } of allTabs(layout)) {
    const route = change(tab.route);
    if (route === null) next = closeTab(next, tab.id);
    else if (!sameRoute(route, tab.route)) {
      const pane = must(next.panes.find((p) => p.tabs.some((t) => t.id === tab.id)));
      next = replacePane(next, { ...pane, tabs: pane.tabs.map((t) => (t.id === tab.id ? { id: t.id, route } : t)) });
    }
  }
  return next;
}

/**
 * The address changed (a link followed, Back or Forward, R-3.6.107): an address entry made for
 * an open tab (`tab`, kept in the browser's history) shows `route` in that tab again and makes it
 * active; any other address shows `route` in the active tab.
 */
export function fromAddress(layout: Layout, route: Route, tab: string | null): Layout {
  const owner = tab === null ? undefined : layout.panes.find((p) => p.tabs.some((t) => t.id === tab));
  return navigate(owner === undefined || tab === null ? layout : activateTab(layout, tab), route);
}

// Stored form: routes as their addresses, so restoring reads them with the one route parser and
// an address that no longer parses is dropped with its tab.
interface StoredPane {
  readonly id: string;
  readonly active: string;
  readonly tabs: readonly { readonly id: string; readonly hash: string; readonly line?: number }[];
}

/** The layout as it is kept in app storage. */
export function serializeLayout(layout: Layout): string {
  const panes: StoredPane[] = layout.panes.map((p) => ({
    id: p.id,
    active: p.active,
    tabs: p.tabs.map((t) => ({ id: t.id, hash: formatHash(t.route), ...(t.line === undefined ? {} : { line: t.line }) })),
  }));
  return JSON.stringify({ v: 1, panes, focus: layout.focus, divider: layout.divider, next: layout.next });
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/**
 * The stored layout, read back: tabs whose address doesn't parse are dropped, a pane left
 * without tabs goes, and anything malformed gives null (the app then starts on one tab).
 */
export function parseLayout(stored: string | null): Layout | null {
  if (stored === null) return null;
  let raw: unknown;
  try {
    raw = JSON.parse(stored);
  } catch {
    return null;
  }
  if (!isRecord(raw) || raw["v"] !== 1 || !Array.isArray(raw["panes"])) return null;
  const seen = new Set<string>();
  let highest = 0;
  const idOf = (value: unknown): string | null => {
    if (typeof value !== "string" || !/^[pt][1-9][0-9]{0,8}$/.test(value) || seen.has(value)) return null;
    seen.add(value);
    highest = Math.max(highest, Number(value.slice(1)));
    return value;
  };
  const panes: Pane[] = [];
  for (const p of (raw["panes"] as unknown[]).slice(0, MAX_PANES)) {
    if (!isRecord(p) || !Array.isArray(p["tabs"])) continue;
    const id = idOf(p["id"]);
    if (!id?.startsWith("p")) continue;
    const tabs: Tab[] = [];
    for (const t of p["tabs"] as unknown[]) {
      if (!isRecord(t) || typeof t["hash"] !== "string") continue;
      const route = parseHash(t["hash"]);
      const tabId = idOf(t["id"]);
      if (route === null || !tabId?.startsWith("t")) continue;
      const line = typeof t["line"] === "number" && Number.isInteger(t["line"]) && t["line"] >= 1 ? t["line"] : undefined;
      tabs.push({ id: tabId, route, ...(line === undefined ? {} : { line }) });
    }
    const first = tabs[0];
    if (first === undefined) continue;
    panes.push({ id, tabs, active: tabs.some((t) => t.id === p["active"]) ? (p["active"] as string) : first.id });
  }
  const first = panes[0];
  if (first === undefined) return null;
  const focus = panes.some((p) => p.id === raw["focus"]) ? (raw["focus"] as string) : first.id;
  const next = typeof raw["next"] === "number" && Number.isInteger(raw["next"]) ? Math.max(raw["next"], highest + 1) : highest + 1;
  return { panes, focus, divider: clampDivider(typeof raw["divider"] === "number" ? raw["divider"] : 0.5), next };
}

/** Closes every tab `gone` says is gone (a note or vault no longer there, R-3.6.108). */
export function dropTabs(layout: Layout, gone: (route: Route) => boolean): Layout {
  return retarget(layout, (route) => (gone(route) ? null : route));
}

/** Whether `layout` keeps its invariants: one or two panes, none empty, every active id present, ids unique. */
export function isValidLayout(layout: Layout): boolean {
  const ids = [...layout.panes.map((p) => p.id), ...layout.panes.flatMap((p) => p.tabs.map((t) => t.id))];
  return (
    layout.panes.length >= 1 &&
    layout.panes.length <= MAX_PANES &&
    layout.panes.every((p) => p.tabs.length > 0 && p.tabs.some((t) => t.id === p.active)) &&
    layout.panes.some((p) => p.id === layout.focus) &&
    new Set(ids).size === ids.length &&
    ids.every((id) => Number(id.slice(1)) < layout.next) &&
    layout.divider >= DIVIDER_MIN &&
    layout.divider <= DIVIDER_MAX
  );
}
