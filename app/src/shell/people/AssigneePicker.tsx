// SPDX-License-Identifier: AGPL-3.0-or-later
// R-3.6.122: the assignee combobox. One field that autocompletes over the vault's people list
// (collaborators or members, agents, handles in use), adds a typed name as a collaborator in a
// local vault, and assigns a handle on no list. The WAI-ARIA combobox pattern: DOM focus stays in
// the input, the highlighted option is its `aria-activedescendant`, Down and Up move, Enter
// assigns, Escape closes and a second Escape clears, Alt+Down (or Down, or a click) opens.
import { useEffect, useId, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import { toCoreError, type CoreError } from "../../core/errors";
import type { Person, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { AgentMark } from "../agents/AgentMark";
import { useAppState } from "../AppState";
import { arrowStep } from "../commands";
import { CoreErrorMessage } from "../CoreErrorMessage";
import { GLYPHS } from "../format";
import { useLoad } from "../useLoad";
import { assigneeOptions, at, labelHasHandle, orderPeople, personLabel, type AssigneeOption } from "./people";

/**
 * A vault's people list in the order it is offered, whether the vault is on a sync server, and
 * whether its collaborators file can't be read (R-3.10.45, R-3.1.82).
 */
export function useVaultPeople(vault: VaultId): { readonly people: readonly Person[]; readonly synced: boolean; readonly membersDamaged: boolean } {
  const core = useCore();
  const intl = useIntl();
  const { revision } = useAppState();
  const loaded = useLoad(() => Promise.all([core.people({ kind: "vault", vault }), core.peopleFile(vault)]), [core, vault, revision]);
  if (loaded.status !== "ready") return { people: [], synced: false, membersDamaged: false };
  const [people, file] = loaded.value;
  return { people: orderPeople(people, intl.locale), synced: file.synced, membersDamaged: file.damaged !== null };
}

/** The name an option is read by, and shown as. */
function optionText(t: ReturnType<typeof useT>, option: AssigneeOption, handle: string | null): string {
  switch (option.kind) {
    case "person":
      return personLabel(t, option.person);
    case "add":
      return t("people.option.add", { name: option.name, handle: at(handle ?? GLYPHS.more) });
    case "assign":
      return t(option.anyway ? "people.option.assignAnyway" : "people.option.assign", { handle: at(option.handle) });
  }
}

export function AssigneePicker({
  id,
  vault,
  assigned,
  placeholder,
  onAssign,
}: {
  readonly id: string;
  readonly vault: VaultId;
  /** The handles assigned already: not offered again. */
  readonly assigned: readonly string[];
  readonly placeholder: string;
  readonly onAssign: (handle: string) => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const { bump } = useAppState();
  const listId = useId();
  const { people, synced, membersDamaged } = useVaultPeople(vault);
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [failed, setFailed] = useState<CoreError | null>(null);
  const options = assigneeOptions({ people, text, assigned, synced, membersDamaged, locale: intl.locale });
  const adding = options.find((o) => o.kind === "add");
  // The handle "Add as a collaborator" would write, from the core (R-3.1.83), shown in the option.
  const [added, setAdded] = useState<{ readonly name: string; readonly handle: string } | null>(null);
  const addName = adding?.name ?? null;
  useEffect(() => {
    if (addName === null) return;
    let current = true;
    core.defaultPersonHandle(vault, addName).then(
      (handle) => {
        if (current) setAdded({ name: addName, handle });
      },
      () => {
        // The option shows "…" for the handle; adding still asks the core for it.
      },
    );
    return () => {
      current = false;
    };
  }, [core, vault, addName]);
  const addHandle = added !== null && added.name === addName ? added.handle : null;
  const selected = Math.min(active, Math.max(options.length - 1, 0));
  const current = options[selected];
  const expanded = open && options.length > 0;
  const optionId = (i: number) => `${listId}-${String(i)}`;

  const close = () => {
    setOpen(false);
    setActive(0);
  };
  const choose = (option: AssigneeOption | undefined) => {
    if (option === undefined) return;
    setText("");
    close();
    setFailed(null);
    if (option.kind === "person") onAssign(option.person.handle);
    else if (option.kind === "assign") onAssign(option.handle);
    else
      core.addPerson(vault, option.name).then(
        (handle) => {
          bump();
          onAssign(handle);
        },
        (raw: unknown) => {
          setFailed(toCoreError(raw));
        },
      );
  };

  return (
    <div className="assignee-picker">
      <input
        id={id}
        type="text"
        role="combobox"
        className="assignee-picker__input"
        autoComplete="off"
        spellCheck={false}
        placeholder={placeholder}
        aria-expanded={expanded}
        aria-autocomplete="list"
        aria-controls={listId}
        aria-activedescendant={expanded && current !== undefined ? optionId(selected) : undefined}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          setActive(0);
          setOpen(true);
          setFailed(null);
        }}
        onClick={() => {
          setOpen(true);
        }}
        onBlur={close}
        onKeyDown={(event) => {
          // The list's and the panel's keys (j, k, Enter, Escape…) stay out of the field.
          event.stopPropagation();
          if (!open && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
            event.preventDefault();
            setOpen(true);
            return;
          }
          const next = arrowStep(event.key, selected, options.length);
          if (next !== null) {
            event.preventDefault();
            setActive(next);
          } else if (event.key === "Enter") {
            event.preventDefault();
            if (expanded) choose(current);
          } else if (event.key === "Escape") {
            event.preventDefault();
            if (expanded) close();
            else setText("");
          }
        }}
      />
      <ul id={listId} role="listbox" aria-label={t("people.list")} className="assignee-picker__list" hidden={!expanded}>
        {expanded &&
          options.map((option, i) => {
            const label = optionText(t, option, addHandle);
            const person = option.kind === "person" ? option.person : null;
            return (
              <li
                key={option.kind === "person" ? option.person.handle : `${option.kind}:${option.kind === "add" ? option.name : option.handle}`}
                id={optionId(i)}
                role="option"
                aria-selected={i === selected}
                className={`assignee-picker__option${option.kind === "person" ? "" : " assignee-picker__option--new"}`}
                onMouseDown={(event) => {
                  // The field keeps focus; the click assigns.
                  event.preventDefault();
                  choose(option);
                }}
              >
                {person?.kind === "agent" && <AgentMark name={person.name ?? person.handle} color={person.color} decorative />}
                <span className="assignee-picker__name">{label}</span>
                {person !== null && !labelHasHandle(person) && (
                  <span className="assignee-picker__handle" aria-hidden="true">
                    {at(person.handle)}
                  </span>
                )}
              </li>
            );
          })}
      </ul>
      {open && options.length === 0 && text.trim() !== "" && <p className="detail__empty">{t("people.noMatch", { text: text.trim() })}</p>}
      {failed !== null && <CoreErrorMessage error={failed} />}
    </div>
  );
}
