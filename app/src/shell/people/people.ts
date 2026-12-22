// SPDX-License-Identifier: AGPL-3.0-or-later
// The people list in the app (R-3.10.45, R-3.6.122): how a person or agent is named, which of
// them a typed text matches, and what the assignee combobox offers. The core builds the list;
// this only orders, matches and names what it gave.
import type { Person } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { foldText, matchesWords } from "../commands";
import { isAgent, shownName } from "../tasks/assignees";

type Translate = (key: MessageKey, values?: Record<string, string | number>) => string;

/** A handle as people read it: `@sam`, `@agent:claude`. */
export const at = (handle: string): string => `@${handle}`;

/**
 * What a person or agent is called in a list (R-3.6.122): the display name, an agent's marked
 * "(agent)", a former member's "@sam (former member)", else the handle with its `@`. The word
 * "agent" or "former member" is text, so the agent mark is never the only cue (R-3.6.82).
 */
export function personLabel(t: Translate, person: Pick<Person, "handle" | "name" | "kind" | "former">): string {
  if (person.kind === "agent") return t("people.option.agent", { name: person.name ?? shownName(person.handle) });
  if (person.former) return t("people.option.former", { handle: at(person.handle) });
  return person.name ?? at(person.handle);
}

/**
 * How "Assigned to" names an assignee's handle (R-3.6.68): by the people list's label when it has
 * one, an agent as "<name> (agent)", else the handle as written.
 */
export function assigneeLabel(t: Translate, people: readonly Person[], handle: string): string {
  const person = people.find((p) => p.handle.toLowerCase() === handle.toLowerCase());
  // A person with no display name shows by handle, as written (R-3.6.68).
  if (person !== undefined && (person.kind === "agent" || person.former || person.name !== null)) return personLabel(t, { ...person, handle });
  return isAgent(handle) ? t("tasks.assign.agent", { name: shownName(handle) }) : handle;
}

/** Whether the label already names the handle, so it isn't shown again beside it. */
export function labelHasHandle(person: Pick<Person, "name" | "kind" | "former">): boolean {
  return person.kind === "person" && (person.former || person.name === null);
}

/** The order people are offered in (R-3.10.45): people, then agents, then handles in use only, each by the locale's collation. */
export function orderPeople(people: readonly Person[], locale: string): Person[] {
  const collator = new Intl.Collator(locale, { sensitivity: "base" });
  const group = (p: Person) => (p.sources.length === 1 && p.sources[0] === "in_use" ? 2 : p.kind === "person" ? 0 : 1);
  const shown = (p: Person) => p.name ?? shownName(p.handle);
  return [...people].sort((a, b) => group(a) - group(b) || collator.compare(shown(a), shown(b)) || collator.compare(a.handle, b.handle));
}

/**
 * The people a typed text finds (R-3.6.122): every word in the display name or handle, ignoring
 * case and accents; those whose name or handle starts with the text first, each group in the
 * order given. A leading `@` is ignored; an empty text finds everyone.
 */
export function matchPeople(people: readonly Person[], text: string, locale: string): Person[] {
  const query = text.trim().replace(/^@/, "");
  if (query === "") return [...people];
  const found = people.filter((p) => matchesWords(searched(p).join(" "), query, locale));
  const starts = startsWith(query, locale);
  return [...found.filter(starts), ...found.filter((p) => !starts(p))];
}

/** What a person is found by: the display name, the handle, the handle as shown (`claude`). */
const searched = (p: Person): string[] => [p.name ?? "", p.handle, shownName(p.handle)];

/** Whether a person's name or handle starts with `query`, ignoring case and accents. */
const startsWith = (query: string, locale: string) => {
  const head = foldText(query, locale);
  return (p: Person) => searched(p).some((w) => w !== "" && foldText(w, locale).startsWith(head));
};

/** Whether a typed handle can be written as `@assign(…)` and typed in capture: no space, no `)` (R-3.1.18, R-3.7.9). */
export function assignable(handle: string): boolean {
  return handle !== "" && !/[\s()]/u.test(handle);
}

/** One option of the assignee combobox. */
export type AssigneeOption =
  | { readonly kind: "person"; readonly person: Person }
  /** Adds a collaborator named `name` (a local vault), then assigns them. */
  | { readonly kind: "add"; readonly name: string }
  /** Assigns a handle on no list; `anyway` in a synced vault (not a member). */
  | { readonly kind: "assign"; readonly handle: string; readonly anyway: boolean };

/**
 * What the combobox offers for `text` (R-3.6.122): the matching people not assigned yet; then,
 * for a text that is no one's handle, "Assign @lee" (in a synced vault "Assign @lee anyway") when
 * the text is a handle the format can hold, and last, in a local vault whose collaborators file
 * can be read, "Add “Lee” as a collaborator".
 */
export function assigneeOptions({
  people,
  text,
  assigned,
  synced,
  membersDamaged = false,
  locale,
}: {
  readonly people: readonly Person[];
  readonly text: string;
  readonly assigned: readonly string[];
  readonly synced: boolean;
  /** The collaborators file can't be read (R-3.1.82): adding to it is refused, so not offered. */
  readonly membersDamaged?: boolean;
  readonly locale: string;
}): AssigneeOption[] {
  const taken = new Set(assigned.map((a) => a.toLowerCase()));
  const open = people.filter((p) => !taken.has(p.handle.toLowerCase()));
  const out: AssigneeOption[] = matchPeople(open, text, locale).map((person) => ({ kind: "person", person }));
  const typed = text.trim();
  const handle = typed.replace(/^@/, "");
  if (handle === "") return out;
  const known = people.some((p) => p.handle.toLowerCase() === handle.toLowerCase());
  if (known || taken.has(handle.toLowerCase())) return out;
  if (assignable(handle)) out.push({ kind: "assign", handle, anyway: synced });
  // Last, as the proposal orders it (§3.6): adding a collaborator is the bigger step.
  // A text the format can't hold (a `)` ends `@assign(…)`) offers neither Assign nor Add, in
  // any vault (R-3.6.122; the review found a local vault still offered Add for "x)").
  if (!synced && !membersDamaged && !typed.startsWith("@") && !/[\n\r)]/u.test(typed)) out.push({ kind: "add", name: typed });
  return out;
}
