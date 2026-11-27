import type { VaultSummary } from "../core/types";
import { useT } from "../i18n/useT";
import { formatHash, type Route } from "../routing/routes";
import { PRODUCT_NAME } from "../product";
import { SidebarNotes, SidebarProjects } from "./notes/SidebarSections";
import { SIDEBAR_ITEMS, SIDEBAR_LABELS, type SidebarItem } from "./sidebar";
import { SyncStatusIndicator } from "./SyncStatusIndicator";

/** A shortcut as shown (`Ctrl+K`) and as announced (`aria-keyshortcuts`). */
export interface ShortcutLabel {
  readonly label: string;
  readonly aria: string;
}

function Icon({ item }: { readonly item: SidebarItem }) {
  // Simple line icons, drawn inline so nothing is fetched from elsewhere (E7).
  const paths: Record<SidebarItem, string> = {
    capture: "M12 5v14M5 12h14",
    inbox: "M4 13l2-8h12l2 8M4 13v6h16v-6M4 13h5l1 2h4l1-2h5",
    today: "M5 6h14v14H5zM5 10h14M9 3v4M15 3v4",
    upcoming: "M4 12h13M13 7l5 5-5 5",
    views: "M4 6h16M7 12h10M10 18h4",
    projects: "M4 7h6l2 2h8v10H4z",
    notes: "M6 3h9l4 4v14H6zM9 12h7M9 16h7",
    changes: "M12 7v5l3 3M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z",
  };
  return (
    <svg className="nav__icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={paths[item]} />
    </svg>
  );
}

export function Sidebar({
  route,
  vault,
  open,
  paletteShortcut,
  captureShortcut,
  onCapture,
  onPalette,
  onNavigate,
  unreviewed,
  conflicts,
  unavailable,
}: {
  readonly route: Route;
  readonly vault: VaultSummary | null;
  /** On narrow screens the sidebar is a drawer. */
  readonly open: boolean;
  readonly paletteShortcut: ShortcutLabel;
  readonly captureShortcut: ShortcutLabel;
  readonly onCapture: () => void;
  readonly onPalette: () => void;
  readonly onNavigate: () => void;
  /** Review-mode changes not yet acknowledged (06: counts show on the Changes item). */
  readonly unreviewed: number;
  /** Open conflicts, for the global indicator (06 "Conflicts"). */
  readonly conflicts: number;
  /** Remembered vaults that couldn't be reached (R-3.6.33); Settings lists them. */
  readonly unavailable: number;
}) {
  const t = useT();

  return (
    <aside className={`sidebar${open ? " sidebar--open" : ""}`} id="sidebar">
      <div className="sidebar__brand">
        <span className="sidebar__product">{PRODUCT_NAME}</span>
        {vault !== null && <span className="sidebar__vault">{vault.name}</span>}
      </div>
      <button type="button" className="sidebar__palette" aria-keyshortcuts={paletteShortcut.aria} onClick={onPalette}>
        <span>{t("palette.title")}</span>
        <kbd className="kbd" aria-hidden="true">
          {paletteShortcut.label}
        </kbd>
      </button>
      <nav aria-label={t("nav.label")}>
        <ul className="nav">
          {SIDEBAR_ITEMS.map((item) =>
            item === "capture" ? (
              <li key={item}>
                <button type="button" className="nav__item nav__item--capture" aria-keyshortcuts={captureShortcut.aria} onClick={onCapture}>
                  <Icon item={item} />
                  <span>{t(SIDEBAR_LABELS[item])}</span>
                  <kbd className="kbd kbd--quiet" aria-hidden="true">
                    {captureShortcut.label}
                  </kbd>
                </button>
              </li>
            ) : (
              <li key={item}>
                <a
                  className="nav__item"
                  href={formatHash({ section: item })}
                  aria-current={route.section === item ? "page" : undefined}
                  onClick={onNavigate}
                >
                  <Icon item={item} />
                  <span>{t(SIDEBAR_LABELS[item])}</span>
                  {item === "changes" && unreviewed > 0 && (
                    <span className="badge badge--count" aria-label={t("changes.unreviewedCount", { count: unreviewed })}>
                      {unreviewed}
                    </span>
                  )}
                </a>
                {/* Below Projects and Notes: the project folders and the notes tree (06 "Notes tree"). */}
                {vault !== null && item === "projects" && <SidebarProjects route={route} onNavigate={onNavigate} />}
                {vault !== null && item === "notes" && <SidebarNotes route={route} onNavigate={onNavigate} />}
              </li>
            ),
          )}
        </ul>
      </nav>
      <div className="sidebar__footer">
        <SyncStatusIndicator />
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
        <a className="sidebar__settings" href={formatHash({ section: "settings" })} aria-current={route.section === "settings" ? "page" : undefined} onClick={onNavigate}>
          <svg className="nav__icon" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19 12l2-1-1-3-2 .2-1.4-1.4L17 5l-3-1-1 2h-2L10 4 7 5l.2 2L5.8 8.4 4 8l-1 3 2 1v1l-2 1 1 3 2-.2 1.4 1.4L7 19l3 1 1-2h2l1 2 3-1-.2-2 1.4-1.4 2 .4 1-3-2-1z" />
          </svg>
          {t("settings.title")}
        </a>
      </div>
    </aside>
  );
}
