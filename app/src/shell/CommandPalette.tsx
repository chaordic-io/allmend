import { useId, useState } from "react";
import { useIntl } from "react-intl";
import { useT } from "../i18n/useT";
import { filterCommands, type Command } from "./commands";
import { Dialog } from "./Dialog";

export function CommandPalette({ commands, onClose }: { readonly commands: readonly Command[]; readonly onClose: () => void }) {
  const t = useT();
  const intl = useIntl();
  const titleId = useId();
  const listId = useId();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const shown = filterCommands(commands, query, intl.locale);
  const selected = Math.min(active, Math.max(shown.length - 1, 0));

  const run = (command: Command | undefined) => {
    if (command === undefined) return;
    onClose();
    command.run();
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActive((selected + step + shown.length) % Math.max(shown.length, 1));
    } else if (event.key === "Enter") {
      event.preventDefault();
      run(shown[selected]);
    }
  };

  const groups = (["navigate", "actions"] as const)
    .map((group) => ({ group, items: shown.filter((command) => command.group === group) }))
    .filter(({ items }) => items.length > 0);

  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="palette">
      <h2 id={titleId} className="visually-hidden">
        {t("palette.title")}
      </h2>
      <input
        className="palette__input"
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-controls={listId}
        aria-activedescendant={shown[selected] === undefined ? undefined : `${listId}-${shown[selected].id}`}
        aria-label={t("palette.title")}
        placeholder={t("palette.placeholder")}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setActive(0);
        }}
        onKeyDown={onKeyDown}
      />
      <div id={listId} role="listbox" aria-label={t("palette.title")} className="palette__list">
        {shown.length === 0 && <p className="palette__empty">{t("palette.empty")}</p>}
        {groups.map(({ group, items }) => (
          <div key={group} role="group" aria-label={t(group === "navigate" ? "palette.group.navigate" : "palette.group.actions")}>
            <p className="palette__group" aria-hidden="true">
              {t(group === "navigate" ? "palette.group.navigate" : "palette.group.actions")}
            </p>
            {items.map((command) => (
              <div
                key={command.id}
                id={`${listId}-${command.id}`}
                role="option"
                aria-selected={command === shown[selected]}
                className="palette__option"
                onMouseDown={(event) => {
                  event.preventDefault();
                  run(command);
                }}
              >
                {command.label}
                {command.shortcut !== undefined && (
                  <kbd className="kbd kbd--quiet palette__shortcut" aria-hidden="true">
                    {command.shortcut}
                  </kbd>
                )}
              </div>
            ))}
          </div>
        ))}
      </div>
    </Dialog>
  );
}
