// SPDX-License-Identifier: AGPL-3.0-or-later
import type { VaultSummary } from "../core/types";
import { useT } from "../i18n/useT";
import { formatHash, type Route } from "../routing/routes";
import { PRODUCT_NAME } from "../product";
import { useId, useRef, type KeyboardEvent } from "react";
import { SidebarNotes, SidebarProjects } from "./notes/SidebarSections";
import { SIDEBAR_ITEMS, SIDEBAR_LABELS, SIDEBAR_TAB_LABELS, SIDEBAR_TABS, type SidebarItem, type SidebarTab } from "./sidebarItems";
import { SyncStatusIndicator } from "./SyncStatusIndicator";
import { AgentGlyph } from "./agents/AgentMark";
import { VaultMenu } from "./VaultMenu";
import { useAppState } from "./AppState";
import { usePlaceItems, useItemMenu } from "./ui/contextMenu";

/** A shortcut as shown (`Ctrl+K`) and as announced (`aria-keyshortcuts`). */
export interface ShortcutLabel {
  readonly label: string;
  readonly aria: string;
}

/** A place's line icon, as the sidebar and the phone's bottom bar (R-3.6.171) draw it. */
export function PlaceIcon({ item }: { readonly item: SidebarItem | "changes" | "insights" }) {
  // The agent mark is the one drawn everywhere (R-3.6.68).
  if (item === "agents") return <AgentGlyph className="nav__icon" />;
  // Simple line icons, drawn inline so nothing is fetched from elsewhere (E7).
  const paths: Record<Exclude<SidebarItem, "agents"> | "changes" | "insights", string> = {
    capture: "M12 5v14M5 12h14",
    inbox: "M4 13l2-8h12l2 8M4 13v6h16v-6M4 13h5l1 2h4l1-2h5",
    today: "M5 6h14v14H5zM5 10h14M9 3v4M15 3v4",
    upcoming: "M4 12h13M13 7l5 5-5 5",
    views: "M4 6h16M7 12h10M10 18h4",
    projects: "M4 7h6l2 2h8v10H4z",
    changes: "M12 7v5l3 3M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z",
    // Three linked nodes: the link graph.
    insights: "M5 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM12 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM19 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM6 15.5l4.8-6.8M13.2 8.7l4.8 6.8M7 17h10",
  };
  return (
    <svg className="nav__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={paths[item]} />
    </svg>
  );
}

/** Tasks · Notes (R-3.6.1): the ARIA tabs pattern; the arrows, Home and End move between the tabs. */
function SidebarTabs({
  tab,
  onTab,
  panelId,
  shortcuts,
}: {
  readonly tab: SidebarTab;
  readonly onTab: (tab: SidebarTab) => void;
  readonly panelId: string;
  readonly shortcuts: Readonly<Record<SidebarTab, ShortcutLabel>>;
}) {
  const t = useT();
  const buttons = useRef(new Map<SidebarTab, HTMLButtonElement>());
  const onKeyDown = (event: KeyboardEvent) => {
    const at = SIDEBAR_TABS.indexOf(tab);
    const next =
      event.key === "ArrowRight" || event.key === "ArrowLeft"
        ? SIDEBAR_TABS[(at + 1) % SIDEBAR_TABS.length]
        : event.key === "Home"
          ? SIDEBAR_TABS[0]
          : event.key === "End"
            ? SIDEBAR_TABS[SIDEBAR_TABS.length - 1]
            : undefined;
    if (next === undefined) return;
    event.preventDefault();
    onTab(next);
    buttons.current.get(next)?.focus();
  };
  return (
    <div className="sidebar__tabs" role="tablist" aria-label={t("sidebar.tabs")} onKeyDown={onKeyDown}>
      {SIDEBAR_TABS.map((option) => (
        <button
          key={option}
          ref={(element) => {
            if (element === null) buttons.current.delete(option);
            else buttons.current.set(option, element);
          }}
          type="button"
          role="tab"
          id={`${panelId}-${option}`}
          className="sidebar__tab"
          aria-selected={tab === option}
          aria-controls={panelId}
          aria-keyshortcuts={shortcuts[option].aria}
          title={shortcuts[option].label}
          tabIndex={tab === option ? 0 : -1}
          onClick={() => {
            onTab(option);
          }}
        >
          <span>{t(SIDEBAR_TAB_LABELS[option])}</span>
          <span className="sidebar__tab-reserve" aria-hidden="true">
            {t(SIDEBAR_TAB_LABELS[option])}
          </span>
        </button>
      ))}
    </div>
  );
}

