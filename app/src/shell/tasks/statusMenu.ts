// SPDX-License-Identifier: AGPL-3.0-or-later
// The status menu's choices (R-3.6.57,
// docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md):
// the task's vault's statuses in its config's order, then Cancelled. To do and Done are not
// statuses: they are the checkbox, so the menu never offers them. Pure: the component in
// ./StatusMenu.tsx draws them, the core writes the choice (`set_status`, `cancel`), so the UI never
// writes `@status` itself.
import type { CaptureDefaults, Op, TaskRef, TaskRow } from "../../core/types";

/** One choice of the status menu: a status, or Cancelled. */
export type StatusPick = { readonly kind: "status"; readonly name: string } | { readonly kind: "cancelled" };

/** Two status names are one status ignoring case, as the core matches them (Unicode lower case, NFC; R-3.1.65). */
export function sameStatus(a: string, b: string): boolean {
  return a.normalize("NFC").toLowerCase() === b.normalize("NFC").toLowerCase();
}

/**
 * The choice a task's menu checks: Cancelled for a cancelled task, its status for an open one, and
 * none (null) for an open task without a status or a done one.
 */
export function currentPick(row: Pick<TaskRow, "status" | "status_name">): StatusPick | null {
  if (row.status === "cancelled") return { kind: "cancelled" };
  if (row.status === "done" || row.status_name === null) return null;
  return { kind: "status", name: row.status_name };
}

/** Whether two choices are the same one (a status by its name, ignoring case); none is never a choice. */
export function samePick(a: StatusPick, b: StatusPick | null): boolean {
  if (b === null) return false;
  if (a.kind === "status" && b.kind === "status") return sameStatus(a.name, b.name);
  return a.kind === b.kind;
}

/**
 * The menu's choices in order: the vault's statuses, a status the task has that the vault does not
 * define (as written, after the vault's own, so it can be shown checked), then Cancelled unless
 * `cancel` is false (quick capture's and the "Add task" rows' button).
 */
export function statusPicks(statuses: readonly string[], current: StatusPick | null, cancel: boolean): StatusPick[] {
  const own: StatusPick[] = statuses.map((name) => ({ kind: "status", name }));
  const unknown = current?.kind === "status" && !statuses.some((name) => sameStatus(name, current.name)) ? [current] : [];
  return [...own, ...unknown, ...(cancel ? [{ kind: "cancelled" } as const] : [])];
}

/**
 * The op choosing `pick` sends for `task`, whose menu checks `current`: the checked choice again
 * clears it (`set_status` with null, which also reopens a cancelled task; R-3.1.66), another status
 * sets it (reopening a closed task) and Cancelled cancels.
 */
export function statusOp(pick: StatusPick, current: StatusPick | null, task: TaskRef): Op {
  if (samePick(pick, current)) return { kind: "set_status", task, status: null };
  return pick.kind === "status" ? { kind: "set_status", task, status: pick.name } : { kind: "cancel", task };
}

/** A stable key for a choice. */
export function pickKey(pick: StatusPick): string {
  return pick.kind === "status" ? `status:${pick.name}` : pick.kind;
}

/**
 * What an "Add task" row or quick capture sends as `defaults` with the status its button shows
 * (R-3.6.57, R-3.10.19): the list's defaults with that status, or without one for none; null when
 * nothing is left.
 */
export function withStatus(defaults: CaptureDefaults | null, status: string | null): CaptureDefaults | null {
  const rest: CaptureDefaults = defaults === null ? {} : Object.fromEntries(Object.entries(defaults).filter(([key]) => key !== "status"));
  const out: CaptureDefaults = status === null ? rest : { ...rest, status };
  return Object.keys(out).length === 0 ? null : out;
}
