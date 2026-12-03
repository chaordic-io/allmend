// SPDX-License-Identifier: AGPL-3.0-or-later
// Project status in the app (R-3.1.67, R-3.6.60, R-3.6.61;
// docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md,
// docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md):
// which projects the Projects page's filter shows, which the sidebar and the pickers offer, which
// project folders the notes tree leaves out, and what a project's menu offers. Pure, but for two
// remembered choices per device (browser storage, which may refuse: the page's filter then shows
// Active, and the notes tree leaves closed projects out).
import { useSyncExternalStore } from "react";
import type { ProjectStatus, ProjectSummary } from "../../core/types";
import { isWithin } from "./tree";

/** The Projects page's filter choice (R-3.6.60). */
export type ProjectFilter = "active" | "done" | "archived" | "all";

export const PROJECT_FILTERS: readonly ProjectFilter[] = ["active", "done", "archived", "all"];

/** Done or archived: the project leaves the lists (R-3.1.67). */
export function isClosed(status: ProjectStatus): boolean {
  return status === "done" || status === "archived";
}

/**
 * The status a project shows with: its own, or, when it is active or paused inside a closed
 * project's folder, that project's (it rolls up into a closed one, so it is closed too, R-3.1.67).
 */
export function shownStatus(project: Pick<ProjectSummary, "vault" | "folder" | "status">, all: readonly Pick<ProjectSummary, "vault" | "folder" | "status">[]): ProjectStatus {
  return closedThrough(project, all)?.status ?? project.status;
}

/**
 * The project that closes `project` when it is active or paused inside a closed project's folder
 * (R-3.1.67): the nearest such one; `null` when its own status is what it shows.
 */
export function closedThrough<P extends Pick<ProjectSummary, "vault" | "folder" | "status">>(project: Pick<ProjectSummary, "vault" | "folder" | "status">, all: readonly P[]): P | null {
  if (isClosed(project.status)) return null;
  return (
    all
      .filter((p) => p !== project && p.vault === project.vault && p.folder !== project.folder && isWithin(project.folder, p.folder) && isClosed(p.status))
      // The nearest closed one decides.
      .sort((a, b) => b.folder.length - a.folder.length)[0] ?? null
  );
}

/** Whether the filter shows a project of this (shown) status: Active is active and paused. */
export function inFilter(status: ProjectStatus, filter: ProjectFilter): boolean {
  switch (filter) {
    case "all":
      return true;
    case "active":
      return !isClosed(status);
    case "done":
      return status === "done";
    case "archived":
      return status === "archived";
  }
}

/** The projects the filter shows, in the order given. */
export function filterProjects<P extends Pick<ProjectSummary, "vault" | "folder" | "status">>(projects: readonly P[], filter: ProjectFilter): P[] {
  return projects.filter((p) => inFilter(shownStatus(p, projects), filter));
}

/** The projects the sidebar lists and a picker offers (R-3.6.60): active and paused ones, whatever the page's filter. */
export function pickableProjects<P extends Pick<ProjectSummary, "vault" | "folder" | "status">>(projects: readonly P[]): P[] {
  return filterProjects(projects, "active");
}

/**
 * The folders of the done and archived projects (by shown status, so one closed only through an
 * outer project too), by vault (`<vault>|<folder>`), each with that status: the sidebar's notes
 * tree leaves them out, or shows them dimmed and labelled (R-3.6.60).
 */
export function closedProjectFolders(projects: readonly Pick<ProjectSummary, "vault" | "folder" | "status">[]): ReadonlyMap<string, ProjectStatus> {
  return new Map(projects.flatMap((p) => {
    const status = shownStatus(p, projects);
    return isClosed(status) ? [[`${p.vault}|${p.folder}`, status] as const] : [];
  }));
}

/** What a project's menu offers (R-3.6.61). */
export type ProjectAction = "markDone" | "archive" | "reopen" | "unarchive";

/** By its own status: Mark done and Archive when active or paused, Reopen and Archive when done, Unarchive when archived. */
export function projectActions(status: ProjectStatus): readonly ProjectAction[] {
  switch (status) {
    case "active":
    case "paused":
      return ["markDone", "archive"];
    case "done":
      return ["reopen", "archive"];
    case "archived":
      return ["unarchive"];
  }
}

/** The status an action sets; reopening and unarchiving make the project active. */
export function actionStatus(action: ProjectAction): ProjectStatus {
  return action === "markDone" ? "done" : action === "archive" ? "archived" : "active";
}

/** One choice remembered on the device (browser storage; a storage that refuses keeps it until
 * the app is reloaded), shared by every component on screen that reads it. */
function remembered<T>(key: string, fallback: T, parse: (stored: string | null) => T, format: (value: T) => string) {
  const listeners = new Set<() => void>();
  let unstored: { readonly value: T } | null = null;
  const read = (): T => {
    try {
      return parse(window.localStorage.getItem(key));
    } catch {
      return fallback;
    }
  };
  /** Remembers the choice (the default is not stored) and tells every reader on screen. */
  const write = (value: T): void => {
    try {
      if (value === fallback) window.localStorage.removeItem(key);
      else window.localStorage.setItem(key, format(value));
      unstored = null;
    } catch {
      // Not remembered on this device; what is on screen still follows it.
      unstored = { value };
    }
    for (const listener of listeners) listener();
  };
  const subscribe = (listener: () => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  };
  const use = (): [T, (value: T) => void] => [useSyncExternalStore(subscribe, () => (unstored === null ? read() : unstored.value)), write];
  return { read, write, use };
}

// The Projects page's filter (R-3.6.60), its own since the sidebar has none
// (docs/decisions/2026-11-29-the-sidebar-lists-active-projects-the-notes-menu-shows-close.md). It
// keeps the key the shared choice had, so a device keeps what it chose.
const pageFilter = remembered<ProjectFilter>(
  "projectFilter",
  "active",
  (stored) => PROJECT_FILTERS.find((f) => f === stored) ?? "active",
  (filter) => filter,
);

/** The remembered choice, or Active. */
export const rememberedProjectFilter: () => ProjectFilter = pageFilter.read;
/** Remembers the choice (Active, the default, is not stored) and tells every filter on screen. */
export const rememberProjectFilter: (filter: ProjectFilter) => void = pageFilter.write;
/** The Projects page's filter and its setter. */
export const useProjectFilter: () => [ProjectFilter, (filter: ProjectFilter) => void] = pageFilter.use;

// The Notes menu's "Show done and archived projects" (R-3.6.60): off unless chosen on this device.
const showClosed = remembered<boolean>(
  "notesShowClosedProjects",
  false,
  (stored) => stored === "true",
  (show) => String(show),
);

/** Whether the notes tree shows the folders of done and archived projects; off by default. */
export const rememberedShowClosedProjects: () => boolean = showClosed.read;
/** Remembers the choice (off, the default, is not stored) and tells every tree on screen. */
export const rememberShowClosedProjects: (show: boolean) => void = showClosed.write;
/** The choice and its setter, shared by every notes tree on screen. */
export const useShowClosedProjects: () => [boolean, (show: boolean) => void] = showClosed.use;