export function Sidebar({
  route,
  vault,
  open,
  tab,
  onTab,
  paletteShortcut,
  captureShortcut,
  tabShortcuts,
  onCapture,
  onPalette,
  onNavigate,
  unreviewed,
  waiting,
  conflicts,
  unavailable,
  vaultMenu,
  onVaultMenu,
  vaultMenuShortcut,
}: {
  readonly route: Route;
  readonly vault: VaultSummary | null;
  /** On narrow screens the sidebar is a drawer. */
  readonly open: boolean;
  /** The tab shown: Tasks or Notes (R-3.6.1). */
  readonly tab: SidebarTab;
  readonly onTab: (tab: SidebarTab) => void;
  readonly paletteShortcut: ShortcutLabel;
  readonly captureShortcut: ShortcutLabel;
  readonly tabShortcuts: Readonly<Record<SidebarTab, ShortcutLabel>>;
  readonly onCapture: () => void;
  readonly onPalette: () => void;
  readonly onNavigate: () => void;
  /** Review-mode changes not yet acknowledged (06: counts show on the Changes item). */
  readonly unreviewed: number;
  /** Decisions agents' tasks wait on a person for (R-3.6.82): the Agents item's badge. */
  readonly waiting: number;
  /** Open conflicts, for the global indicator (06 "Conflicts"). */
  readonly conflicts: number;
  /** Remembered vaults that couldn't be reached (R-3.6.33); Settings lists them. */
  readonly unavailable: number;
  /** The vault menu is open (R-3.6.149): its button, or Mod+Shift+O. */
  readonly vaultMenu: boolean;
  readonly onVaultMenu: (open: boolean) => void;
  readonly vaultMenuShortcut: ShortcutLabel;
}) {
  const t = useT();
  const panelId = useId();
  // The open vaults, so a closed vault's last sync state leaves the indicator (R-3.4.35).
  const { vaults } = useAppState();
  // Right-click on a place, or the menu key on it: Open, Open in new tab, Open to the side (R-3.6.148).
  const places = useItemMenu();
  const placeItems = usePlaceItems();
  const place = (to: Route, name: string) => places.bind(t("context.placeActions", { name }), () => placeItems(to, onNavigate));

  return (
    <aside className={`sidebar${open ? " sidebar--open" : ""}`} id="sidebar">
      <div className="sidebar__brand">
        <span className="sidebar__product">{PRODUCT_NAME}</span>
        <VaultMenu route={route} open={vaultMenu} onOpenChange={onVaultMenu} shortcut={vaultMenuShortcut} />
      </div>
      {/* The one field, "Search or type a command" (R-3.6.3, R-3.6.54): it opens the field's
          dialog, where the typing goes. Its shortcut is its tooltip, as the tabs' are: beside the
          label it would cut the label short in the sidebar's width. */}
      <button
        type="button"
        className="sidebar__palette"
        aria-keyshortcuts={paletteShortcut.aria}
        aria-haspopup="dialog"
        title={paletteShortcut.label}
        onClick={onPalette}
      >
        <svg className="sidebar__palette-icon" viewBox="0 0 24 24" aria-hidden="true">
          <path d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4" />
        </svg>
        <span className="sidebar__palette-text">{t("palette.title")}</span>
      </button>
      <SidebarTabs tab={tab} onTab={onTab} panelId={panelId} shortcuts={tabShortcuts} />
      <div className="sidebar__panel" id={panelId} role="tabpanel" aria-labelledby={`${panelId}-${tab}`}>
        {tab === "tasks" ? (
          <nav aria-label={t("nav.label")}>
            <ul className="nav">
              {SIDEBAR_ITEMS.map((item) =>
                item === "capture" ? (
                  <li key={item}>
                    <button type="button" className="nav__item nav__item--capture" aria-keyshortcuts={captureShortcut.aria} onClick={onCapture}>
                      <PlaceIcon item={item} />
                      <span>{t(SIDEBAR_LABELS[item])}</span>
                      <kbd className="kbd kbd--quiet" aria-hidden="true">
                        {captureShortcut.label}
                      </kbd>
                    </button>
                  </li>
                ) : item === "projects" ? (
                  // Projects with its "+" beside it and the project folders below (06 "Projects").
                  <li key={item}>{<SidebarProjects route={route} onNavigate={onNavigate} icon={<PlaceIcon item={item} />} />}</li>
                ) : (
                  <li key={item}>
                    <a
                      className="nav__item"
                      href={formatHash({ section: item })}
                      aria-current={route.section === item ? "page" : undefined}
                      onClick={onNavigate}
                      {...place({ section: item }, t(SIDEBAR_LABELS[item]))}
                    >
                      <PlaceIcon item={item} />
                      <span>{t(SIDEBAR_LABELS[item])}</span>
                      {item === "agents" && waiting > 0 && (
                        <span className="badge badge--count" aria-label={t("agentsPage.waitingBadge", { count: waiting })}>
                          {waiting}
                        </span>
                      )}
                    </a>
                  </li>
                ),
              )}
            </ul>
          </nav>
        ) : (
          vault !== null && <SidebarNotes route={route} onNavigate={onNavigate} />
        )}
      </div>
      <div className="sidebar__footer">
        <a
          className="nav__item"
          href={formatHash({ section: "changes" })}
          aria-current={route.section === "changes" ? "page" : undefined}
          onClick={onNavigate}
          {...place({ section: "changes" }, t(SIDEBAR_LABELS.changes))}
        >
          <PlaceIcon item="changes" />
          <span>{t(SIDEBAR_LABELS.changes)}</span>
          {unreviewed > 0 && (
            <span className="badge badge--count" aria-label={t("changes.unreviewedCount", { count: unreviewed })}>
              {unreviewed}
            </span>
          )}
        </a>
        {/* Insights (R-3.6.127): the graph, note health and stats, for notes and tasks alike. */}
        <a
          className="nav__item"
          href={formatHash({ section: "insights" })}
          aria-current={route.section === "insights" ? "page" : undefined}
          onClick={onNavigate}
          {...place({ section: "insights" }, t(SIDEBAR_LABELS.insights))}
        >
          <PlaceIcon item="insights" />
          <span>{t(SIDEBAR_LABELS.insights)}</span>
        </a>
        <SyncStatusIndicator vaults={vaults ?? null} onNavigate={onNavigate} />
        {conflicts > 0 && (
          <a className="conflict-indicator" href={formatHash({ section: "conflicts" })} onClick={onNavigate}>
            <span className="conflict-indicator__dot" aria-hidden="true" />
            {t("conflict.indicator", { count: conflicts })}
          </a>
        )}
        {unavailable > 0 && (
          <a className="conflict-indicator" href={formatHash({ section: "settings" })} onClick={onNavigate}>
            <span className="conflict-indicator__dot" aria-hidden="true" />
            {t("vault.unavailableIndicator", { count: unavailable })}
          </a>
        )}
        <a
          className="sidebar__settings"
          href={formatHash({ section: "settings" })}
          aria-current={route.section === "settings" ? "page" : undefined}
          onClick={onNavigate}
          {...place({ section: "settings" }, t("settings.title"))}
        >
          <svg className="nav__icon" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19 12l2-1-1-3-2 .2-1.4-1.4L17 5l-3-1-1 2h-2L10 4 7 5l.2 2L5.8 8.4 4 8l-1 3 2 1v1l-2 1 1 3 2-.2 1.4 1.4L7 19l3 1 1-2h2l1 2 3-1-.2-2 1.4-1.4 2 .4 1-3-2-1z" />
          </svg>
          {t("settings.title")}
        </a>
      </div>
      {places.menu}
    </aside>
  );
}
