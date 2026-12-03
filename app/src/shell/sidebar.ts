// SPDX-License-Identifier: AGPL-3.0-or-later
// The sidebar (06-ux "Information architecture"): two tabs, Tasks and Notes, with Changes and
// Settings below both (docs/decisions/2026-11-27-sidebar-tasks-and-notes-tabs.md). "Assigned to
// me" joins the Tasks tab with shared vaults (phase 4).
import type { MessageKey } from "../i18n/messages";
import { readDeviceSetting } from "../platform/deviceSettings";
import { parseHash, type Route, type Section } from "../routing/routes";

/** The Tasks tab, top to bottom: Capture is an action, the rest are places. */
export const SIDEBAR_ITEMS = ["capture", "inbox", "today", "upcoming", "views", "projects", "agents"] as const;
export type SidebarItem = (typeof SIDEBAR_ITEMS)[number];

/** Every place's name, as the sidebar, the palette and the top bar say it. */
export const SIDEBAR_LABELS: Readonly<Record<SidebarItem | Section, MessageKey>> = {
  capture: "nav.capture",
  inbox: "nav.inbox",
  today: "nav.today",
  upcoming: "nav.upcoming",
  views: "nav.views",
  projects: "nav.projects",
  agents: "nav.agents",
  notes: "nav.notes",
  changes: "nav.changes",
  insights: "nav.insights",
};

export const SIDEBAR_TABS = ["tasks", "notes"] as const;
export type SidebarTab = (typeof SIDEBAR_TABS)[number];

export const SIDEBAR_TAB_LABELS: Readonly<Record<SidebarTab, MessageKey>> = { tasks: "sidebar.tasks", notes: "nav.notes" };

/** Where the last tab is kept on the device. */
export const SIDEBAR_TAB_KEY = "sidebar-tab";

/**
 * The tab a route shows: a note (or the Notes place, or Recently deleted, R-3.6.115) the Notes tab, a task place the Tasks tab;
 * Changes, Insights (R-3.6.127), conflicts, Settings and Search keep whichever is shown.
 */
export function tabOfRoute(route: Route): SidebarTab | null {
  switch (route.section) {
    case "notes":
    case "deleted":
      return "notes";
    case "inbox":
    case "today":
    case "upcoming":
    case "views":
    case "projects":
    case "agents":
      return "tasks";
    case "changes":
    case "insights":
    case "conflicts":
    case "settings":
    case "help":
    case "search":
      return null;
  }
}

/**
 * The tab the app starts on: the one the address names when it names a place (a reload, a link),
 * otherwise the one last shown on this device, otherwise Tasks.
 */
export function initialTab(hash: string): SidebarTab {
  const route = parseHash(hash);
  const named = route === null ? null : tabOfRoute(route);
  if (named !== null) return named;
  const stored = readDeviceSetting(SIDEBAR_TAB_KEY);
  return SIDEBAR_TABS.find((tab) => tab === stored) ?? "tasks";
}
