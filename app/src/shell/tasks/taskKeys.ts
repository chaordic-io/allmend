// SPDX-License-Identifier: AGPL-3.0-or-later
// The task list's keys (06 "Task views": keyboard first). They act on the selected row while the
// list has focus, so they never fire while typing in a field.
import type { Priority } from "../../core/types";

export const TASK_KEYS = {
  j: "next",
  ArrowDown: "next",
  k: "previous",
  ArrowUp: "previous",
  // R-3.6.67: fold and unfold a parent's subtasks, or go to the parent or the first subtask.
  ArrowLeft: "collapse",
  ArrowRight: "expand",
  x: "toggle",
  e: "edit",
  t: "today",
  m: "tomorrow",
  d: "date",
  "1": "high",
  "2": "medium",
  "3": "low",
  s: "status",
  Enter: "detail",
  o: "source",
  p: "triage",
} as const;

export type TaskKeyAction = (typeof TASK_KEYS)[keyof typeof TASK_KEYS];

export interface TaskKeyInput {
  readonly key: string;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  readonly altKey: boolean;
}

/** The action for a key press; modifier chords belong to the app's shortcuts, not the list. */
export function matchTaskKey(input: TaskKeyInput): TaskKeyAction | null {
  if (input.ctrlKey || input.metaKey || input.altKey) return null;
  return Object.hasOwn(TASK_KEYS, input.key) ? TASK_KEYS[input.key as keyof typeof TASK_KEYS] : null;
}

/** R-3.6.59: the priority a `1`–`3` key sets (high, medium, low); pressing the current one again clears it. */
export function nextPriority(wanted: Priority, current: Priority | null): Priority | null {
  return wanted === current ? null : wanted;
}
