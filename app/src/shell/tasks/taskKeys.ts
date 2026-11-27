// The task list's keys (06 "Task views": keyboard first). They act on the selected row while the
// list has focus, so they never fire while typing in a field.

export const TASK_KEYS = {
  j: "next",
  ArrowDown: "next",
  k: "previous",
  ArrowUp: "previous",
  x: "toggle",
  e: "edit",
  t: "today",
  m: "tomorrow",
  d: "date",
  "1": "p1",
  "2": "p2",
  "3": "p3",
  "4": "p4",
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

/** The priority a `p1`–`p4` action sets; pressing the current one again clears it. */
export function nextPriority(action: "p1" | "p2" | "p3" | "p4", current: 1 | 2 | 3 | 4 | null): 1 | 2 | 3 | 4 | null {
  const wanted = Number(action.slice(1)) as 1 | 2 | 3 | 4;
  return wanted === current ? null : wanted;
}
