// SPDX-License-Identifier: AGPL-3.0-or-later
// Assignees are identities (R-3.2.33): a person by a free name (`sam`), an agent as
// `agent:<name>`; a list marks agents as agents, and says the same of both otherwise.
import type { AssignChoice } from "../../core/types";

const AGENT = "agent:";

/** Whether a handle names an agent (`agent:claude`). */
export function isAgent(handle: string): boolean {
  return handle.toLowerCase().startsWith(AGENT) && handle.length > AGENT.length;
}

/** The name a handle is shown by: an agent's without its `agent:` prefix. */
export function shownName(handle: string): string {
  return isAgent(handle) ? handle.slice(AGENT.length) : handle;
}

/** The value a choice has in the "Assigned to" control: "" for everyone. */
export function choiceValue(choice: AssignChoice | null): string {
  if (choice === null) return "";
  return typeof choice === "string" ? choice : `@${choice.handle}`;
}

/** The choice a control value names (the inverse of `choiceValue`). */
export function choiceOf(value: string): AssignChoice | null {
  if (value === "me" || value === "none") return value;
  return value.startsWith("@") && value.length > 1 ? { handle: value.slice(1) } : null;
}
