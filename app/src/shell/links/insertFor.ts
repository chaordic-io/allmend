// SPDX-License-Identifier: AGPL-3.0-or-later
// What to write inside `[[…]]` for a suggestion (R-3.6.21, R-3.10.38): its `insert`, or, for a
// task without an `@id`, the id the core gives it now (`ensure_id`: one line-local write, in
// history), so a picked task is always linked by its id.
import type { CoreApi } from "../../core/api";
import { CoreError } from "../../core/errors";
import type { SearchHit, TaskId, TaskRef } from "../../core/types";

/** The task's `@id`: the one it has, else the one the core gives it now (`ensure_id`). */
export async function ensureTaskId(core: CoreApi, task: TaskRef): Promise<TaskId> {
  if (task.id !== null) return task.id;
  const result = await core.applyOps(task.vault, [{ kind: "ensure_id", task }]);
  const id = result.task?.id ?? null;
  if (id === null) throw new CoreError("internal", "the task was given no id");
  return id;
}

export async function insertFor(core: CoreApi, hit: SearchHit): Promise<string> {
  if (hit.insert !== "" || hit.task === undefined || hit.task === null) return hit.insert;
  return `@${await ensureTaskId(core, hit.task)}`;
}
