// SPDX-License-Identifier: AGPL-3.0-or-later
// The main area's panes and tabs (R-3.6.107): one pane, or two side by side with a divider; each
// pane's tab strip (the WAI-ARIA tabs pattern, manual activation) shows once two tabs are open,
// and scrolls sideways when the tabs don't fit (no limit, §Q25); the shown tab of each pane is drawn, and the last ones shown before it kept drawn, hidden (keptTabs, R-3.6.109).
// Below 768 px only the active pane's shown tab is drawn, without a strip (R-3.6.111).
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { setPrintPane } from "../print/printing";
import { Main } from "../views/Main";
import { useTabTitle } from "./tabTitle";
import * as L from "./layout";
import { MAIN_HEADING_ID, PaneProvider, type PaneInfo } from "./pane";
import { ResizeHandle } from "./ResizeHandle";
import type { LayoutModel } from "./useLayout";

/** The MIME type a dragged tab carries, to the other pane's strip. */
const TAB_DRAG = "application/x-allmend-tab";

/** The place a tab draws: its route, at the line its note was left at (R-3.6.107). */
function shownRoute(tab: L.Tab): Route {
  const { route, line } = tab;
  return route.section === "notes" && route.path !== undefined && route.line === undefined && line !== undefined ? { ...route, line } : route;
}

/** A place's own key, as the one main area has always keyed it: a new place is drawn afresh. */
function placeKey(route: Route): string {
  return `${route.section}:${"path" in route ? (route.path ?? "") : ""}:${"key" in route ? (route.key ?? "") : ""}`;
}

const tabDomId = (tab: string) => `tab-${tab}`;
const panelDomId = (pane: string) => `panel-${pane}`;

function TabItem({
  tab,
  pane,
  selected,
  onActivate,
  onClose,
}: {
  readonly tab: L.Tab;
  readonly pane: string;
  readonly selected: boolean;
  readonly onActivate: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const title = useTabTitle(tab.route);
  return (
    <div className={`tabstrip__item${selected ? " tabstrip__item--selected" : ""}`} role="presentation">
      <button
        type="button"
        role="tab"
        id={tabDomId(tab.id)}
        className="tabstrip__tab"
        data-tab={tab.id}
        aria-selected={selected}
        aria-controls={selected ? panelDomId(pane) : undefined}
        tabIndex={selected ? 0 : -1}
        title={title}
        draggable
        onDragStart={(event) => {
          event.dataTransfer.effectAllowed = "move";
          event.dataTransfer.setData(TAB_DRAG, tab.id);
        }}
        onClick={onActivate}
        onAuxClick={(event) => {
          // A middle click closes the tab, as in browsers.
          if (event.button !== 1) return;
          event.preventDefault();
          onClose();
        }}
      >
        {title}
      </button>
      {/* For the pointer: Delete closes the focused tab from the keyboard. */}
      <button type="button" className="tabstrip__close" tabIndex={-1} aria-label={t("tabs.close", { title })} title={t("tabs.close", { title })} onClick={onClose}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M7 7l10 10M17 7L7 17" />
        </svg>
      </button>
    </div>
  );
}

/** A pane's tab strip: arrows, Home and End move between the tabs, Enter or Space shows one, Delete closes it. */
function TabStrip({ pane, label, model }: { readonly pane: L.Pane; readonly label: string; readonly model: LayoutModel }) {
  const list = useRef<HTMLDivElement>(null);
  /** The tab at this index takes the focus once the strip has drawn (after Delete). */
  const focusAt = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (focusAt.current === null || list.current === null) return;
    const tabs = list.current.querySelectorAll<HTMLElement>("[role=tab]");
    tabs[Math.min(focusAt.current, tabs.length - 1)]?.focus();
    focusAt.current = null;
  });
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = [...(list.current?.querySelectorAll<HTMLElement>("[role=tab]") ?? [])];
    const at = tabs.findIndex((el) => el === document.activeElement);
    if (at < 0) return;
    const next =
      event.key === "ArrowRight" ? (at + 1) % tabs.length : event.key === "ArrowLeft" ? (at - 1 + tabs.length) % tabs.length : event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : null;
    if (next !== null) {
      event.preventDefault();
      tabs[next]?.focus();
      return;
    }
    const id = tabs[at]?.dataset["tab"];
    if (event.key === "Delete" && id !== undefined) {
      event.preventDefault();
      focusAt.current = at;
      model.close(id);
    }
  };
  return (
    <div
      className="tabstrip"
      onDragOver={(event) => {
        if (!Array.from(event.dataTransfer.types).includes(TAB_DRAG)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
      }}
      onDrop={(event) => {
        const id = event.dataTransfer.getData(TAB_DRAG);
        if (id === "" || pane.tabs.some((tab) => tab.id === id)) return;
        event.preventDefault();
        model.move(id);
      }}
    >
      <div ref={list} className="tabstrip__list" role="tablist" aria-label={label} onKeyDown={onKeyDown}>
        {pane.tabs.map((tab) => (
          <TabItem
            key={tab.id}
            tab={tab}
            pane={pane.id}
            selected={tab.id === pane.active}
            onActivate={() => {
              model.activate(tab.id);
            }}
            onClose={() => {
              model.close(tab.id);
            }}
          />
        ))}
      </div>
    </div>
  );
}

