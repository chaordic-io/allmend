// SPDX-License-Identifier: AGPL-3.0-or-later
// The phone's bottom bar (R-3.6.11, R-3.6.171; app-sync §3.19, §Q26 (a)): below 768 px the main
// places are one thumb's tap away at the screen's foot: Today, Upcoming and Inbox as places, Notes
// and More as the drawer on its Notes or Tasks tab (the notes tree; projects, views, Agents,
// Changes, Settings). Capture is the round button above the bar's right end, search the top
// bar's magnifying glass. Tablets (768 px and wider) keep the desktop layout and have no bar.
// More carries a count of what in the drawer needs attention: the decisions waiting on you and the
// open conflicts (A70, A161).
import { useT } from "../../i18n/useT";
import { formatHash, type Route } from "../../routing/routes";
import { PlaceIcon } from "../Sidebar";
import type { SidebarTab } from "../sidebarItems";

/** The bar's places, left to right: Today first, where a phone opens (R-3.6.2). */
export const BAR_PLACES = ["today", "upcoming", "inbox"] as const;

function DrawerIcon({ tab }: { readonly tab: SidebarTab }) {
  // Notes: a page with lines; More: three dots, the drawer's other places.
  const path = tab === "notes" ? "M6 3h9l3 3v15H6zM9 10h6M9 14h6M9 18h4" : "M5 12h.01M12 12h.01M19 12h.01";
  return (
    <svg className={`nav__icon${tab === "notes" ? "" : " phone-bar__dots"}`} viewBox="0 0 24 24" aria-hidden="true">
      <path d={path} />
    </svg>
  );
}

export function PhoneBar({
  route,
  drawer,
  tab,
  attention,
  onDrawer,
  onNavigate,
}: {
  readonly route: Route;
  /** Whether the drawer (the sidebar on a phone) is open. */
  readonly drawer: boolean;
  /** The sidebar's tab shown. */
  readonly tab: SidebarTab;
  /** What in the drawer needs attention: the Agents item's waiting decisions plus the open
   * conflicts, the very counts the drawer shows (the Shell computes them once for both). */
  readonly attention: number;
  /** Notes or More pressed: the drawer on that tab, or closed when it shows that tab already. */
  readonly onDrawer: (tab: SidebarTab) => void;
  /** A place chosen: the drawer closes. */
  readonly onNavigate: () => void;
}) {
  const t = useT();
  const onNotes = route.section === "notes" || route.section === "deleted";
  return (
    <nav className="phone-bar" aria-label={t("nav.bar")}>
      <ul className="phone-bar__items">
        {BAR_PLACES.map((place) => (
          <li key={place}>
            <a
              className="phone-bar__item"
              href={formatHash({ section: place })}
              aria-current={route.section === place ? "page" : undefined}
              onClick={onNavigate}
            >
              <PlaceIcon item={place} />
              <span className="phone-bar__label">{t(`nav.${place}`)}</span>
            </a>
          </li>
        ))}
        {(["notes", "tasks"] as const).map((drawerTab) => (
          <li key={drawerTab}>
            <button
              type="button"
              className="phone-bar__item"
              aria-controls="sidebar"
              aria-expanded={drawer && tab === drawerTab}
              // Notes is current while a note (or the Notes place) is shown.
              aria-current={drawerTab === "notes" && onNotes ? "page" : undefined}
              onClick={() => {
                onDrawer(drawerTab);
              }}
            >
              <DrawerIcon tab={drawerTab} />
              <span className="phone-bar__label">
                {t(drawerTab === "notes" ? "nav.notes" : "nav.more")}
                {drawerTab === "tasks" && attention > 0 && (
                  <>
                    {" "}
                    <span className="badge" aria-label={t("nav.moreBadge", { count: attention })}>
                      {attention}
                    </span>
                  </>
                )}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
