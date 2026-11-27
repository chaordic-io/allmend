import type { CoreApi } from "../../core/api";
import type { ProjectSummary, VaultId } from "../../core/types";
import { parentOf } from "./tree";

/**
 * "+ New project" (R-3.1.36): the core makes `projects/<name>/index.md` (`create_project`), and the
 * project is then the one listed with that folder. Null when the core made none.
 */
export async function createProject(core: CoreApi, vault: VaultId, name: string): Promise<ProjectSummary | null> {
  const result = await core.applyOps(vault, [{ kind: "create_project", name }]);
  if (result.created === null) return null;
  const folder = parentOf(result.created);
  const projects = await core.listProjects({ kind: "vault", vault });
  return projects.find((p) => p.vault === vault && p.folder === folder) ?? null;
}