/**
 * How many tabs a pane keeps drawn: the shown one and the ones shown last before it, hidden, so
 * going back to one shows it at once, its editor as it was (R-3.6.154; step 12k, the owner's
 * question 7 taken as recommended: assumed 2026-12-04, not confirmed; decision
 * 2026-12-04-step-12k-owner-questions-taken-as-recommended). Four: with three 2,000-line notes and
 * the tables note kept beside the shown one, the desktop web process's resident memory grew by up
 * to about 90 MB (954 MB before, 1,040 MB after; perf.e2e.ts measures it, 2026-12-04).
 * To go back to drawing the shown tab only: 1. A test of a tab whose editor goes sets 1 (`keptTabs.count`).
 */
export const keptTabs = { count: 4 };

/** What a tab's place knows of its pane; a kept, hidden tab is never the active pane, never printed, and has its own heading id. */
function usePaneInfo(pane: string, index: number, active: boolean, tab: L.Tab, remember: LayoutModel["remember"], shown: boolean): PaneInfo {
  const hash = formatHash(tab.route);
  return useMemo(
    () => ({
      id: shown ? pane : `${pane}~kept~${tab.id}`,
      headingId: `${index === 0 ? MAIN_HEADING_ID : `${MAIN_HEADING_ID}-${String(index + 1)}`}${shown ? "" : `-kept-${tab.id}`}`,
      active: shown && active,
      shown,
      leave: (line: number) => {
        remember(tab.id, hash, line);
      },
    }),
    [pane, index, active, tab.id, hash, remember, shown],
  );
}

/** A pane's tab, drawn: the shown one, or a kept one hidden. */
function TabContent({
  pane,
  index,
  active,
  tab,
  remember,
  shown = true,
}: {
  readonly pane: string;
  readonly index: number;
  readonly active: boolean;
  readonly tab: L.Tab;
  readonly remember: LayoutModel["remember"];
  readonly shown?: boolean;
}) {
  const info = usePaneInfo(pane, index, active, tab, remember, shown);
  const route = shownRoute(tab);
  return (
    <PaneProvider value={info}>
      <Main key={`${tab.id}|${placeKey(route)}`} route={route} />
    </PaneProvider>
  );
}

/** The element the shown pages scroll in (Shell's `<main>`); the panes of a split share it. */
function scroller(): HTMLElement | null {
  return document.getElementById("main");
}

