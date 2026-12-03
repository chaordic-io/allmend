// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId } from "react";
import type { AssignChoice, Person } from "../../core/types";
import { useT } from "../../i18n/useT";
import { personLabel } from "../people/people";
import { choiceOf, choiceValue, isAgent, shownName } from "./assignees";

/**
 * R-3.6.68: "Assigned to" beside a list's "To do · Done · All": Anyone, Me (only when this
 * device knows who "me" is), Unassigned, then everyone assigned in the vault, agents marked as
 * agents. A native select, so the browser gives it its keys and its screen-reader name.
 */
export function AssignFilter({
  value,
  onChange,
  handles,
  people = [],
  me = null,
}: {
  readonly value: AssignChoice | null;
  readonly onChange: (choice: AssignChoice | null) => void;
  /** Everyone assigned in the vault (the core's `listAssignees`). */
  readonly handles: readonly string[];
  /** The vault's people list (R-3.10.45), whose names the options show (R-3.6.122): "Sam Meier", "Claude Code (agent)", "@old (former member)". */
  readonly people?: readonly Person[];
  /** The handle "Me" stands for; none on a device without one (assumed 2026-11-29, not confirmed). */
  readonly me?: string | null;
}) {
  const t = useT();
  const id = useId();
  const chosen = choiceValue(value);
  const named = new Map(people.map((p) => [p.handle.toLowerCase(), p]));
  const label = (handle: string): string => {
    const person = named.get(handle.toLowerCase());
    // A person with no display name shows by handle, as written (R-3.6.68).
    if (person !== undefined && (person.kind === "agent" || person.former || person.name !== null)) return personLabel(t, { ...person, handle });
    return isAgent(handle) ? t("tasks.assign.agent", { name: shownName(handle) }) : handle;
  };
  // A remembered handle nobody has any more stays choosable, so the list can say why it is empty.
  const listed = typeof value === "object" && value !== null && !handles.includes(value.handle) ? [...handles, value.handle] : handles;
  return (
    <span className="assign-filter">
      <label htmlFor={id} className="assign-filter__label">
        {t("tasks.assign.label")}
      </label>
      <select
        id={id}
        className="assign-filter__select"
        value={chosen}
        onChange={(event) => {
          onChange(choiceOf(event.currentTarget.value));
        }}
      >
        <option value="">{t("tasks.assign.anyone")}</option>
        {(me !== null || chosen === "me") && <option value="me">{t("tasks.assign.me")}</option>}
        <option value="none">{t("tasks.assign.none")}</option>
        {listed.map((handle) => (
          <option key={handle} value={choiceValue({ handle })}>
            {label(handle)}
          </option>
        ))}
      </select>
    </span>
  );
}
