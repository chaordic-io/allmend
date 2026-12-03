// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.70: claims in the app. Who holds a task is the core's (`TaskRow.hold`, R-3.10.30); the app
// names the holders, offers "Take this" and "Release claim", and tells a person whose write went
// over someone's claim (`ApplyResult.held_before`).
import type { ApplyResult, Hold, Op, TaskRow } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { isAgent, shownName } from "./assignees";

type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;
/** The locale's list of names ("Sam and Mia"): `Intl.ListFormat` through react-intl. */
export type ListFormat = (items: readonly string[]) => string;

/**
 * The holders as the app names them: a person by their handle, an agent by its name (R-3.2.33);
 * `marked`: an agent marked as one, as an agent assignee's tooltip says ("claude (agent)").
 */
export function holderNames(t: Translate, list: ListFormat, by: readonly string[], marked: boolean): string {
  return list(by.map((handle) => (isAgent(handle) && marked ? t("tasks.assign.agent", { name: shownName(handle) }) : shownName(handle))));
}

/** Whether a hold names the same holders as `shown` (in any order); a hold is never the same as none. */
export function sameHolders(shown: Hold | null, hold: Hold): boolean {
  if (shown === null) return false;
  const key = (by: readonly string[]) => [...by].sort().join("\n");
  return key(shown.by) === key(hold.by);
}

/** The ops that take or free a claim: they say what they did themselves, never "moved underneath". */
const CLAIM_OPS: ReadonlySet<Op["kind"]> = new Set(["claim_task", "release_claim"]);

/**
 * R-3.6.70: whom the person's write on a task went over, for the "moved underneath" notice: the
 * hold of the version the write replaced (`held_before`), when the row they acted on did not show
 * it (no hold, or other holders). Only for ops on that task, never a claim op; null otherwise.
 */
export function movedUnderneath(row: TaskRow, ops: readonly Op[], result: Pick<ApplyResult, "held_before">): Hold | null {
  const before = result.held_before ?? null;
  if (before === null || ops.length === 0) return null;
  if (ops.some((op) => !("task" in op) || CLAIM_OPS.has(op.kind))) return null;
  return sameHolders(row.hold, before) ? null : before;
}

/** Whether "Take this" applies: an open task nobody holds (R-3.6.70). */
export const canTake = (row: TaskRow): boolean => row.status === "open" && row.hold === null;

/** Whether "Release claim" applies: a held task, whoever holds it (a stale or abandoned claim included). */
export const canRelease = (row: TaskRow): boolean => row.hold !== null;

/** Whether a hold shows its chip (R-3.6.70): one naming someone, or a stale one; a fresh hold naming nobody shows none. */
export const holdShown = (hold: Hold | null): hold is Hold => hold !== null && (hold.by.length > 0 || hold.stale);
