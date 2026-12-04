// SPDX-License-Identifier: AGPL-3.0-or-later
import type { CoreApi } from "../../core/api";
import type { ProjectSummary, VaultId } from "../../core/types";
import { parentOf } from "./tree";

/**
 * "+ New project" (R-3.6.43): the core makes `<name>/index.md` at the vault's top level, marked
 * `type: project` (`create_project` with `folder` "", the vault's root; docs/decisions/2026-12-04-new-project-asks-only-for-a-name.md),
 * and the project is then the one listed with that folder. Null when the core made none.
 */
export async function createProject(core: CoreApi, vault: VaultId, name: string): Promise<ProjectSummary | null> {
  const result = await core.applyOps(vault, [{ kind: "create_project", name, folder: "" }]);
  if (result.created === null) return null;
  const made = parentOf(result.created);
  const projects = await core.listProjects({ kind: "vault", vault });
  return projects.find((p) => p.vault === vault && p.folder === made) ?? null;
}
