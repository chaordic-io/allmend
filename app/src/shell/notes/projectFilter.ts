// Project status in the app (R-3.1.67, R-3.6.60, R-3.6.61;
// docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md):
// which projects the Projects filter shows, which the pickers offer, and what a project's menu
// offers. Pure, but for the filter's one remembered choice per device (browser storage, which may
// refuse: the filter then shows Active).
import { useSyncExternalStore } from "react";
import type { ProjectStatus, ProjectSummary } from "../../core/types";
import { isWithin } from "./tree";

/** The Projects filter's choice (R-3.6.60). */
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

/** The projects a picker offers (R-3.6.60): active and paused ones, whatever the filter. */
export function pickableProjects<P extends Pick<ProjectSummary, "vault" | "folder" | "status">>(projects: readonly P[]): P[] {
  return filterProjects(projects, "active");
}

/** The folders of the projects the filter leaves out, by vault: the sidebar's notes tree hides them (R-3.6.60). */
export function hiddenProjectFolders(projects: readonly Pick<ProjectSummary, "vault" | "folder" | "status">[], filter: ProjectFilter): ReadonlySet<string> {
  return new Set(projects.filter((p) => !inFilter(shownStatus(p, projects), filter)).map((p) => `${p.vault}|${p.folder}`));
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

// The filter's one choice per device (R-3.6.60), for the sidebar and the Projects page alike, so
// a change in one shows in the other at once.
const KEY = "projectFilter";
const listeners = new Set<() => void>();

/** The remembered choice, or Active. */
export function rememberedProjectFilter(): ProjectFilter {
  try {
    const stored = window.localStorage.getItem(KEY);
    return PROJECT_FILTERS.find((f) => f === stored) ?? "active";
  } catch {
    return "active";
  }
}

/** The fallback while storage refuses: the choice holds until the app is reloaded. */
let unstored: ProjectFilter | null = null;

/** Remembers the choice (Active, the default, is not stored) and tells every filter on screen. */
export function rememberProjectFilter(filter: ProjectFilter): void {
  try {
    if (filter === "active") window.localStorage.removeItem(KEY);
    else window.localStorage.setItem(KEY, filter);
    unstored = null;
  } catch {
    // Not remembered on this device; the filters on screen still follow it.
    unstored = filter;
  }
  for (const listener of listeners) listener();
}

/** The filter's choice and its setter, shared by every Projects list on screen. */
export function useProjectFilter(): [ProjectFilter, (filter: ProjectFilter) => void] {
  const filter = useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => unstored ?? rememberedProjectFilter(),
  );
  return [filter, rememberProjectFilter];
}
