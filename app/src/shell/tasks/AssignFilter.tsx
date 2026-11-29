import { useId } from "react";
import type { AssignChoice } from "../../core/types";
import { useT } from "../../i18n/useT";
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
  me = null,
}: {
  readonly value: AssignChoice | null;
  readonly onChange: (choice: AssignChoice | null) => void;
  /** Everyone assigned in the vault (the core's `listAssignees`). */
  readonly handles: readonly string[];
  /** The handle "Me" stands for; none on a device without one (assumed 2026-11-29, not confirmed). */
  readonly me?: string | null;
}) {
  const t = useT();
  const id = useId();
  const chosen = choiceValue(value);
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
            {isAgent(handle) ? t("tasks.assign.agent", { name: shownName(handle) }) : handle}
          </option>
        ))}
      </select>
    </span>
  );
}
