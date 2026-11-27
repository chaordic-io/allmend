// The sidebar (06-ux "Information architecture", phase 1 subset in docs/proposals/local-core.md
// §3.6). "Assigned to me" joins with shared vaults (phase 4).
import type { MessageKey } from "../i18n/messages";

/** The sidebar, top to bottom: Capture is an action, the rest are places. */
export const SIDEBAR_ITEMS = ["capture", "inbox", "today", "upcoming", "views", "projects", "notes", "changes"] as const;
export type SidebarItem = (typeof SIDEBAR_ITEMS)[number];

export const SIDEBAR_LABELS: Readonly<Record<SidebarItem, MessageKey>> = {
  capture: "nav.capture",
  inbox: "nav.inbox",
  today: "nav.today",
  upcoming: "nav.upcoming",
  views: "nav.views",
  projects: "nav.projects",
  notes: "nav.notes",
  changes: "nav.changes",
};
