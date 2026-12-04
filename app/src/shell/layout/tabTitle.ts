// SPDX-License-Identifier: AGPL-3.0-or-later
// A tab's name (R-3.6.107): what its strip, its close button and the phone's "Open tabs" say.
import { useCore } from "../../core/CoreProvider";
import type { NotePath, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import type { Route } from "../../routing/routes";
import { useAppState, useRevision } from "../AppState";
import { isNotePath } from "../attachments/files";
import { fileStem } from "../notes/tree";
import { useLoad } from "../useLoad";
import { TITLES } from "../views/Main";

/** A tab's name: a note's title (read from its file), a project's title (from the core, as its
 * page heading), else the place's name; a project's key while its title loads or when it is gone. */
export function useTabTitle(route: Route): string {
  const t = useT();
  const core = useCore();
  const { vault, scope } = useAppState();
  const notePath = route.section === "notes" && route.path !== undefined && isNotePath(route.path) ? route.path : null;
  const vaultId = ("vault" in route ? route.vault : undefined) ?? vault?.id;
  const projectKey = route.section === "projects" ? (route.key ?? null) : null;
  const projectVault = route.section === "projects" ? route.vault : undefined;
  const titleRev = useRevision("notes", "files", "projects");
  const title = useLoad(() => {
    if (projectKey !== null)
      return core.listProjects(scope).then(
        (projects) => projects.find((p) => p.key === projectKey && (projectVault === undefined || p.vault === projectVault))?.title ?? null,
        () => null,
      );
    if (notePath === null || vaultId === undefined) return Promise.resolve(null);
    return core.readNote(vaultId as VaultId, notePath as NotePath).then(
      (doc) => doc.parsed.title,
      () => null,
    );
  }, [core, notePath, vaultId, titleRev, projectKey, projectVault, scope]);
  if (title.status === "ready" && title.value !== null) return title.value;
  if ((route.section === "notes" || route.section === "views") && route.path !== undefined) return fileStem(route.path);
  if (route.section === "projects" && route.key !== undefined) return route.key;
  return t(TITLES[route.section]);
}

