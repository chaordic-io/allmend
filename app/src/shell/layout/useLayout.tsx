// SPDX-License-Identifier: AGPL-3.0-or-later
// The layout of the main area as the app runs it (R-3.6.107 to R-3.6.111): ./layout.ts's state,
// kept per device in app storage and restored at the next start (R-3.6.108), the address kept as
// the active tab's route with Back and Forward retracing the window's moves (R-3.6.110), and the
// ways to open a place in a new tab (Mod+click and middle-click on a link).
import { createContext, use, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { CoreApi } from "../../core/api";
import { toCoreError } from "../../core/errors";
import type { NotePath, VaultId, VaultSummary } from "../../core/types";
import { readDeviceSetting, writeDeviceSetting } from "../../platform/deviceSettings";
import { DEFAULT_ROUTE, formatHash, parseHash, type Route } from "../../routing/routes";
import { ROUTE_REPLACED } from "../../routing/useRoute";
import type { Platform } from "../../shortcuts/keymap";
import { isNotePath } from "../attachments/files";
import { go } from "../go";
import * as L from "./layout";

/** Where the layout is kept on the device. */
export const LAYOUT_KEY = "layout";
/** The key of the tab an address entry was made for, in the browser history's state. */
export const HISTORY_TAB = "allmendTab";
/** Below this width the layout is a phone's: no tab strip, no split (R-3.6.111). */
export const NARROW_QUERY = "(max-width: 767px)";
/** From this width the main area (beside the 260 px sidebar) has the 1,100 px two panes need. */
export const SPLIT_QUERY = "(min-width: 1360px)";

/** Whether `query` matches the window now, following it as it changes. */
export function useMedia(query: string): boolean {
  const subscribe = useCallback(
    (onChange: () => void) => {
      const list = window.matchMedia(query);
      list.addEventListener("change", onChange);
      return () => {
        list.removeEventListener("change", onChange);
      };
    },
    [query],
  );
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches);
}

/** What places and menus outside the panes can do with the layout. */
export interface LayoutActions {
  /** Opens `route` in a new tab of the active pane. */
  readonly openTab: (route: Route) => void;
  /** Opens `route` in the other pane (made when there is room), else in a new tab. */
  readonly openBeside: (route: Route) => void;
  /** Gives every tab the route `change` returns for it (a note renamed, moved or deleted). */
  readonly retarget: (change: (route: Route) => Route) => void;
}

/** Outside the app's shell (a component under test) a new tab is the one main area. */
const fallback: LayoutActions = {
  openTab: (route) => {
    go(formatHash(route));
  },
  openBeside: (route) => {
    go(formatHash(route));
  },
  retarget: () => undefined,
};

const ActionsContext = createContext<LayoutActions>(fallback);
export const LayoutActionsProvider = ActionsContext.Provider;

export function useLayoutActions(): LayoutActions {
  return use(ActionsContext);
}

/** Whether a click asks for a new tab: Mod held (Cmd on Apple platforms), or the middle button. */
export function wantsNewTab(event: Pick<MouseEvent, "button" | "metaKey" | "ctrlKey" | "altKey">, platform: Platform): boolean {
  if (event.altKey) return false;
  if (event.button === 1) return true;
  return event.button === 0 && (platform === "mac" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey);
}

/** The route an in-app link goes to, from the click's path (shadow roots included); null for any other click. */
function linkRoute(event: Event): Route | null {
  for (const node of event.composedPath()) {
    if (!(node instanceof HTMLAnchorElement)) continue;
    const href = node.getAttribute("href");
    return !href?.startsWith("#/") ? null : parseHash(href);
  }
  return null;
}

function historyTab(): string | null {
  const state: unknown = window.history.state;
  if (typeof state !== "object" || state === null) return null;
  const tab = (state as Record<string, unknown>)[HISTORY_TAB];
  return typeof tab === "string" ? tab : null;
}

const addressRoute = () => parseHash(window.location.hash) ?? DEFAULT_ROUTE;

/**
 * The layout at start: the stored one, its active tab showing the address when the address names a
 * place (R-3.6.108, R-3.6.110). One tab alone is not restored: the app opens on Today, or on the
 * place the address names, as it always has (R-3.6.2). On a phone (`phone`, below 768 px) an
 * address that names no place is Today's: the phone opens on Today, in the kept layout's active
 * tab, its other tabs kept (R-3.6.2, R-3.6.171).
 */