/**
 * Each kept tab's scroll (R-3.6.109): where the page was scrolled while the tab was shown, put
 * back when it is shown again, as its cursor and undo history are; the tabs share one scroller,
 * which a shorter page shown meanwhile scrolls back. A tab drawn afresh scrolls as its page says
 * (a note to its line).
 */
function useKeptScroll(shown: string, kept: readonly string[], split: boolean): void {
  const scrolls = useRef(new Map<string, number>());
  const current = useRef(shown);
  useEffect(() => {
    // In a split both panes share the one scroller: it is neither pane's own, so no pane records
    // it or moves it (a tab switched in one pane never moves the other's reading position).
    if (split) {
      scrolls.current.clear();
      return;
    }
    const main = scroller();
    if (main === null) return;
    // The tab shown as the split joins (or as the pane first draws) is read where it is now,
    // though it may not scroll again before another tab is shown.
    scrolls.current.set(current.current, main.scrollTop);
    const onScroll = () => {
      scrolls.current.set(current.current, main.scrollTop);
    };
    main.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      main.removeEventListener("scroll", onScroll);
    };
  }, [split]);
  const keptKey = kept.join(" ");
  // The tabs kept before this render: one of them shown again comes back where it was.
  const wasKept = useRef(new Set([shown]));
  useLayoutEffect(() => {
    // A tab no longer kept is drawn afresh when shown again.
    const keep = new Set(keptKey.split(" "));
    const before = wasKept.current;
    wasKept.current = keep;
    for (const id of scrolls.current.keys()) if (!keep.has(id)) scrolls.current.delete(id);
    if (current.current === shown) return;
    current.current = shown;
    const main = scroller();
    if (split || main === null || !before.has(shown)) return;
    // A kept tab never scrolled while shown was at the top: the shared scroller still holds the
    // last tab's offset, so it goes back there.
    main.scrollTop = scrolls.current.get(shown) ?? 0;
  }, [shown, keptKey, split]);
}

function PaneView({ pane, index, model, strip, split }: { readonly pane: L.Pane; readonly index: number; readonly model: LayoutModel; readonly strip: boolean; readonly split: boolean }) {
  const t = useT();
  const tab = L.shownTab(pane);
  const active = model.layout.focus === pane.id;
  const name = t(index === 0 ? "pane.left" : "pane.right");
  const focus = () => {
    model.focusPane(pane.id);
  };
  // The tabs kept drawn (keptTabs): the shown one first, then the ones shown last, while they are open.
  const [recent, setRecent] = useState<readonly string[]>([tab.id]);
  const open = new Set(pane.tabs.map((t) => t.id));
  const kept = [tab.id, ...recent.filter((id) => id !== tab.id && open.has(id))].slice(0, keptTabs.count);
  if (kept.length !== recent.length || kept.some((id, i) => id !== recent[i])) setRecent(kept);
  useKeptScroll(tab.id, kept, split);
  const content = kept.map((id) => {
    const one = id === tab.id ? tab : pane.tabs.find((t) => t.id === id);
    if (one === undefined) return null;
    const shown = id === tab.id;
    return (
      // `display: contents` for the shown one: the page lays out as if its wrapper were not there.
      <div key={id} style={shown ? { display: "contents" } : { display: "none" }} hidden={!shown}>
        <TabContent pane={pane.id} index={index} active={active || !split} tab={one} remember={model.remember} shown={shown} />
      </div>
    );
  });
  // One element tree in every layout (strip or none, one pane or two), so a split, a join or the
  // strip coming and going never remounts the shown tab's editor: its cursor, scroll and undo
  // history stay (R-3.6.109). Only the attributes change.
  return (
    <div
      className={split ? `pane pane--split${active ? " pane--active" : ""}` : "pane"}
      role={split ? "region" : undefined}
      aria-label={split ? name : undefined}
      data-pane={split ? pane.id : undefined}
      tabIndex={split ? -1 : undefined}
      onFocusCapture={split ? focus : undefined}
      onPointerDownCapture={split ? focus : undefined}
    >
      {strip && <TabStrip pane={pane} label={split ? t(index === 0 ? "tabs.labelLeft" : "tabs.labelRight") : t("tabs.label")} model={model} />}
      <div className="pane__panel" role={strip ? "tabpanel" : undefined} id={strip ? panelDomId(pane.id) : undefined} aria-labelledby={strip ? tabDomId(tab.id) : undefined}>
        {content}
      </div>
    </div>
  );
}

