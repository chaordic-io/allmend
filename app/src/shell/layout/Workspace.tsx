// SPDX-License-Identifier: AGPL-3.0-or-later
// The main area's panes and tabs (R-3.6.107): one pane, or two side by side with a divider; each
// pane's tab strip (the WAI-ARIA tabs pattern, manual activation) shows once two tabs are open,
// and scrolls sideways when the tabs don't fit (no limit, §Q25); only the shown tab of each pane is drawn, so an inactive tab keeps no editor (R-3.6.109).
// Below 768 px only the active pane's shown tab is drawn, without a strip (R-3.6.111).
import { useEffect, useLayoutEffect, useMemo, useRef, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { setPrintPane } from "../print/printing";
import { Main } from "../views/Main";
import { useTabTitle } from "./tabTitle";
import * as L from "./layout";
import { MAIN_HEADING_ID, PaneProvider, type PaneInfo } from "./pane";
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

/** What a tab's place knows of its pane. */
function usePaneInfo(pane: string, index: number, active: boolean, tab: L.Tab, remember: LayoutModel["remember"]): PaneInfo {
  const hash = formatHash(tab.route);
  return useMemo(
    () => ({
      id: pane,
      headingId: index === 0 ? MAIN_HEADING_ID : `${MAIN_HEADING_ID}-${String(index + 1)}`,
      active,
      leave: (line: number) => {
        remember(tab.id, hash, line);
      },
    }),
    [pane, index, active, tab.id, hash, remember],
  );
}

/** A pane's shown tab, drawn. */
function TabContent({ pane, index, active, tab, remember }: { readonly pane: string; readonly index: number; readonly active: boolean; readonly tab: L.Tab; readonly remember: LayoutModel["remember"] }) {
  const info = usePaneInfo(pane, index, active, tab, remember);
  const route = shownRoute(tab);
  return (
    <PaneProvider value={info}>
      <Main key={`${tab.id}|${placeKey(route)}`} route={route} />
    </PaneProvider>
  );
}

function PaneView({ pane, index, model, strip, split }: { readonly pane: L.Pane; readonly index: number; readonly model: LayoutModel; readonly strip: boolean; readonly split: boolean }) {
  const t = useT();
  const tab = L.shownTab(pane);
  const active = model.layout.focus === pane.id;
  const name = t(index === 0 ? "pane.left" : "pane.right");
  const focus = () => {
    model.focusPane(pane.id);
  };
  const content = <TabContent pane={pane.id} index={index} active={active || !split} tab={tab} remember={model.remember} />;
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

/** The divider between two panes: a separator the arrows, Home and End move, and the pointer drags. */
function Divider({ model, container }: { readonly model: LayoutModel; readonly container: React.RefObject<HTMLDivElement | null> }) {
  const t = useT();
  const share = model.layout.divider;
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const next =
      event.key === "ArrowLeft"
        ? share - L.DIVIDER_STEP
        : event.key === "ArrowRight"
          ? share + L.DIVIDER_STEP
          : event.key === "Home"
            ? L.DIVIDER_MIN
            : event.key === "End"
              ? L.DIVIDER_MAX
              : null;
    if (next === null) return;
    event.preventDefault();
    model.setDivider(next);
  };
  // A drag moves the columns and the separator's value on the elements themselves, and commits
  // the share to the layout (so to the device) once, when the pointer is let go: a move re-renders
  // nothing and writes nothing (R-3.6.49).
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const divider = event.currentTarget;
    let dragged: number | null = null;
    const move = (e: PointerEvent) => {
      const workspace = container.current;
      const box = workspace?.getBoundingClientRect();
      if (workspace === null || box === undefined || box.width <= 0) return;
      dragged = L.clampDivider((e.clientX - box.left) / box.width);
      workspace.style.gridTemplateColumns = gridColumns(dragged);
      divider.setAttribute("aria-valuenow", String(Math.round(dragged * 100)));
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (dragged !== null) model.setDivider(dragged);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  return (
    <div
      className="pane-divider"
      role="separator"
      aria-orientation="vertical"
      aria-label={t("pane.resize")}
      aria-valuemin={Math.round(L.DIVIDER_MIN * 100)}
      aria-valuemax={Math.round(L.DIVIDER_MAX * 100)}
      aria-valuenow={Math.round(share * 100)}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onPointerDown={onPointerDown}
    />
  );
}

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
        ...(index === 1 ? [<Divider key="divider" model={model} container={container} />] : []),
        <PaneView key={pane.id} pane={pane} index={narrow ? 0 : index} model={model} strip={strip} split={split} />,
      ])}
    </div>
  );
}
