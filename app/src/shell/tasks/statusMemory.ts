// SPDX-License-Identifier: AGPL-3.0-or-later
// The status toggle's choice per list, per device (R-3.6.45): a UI setting, not vault content,
// so it lives in the browser's storage. Storage can be missing or refuse (a private window, a
// preview): the list then shows "To do".
import type { AssignChoice, StatusChoice } from "../../core/types";
import { choiceOf, choiceValue } from "./assignees";

const PREFIX = "taskStatus:";
const CHOICES: readonly string[] = ["open", "done", "all"];

/** The choice remembered for a list, or "open" (To do). */
export function rememberedStatus(list: string): StatusChoice {
  try {
    const stored = window.localStorage.getItem(PREFIX + list);
    return stored !== null && CHOICES.includes(stored) ? (stored as StatusChoice) : "open";
  } catch {
    return "open";
  }
}

/** Remembers a list's choice; "open" is the default and is not stored. */
export function rememberStatus(list: string, status: StatusChoice): void {
  try {
    if (status === "open") window.localStorage.removeItem(PREFIX + list);
    else window.localStorage.setItem(PREFIX + list, status);
  } catch {
    // Not remembered on this device; the list still shows the choice until it is left.
  }
}

// The "Assigned to" choice per list, per device (R-3.6.68), as the status choice: a UI setting in
// the browser's storage; storage that refuses means everyone.
const ASSIGN_PREFIX = "taskAssign:";

/** The "Assigned to" choice remembered for a list, or null (everyone). */
export function rememberedAssign(list: string): AssignChoice | null {
  try {
    // The same encoding as the control's values (./assignees.ts), so the two never drift apart.
    return choiceOf(window.localStorage.getItem(ASSIGN_PREFIX + list) ?? "");
  } catch {
    return null;
  }
}

/** Remembers a list's "Assigned to" choice; everyone (null) is the default and is not stored. */
export function rememberAssign(list: string, assign: AssignChoice | null): void {
  try {
    const value = choiceValue(assign);
    if (value === "") window.localStorage.removeItem(ASSIGN_PREFIX + list);
    else window.localStorage.setItem(ASSIGN_PREFIX + list, value);
  } catch {
    // Not remembered on this device; the list still shows the choice until it is left.
  }
}

// Which parents are folded, per list, per device (R-3.6.67): each parent the user folded or
// unfolded, by its `@id` (or note and line), at most FOLDS_KEPT of them, the latest kept.
const FOLD_PREFIX = "taskFolds:";
export const FOLDS_KEPT = 500;

/** The folds the user chose in a list: a parent's key to whether it is folded. */
export function rememberedFolds(list: string): ReadonlyMap<string, boolean> {
  try {
    const stored = window.localStorage.getItem(FOLD_PREFIX + list);
    if (stored === null) return new Map();
    const parsed: unknown = JSON.parse(stored);
    if (!Array.isArray(parsed)) return new Map();
    const entries = parsed.filter((e): e is [string, boolean] => Array.isArray(e) && typeof e[0] === "string" && typeof e[1] === "boolean");
    return new Map(entries);
  } catch {
    return new Map();
  }
}

/** Remembers the folds of a list, keeping the latest FOLDS_KEPT. */
export function rememberFolds(list: string, folds: ReadonlyMap<string, boolean>): void {
  try {
    const entries = [...folds.entries()].slice(-FOLDS_KEPT);
    if (entries.length === 0) window.localStorage.removeItem(FOLD_PREFIX + list);
    else window.localStorage.setItem(FOLD_PREFIX + list, JSON.stringify(entries));
  } catch {
    // Not remembered on this device; the list keeps the folds until it is left.
  }
}