export function startLayout(stored: string | null, hash: string, tab: string | null, phone = false): { readonly layout: L.Layout; readonly restored: boolean } {
  const restored = L.parseLayout(stored);
  const named = parseHash(hash) ?? (phone ? DEFAULT_ROUTE : null);
  if (restored === null || L.allTabs(restored).length < 2) return { layout: L.initialLayout(named ?? DEFAULT_ROUTE), restored: false };
  return { layout: named === null ? restored : L.fromAddress(restored, named, tab), restored: true };
}

/** An open tab as the one field lists it on a phone (R-3.6.111). */
export interface OpenTab {
  readonly id: string;
  readonly route: Route;
  readonly current: boolean;
}

export interface LayoutModel {
  readonly layout: L.Layout;
  /** The active tab's route: the address. */
  readonly route: Route;
  /** How many tabs are open, in all panes. */
  readonly tabCount: number;
  /** How many tabs the active pane has. */
  readonly paneTabs: number;
  readonly split: boolean;
  readonly openTabs: readonly OpenTab[];
  /** Closes the active tab. */
  readonly closeActive: () => void;
  /** Moves the active tab to the other pane. */
  readonly moveActive: () => void;
  readonly narrow: boolean;
  /** Whether the window has room for two panes. */
  readonly room: boolean;
  readonly actions: LayoutActions;
  readonly activate: (tab: string) => void;
  readonly close: (tab: string) => void;
  readonly cycle: (step: 1 | -1) => void;
  readonly move: (tab: string, index?: number) => void;
  readonly toggleSplit: () => void;
  readonly focusPane: (pane: string) => void;
  readonly setDivider: (share: number) => void;
  readonly remember: (tab: string, hash: string, line: number) => void;
}

