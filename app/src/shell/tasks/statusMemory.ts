// The status toggle's choice per list, per device (R-3.6.45): a UI setting, not vault content,
// so it lives in the browser's storage. Storage can be missing or refuse (a private window, a
// preview): the list then shows "To do".
import type { StatusChoice } from "../../core/types";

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