/** The grid's columns for two panes, the left one taking `share` of the width. */
function gridColumns(share: number): string {
  return `minmax(0, ${String(share)}fr) auto minmax(0, ${String(1 - share)}fr)`;
}

/**
 * The divider between two panes (R-3.6.107), inside the workspace: the arrows (5 %), Home and End
 * move it, the pointer drags it, a double click centres it.
 */
function Divider({ model }: { readonly model: LayoutModel }) {
  const t = useT();
  return (
    <ResizeHandle
      className="pane-divider"
      label={t("pane.resize")}
      value={model.layout.divider}
      bounds={dividerBounds}
      step={L.DIVIDER_STEP}
      spoken={percent}
      measure={(divider) => divider.parentElement?.getBoundingClientRect() ?? null}
      fromPointer={(x, box) => (x - box.left) / box.width}
      preview={(share, divider) => {
        const workspace = divider.parentElement;
        if (workspace !== null) workspace.style.gridTemplateColumns = gridColumns(share);
      }}
      commit={model.setDivider}
      reset={() => {
        model.setDivider(0.5);
      }}
    />
  );
}

const dividerBounds = () => ({ min: L.DIVIDER_MIN, max: L.DIVIDER_MAX });
const percent = (share: number) => share * 100;

/** The panes, drawn: the main area's content once a vault is open. */
export function Workspace({ model }: { readonly model: LayoutModel }) {
  const { layout, narrow } = model;
  const container = useRef<HTMLDivElement>(null);
  const tabs = L.allTabs(layout).length;
  const split = !narrow && layout.panes.length > 1;
  const strip = !narrow && tabs > 1;
  // Print prints the active pane (R-3.6.52).
  useLayoutEffect(() => {
    setPrintPane(layout.focus);
  }, [layout.focus]);
  useEffect(
    () => () => {
      setPrintPane(null);
    },
    [],
  );
  // Opening a pane moves the focus into it, closing one back to the other (WCAG 2.4.3).
  const panes = layout.panes.map((p) => p.id).join(" ");
  const shownPanes = useRef(panes);
  useEffect(() => {
    if (shownPanes.current === panes) return;
    const added = panes.split(" ").length > shownPanes.current.split(" ").length;
    shownPanes.current = panes;
    const target = added ? container.current?.querySelector<HTMLElement>(`[data-pane="${layout.focus}"]`) : (container.current?.querySelector<HTMLElement>("[data-pane]") ?? document.getElementById("main"));
    target?.focus();
  }, [panes, layout.focus]);

  const [left, right] = layout.panes;
  if (left === undefined) return null;
  const shown = narrow ? [L.activePane(layout)] : split && right !== undefined ? [left, right] : [left];
  const share = layout.divider;
  // The same wrapper in every layout, each pane keyed by its id, so a pane's content is never
  // remounted when the other pane comes or goes (R-3.6.109).
  return (
    <div
      ref={container}
      className={split ? "workspace" : "workspace workspace--single"}
      style={split ? { gridTemplateColumns: gridColumns(share) } : undefined}
    >
      {shown.flatMap((pane, index) => [
        ...(index === 1 ? [<Divider key="divider" model={model} />] : []),
        <PaneView key={pane.id} pane={pane} index={narrow ? 0 : index} model={model} strip={strip} split={split} />,
      ])}
    </div>
  );
}