/** The app's layout: in the shell, once. */
export function useLayoutModel({ core, vaults, platform }: { readonly core: CoreApi; readonly vaults: readonly VaultSummary[] | null; readonly platform: Platform }): LayoutModel {
  const [start] = useState(() => startLayout(readDeviceSetting(LAYOUT_KEY), window.location.hash, historyTab(), window.matchMedia(NARROW_QUERY).matches));
  const [layout, setLayout] = useState(start.layout);
  const narrow = useMedia(NARROW_QUERY);
  const room = useMedia(SPLIT_QUERY) && !narrow;
  const roomRef = useRef(room);
  useEffect(() => {
    roomRef.current = room;
  }, [room]);

  // Kept on the device as it changes (R-3.6.108).
  useEffect(() => {
    writeDeviceSetting(LAYOUT_KEY, L.serializeLayout(layout));
  }, [layout]);

  // The address follows the active tab: a move that changed it is an entry in the window's
  // history, marked with its tab, so Back can find that tab again (R-3.6.110). The first sync
  // replaces the entry the app was opened at.
  const first = useRef(true);
  const tab = L.activeTab(layout);
  const want = formatHash(tab.route);
  useLayoutEffect(() => {
    const replace = first.current;
    first.current = false;
    if (formatHash(addressRoute()) !== want) {
      const state = { [HISTORY_TAB]: tab.id };
      if (replace) window.history.replaceState(state, "", want);
      else window.history.pushState(state, "", want);
      window.dispatchEvent(new Event(ROUTE_REPLACED));
    } else if (historyTab() !== tab.id) {
      const previous: unknown = window.history.state;
      window.history.replaceState({ ...(typeof previous === "object" && previous !== null ? previous : {}), [HISTORY_TAB]: tab.id }, "");
    }
  }, [want, tab.id]);

  // A link followed, Back or Forward, an address typed: shown in the tab the entry was made for
  // when it is still open, else in the active tab.
  useEffect(() => {
    const onAddress = () => {
      const route = addressRoute();
      const owner = historyTab();
      setLayout((current) => L.fromAddress(current, route, owner));
    };
    window.addEventListener("hashchange", onAddress);
    window.addEventListener(ROUTE_REPLACED, onAddress);
    return () => {
      window.removeEventListener("hashchange", onAddress);
      window.removeEventListener(ROUTE_REPLACED, onAddress);
    };
  }, []);

  // Mod+click or a middle click on a link to a place opens it in a new tab (R-3.6.107).
  useEffect(() => {
    const onClick = (event: MouseEvent) => {
      if (event.defaultPrevented || !wantsNewTab(event, platform)) return;
      const route = linkRoute(event);
      if (route === null) return;
      event.preventDefault();
      setLayout((current) => L.openTab(current, route));
    };
    document.addEventListener("click", onClick);
    document.addEventListener("auxclick", onClick);
    return () => {
      document.removeEventListener("click", onClick);
      document.removeEventListener("auxclick", onClick);
    };
  }, [platform]);

  // A restored tab whose vault is no longer open, or whose note is gone, is dropped (R-3.6.108):
  // checked once, when the vaults are known.
  const checked = useRef(!start.restored);
  useEffect(() => {
    if (checked.current || vaults === null || vaults.length === 0) return;
    checked.current = true;
    const open = new Set(vaults.map((v) => v.id as string));
    const first: string = vaults[0]?.id ?? "";
    const vaultOf = (route: Route): string => ("vault" in route ? route.vault : undefined) ?? first;
    const notes = L.allTabs(start.layout)
      .map(({ tab: t }) => t.route)
      .filter((r): r is Route & { readonly section: "notes"; readonly path: string } => r.section === "notes" && r.path !== undefined && isNotePath(r.path) && open.has(vaultOf(r)));
    void Promise.all(
      notes.map((r) =>
        core.readNote(vaultOf(r) as VaultId, r.path as NotePath).then(
          () => null,
          (raw: unknown) => (toCoreError(raw).code === "notFound" ? formatHash(r) : null),
        ),
      ),
    ).then((answers) => {
      const gone = new Set(answers.filter((a): a is string => a !== null));
      setLayout((current) => L.dropTabs(current, (r) => !open.has(vaultOf(r)) || gone.has(formatHash(r))));
    });
  }, [core, vaults, start]);

  const actions = useMemo<LayoutActions>(
    () => ({
      openTab: (route) => {
        setLayout((current) => L.openTab(current, route));
      },
      openBeside: (route) => {
        setLayout((current) => L.openBeside(current, route, roomRef.current));
      },
      retarget: (change) => {
        setLayout((current) => L.retarget(current, change));
      },
    }),
    [],
  );
  const activate = useCallback((id: string) => {
    setLayout((current) => L.activateTab(current, id));
  }, []);
  const close = useCallback((id: string) => {
    setLayout((current) => L.closeTab(current, id));
  }, []);
  const cycle = useCallback((step: 1 | -1) => {
    setLayout((current) => L.cycleTab(current, step));
  }, []);
  const move = useCallback((id: string, index?: number) => {
    setLayout((current) => L.moveTab(current, id, roomRef.current, index));
  }, []);
  const toggleSplit = useCallback(() => {
    setLayout((current) => L.toggleSplit(current, roomRef.current));
  }, []);
  const focusPane = useCallback((id: string) => {
    setLayout((current) => L.focusPane(current, id));
  }, []);
  const setDivider = useCallback((share: number) => {
    setLayout((current) => L.setDivider(current, share));
  }, []);
  const remember = useCallback((id: string, hash: string, line: number) => {
    setLayout((current) => L.rememberLine(current, id, hash, line));
  }, []);
  const closeActive = useCallback(() => {
    setLayout((current) => L.closeTab(current, L.activeTab(current).id));
  }, []);
  const moveActive = useCallback(() => {
    setLayout((current) => L.moveTab(current, L.activeTab(current).id, roomRef.current));
  }, []);
  const derived = useMemo(() => {
    const shown = L.activeTab(layout);
    const all = L.allTabs(layout);
    return {
      route: shown.route,
      tabCount: all.length,
      paneTabs: L.activePane(layout).tabs.length,
      split: layout.panes.length > 1,
      openTabs: all.map(({ tab: t }) => ({ id: t.id, route: t.route, current: t.id === shown.id })),
    };
  }, [layout]);
  return { layout, ...derived, narrow, room, actions, activate, close, cycle, move, toggleSplit, focusPane, setDivider, remember, closeActive, moveActive };
}

/**
 * F6 and Shift+F6 move the focus between the sidebar and the panes (R-3.6.107), as in browsers and
 * desktop apps: the sidebar's shown tab, then each pane (or the one main area), round the ends.
 * Not while a modal dialog is open: its focus stays inside it.
 */
export function useRegionKeys(): void {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "F6" || event.altKey || event.ctrlKey || event.metaKey || event.defaultPrevented) return;
      // A modal dialog keeps the focus inside it (WCAG 2.4.3): nothing behind it is reached.
      if (document.querySelector('[aria-modal="true"]') !== null) return;
      const panes = [...document.querySelectorAll<HTMLElement>("[data-pane]")];
      const main = document.getElementById("main");
      const sidebar = document.getElementById("sidebar");
      const regions = [sidebar, ...(panes.length > 0 ? panes : [main])].filter((r): r is HTMLElement => r !== null);
      if (regions.length < 2) return;
      const at = regions.findIndex((r) => r.contains(document.activeElement));
      const next = regions[(at + (event.shiftKey ? -1 : 1) + regions.length) % regions.length];
      if (next === undefined) return;
      event.preventDefault();
      const target = next === sidebar ? (next.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]') ?? next) : next;
      target.focus();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);
}
