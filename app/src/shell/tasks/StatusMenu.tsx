// SPDX-License-Identifier: AGPL-3.0-or-later
// The status menu (R-3.6.57): one menu for `s` on a selected task, a row's status action, the
// detail panel's status and the status button beside quick capture's and the "Add task" rows'
// field. Its choices come from ./statusPicks.ts; the menu is the app's one popup menu (./RowMenu).
import type { ReactNode } from "react";
import type { TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { useAppState } from "../AppState";
import { RowMenu } from "./RowMenu";
import { currentPick, pickKey, samePick, statusPicks, type StatusPick } from "./statusPicks";

/** The default statuses, while a vault is not known (R-3.1.65): a config without the key has them. */
const DEFAULT_STATUSES: readonly string[] = ["In progress", "Blocked", "Waiting"];

/** The statuses of vault `id` in its config's order (R-3.1.65); the defaults when it is not open. */
export function useVaultStatuses(id: string | undefined): readonly string[] {
  const { vault, vaults } = useAppState();
  const found = id === undefined ? vault : (vaults?.find((v) => v.id === id) ?? null);
  return found?.statuses ?? DEFAULT_STATUSES;
}

/** A choice's words: a status as the vault spells it, or "Cancelled". */
export function useStatusLabel(): (pick: StatusPick) => string {
  const t = useT();
  return (pick) => (pick.kind === "status" ? pick.name : t("status.cancelled"));
}

/** What both status menus take for their button and its menu. */
interface MenuButton {
  readonly onPick: (pick: StatusPick) => void;
  readonly children: ReactNode;
  readonly open?: boolean;
  readonly onOpenChange?: (open: boolean) => void;
  readonly tabbable?: boolean;
  readonly buttonClassName?: string;
  readonly className?: string;
  readonly title?: string;
}

/** The menu behind a button: the choices for `statuses`, `current` checked (none when null); Cancelled only when `cancel`. */
export function StatusMenu({
  label,
  statuses,
  current,
  cancel,
  onPick,
  children,
  open,
  onOpenChange,
  tabbable = false,
  buttonClassName,
  className,
  title,
}: {
  readonly label: string;
  readonly statuses: readonly string[];
  readonly current: StatusPick | null;
  /** Cancelled is offered (a task's menu; not capture's button). */
  readonly cancel: boolean;
} & MenuButton) {
  const word = useStatusLabel();
  const items = statusPicks(statuses, current, cancel).map((pick) => ({
    key: pickKey(pick),
    label: word(pick),
    checked: samePick(pick, current),
    onSelect: () => {
      onPick(pick);
    },
  }));
  return (
    <RowMenu
      label={label}
      items={items}
      tabbable={tabbable}
      {...(open === undefined ? {} : { open })}
      {...(onOpenChange === undefined ? {} : { onOpenChange })}
      {...(buttonClassName === undefined ? {} : { buttonClassName })}
      {...(className === undefined ? {} : { className })}
      {...(title === undefined ? {} : { title })}
    >
      {children}
    </RowMenu>
  );
}

/** A task's status menu, for its row's action and the detail panel: the task's vault's statuses. */
export function TaskStatusMenu({
  row,
  onPick,
  children,
  label,
  ...rest
}: {
  readonly row: TaskRow;
  /** The button's name; "Status of “<title>”" when not given (the row's action). */
  readonly label?: string;
} & MenuButton) {
  const t = useT();
  const statuses = useVaultStatuses(row.vault);
  return (
    <StatusMenu label={label ?? t("status.menu", { title: row.title })} statuses={statuses} current={currentPick(row)} cancel onPick={onPick} {...rest}>
      {children}
    </StatusMenu>
  );
}

/**
 * The status button beside quick capture's field and every "Add task" row's (R-3.6.57): the vault's
 * statuses only, `value` (a status name, or null for none) chosen; it reads "Status" with none, and
 * choosing the chosen status again clears it
 * (docs/decisions/2026-11-28-the-status-menu-offers-only-the-in-between-statuses-and-canc.md).
 */
export function CaptureStatusButton({
  vault,
  value,
  onChange,
  label,
}: {
  readonly vault: string | undefined;
  readonly value: string | null;
  readonly onChange: (status: string | null) => void;
  /** The button's name; the new task's ("Status of the new task: …") when absent. */
  readonly label?: string | undefined;
}) {
  const t = useT();
  const statuses = useVaultStatuses(vault);
  const current: StatusPick | null = value === null ? null : { kind: "status", name: value };
  // A vault with `statuses = []` (R-3.1.65) has nothing to choose: no button, not an empty menu.
  if (statuses.length === 0 && value === null) return null;
  return (
    <StatusMenu
      label={label ?? (value === null ? t("capture.statusNone") : t("capture.status", { status: value }))}
      statuses={statuses}
      current={current}
      cancel={false}
      tabbable
      className="capture__status"
      buttonClassName="button"
      onPick={(pick) => {
        onChange(pick.kind === "status" && !samePick(pick, current) ? pick.name : null);
      }}
    >
      {value ?? t("status.menuShort")}
    </StatusMenu>
  );
}

/** R-3.6.13, R-3.6.57: the chip of an open task with a status ("Blocked"), "Status: Blocked" for screen readers. */
export function StatusChip({ row }: { readonly row: TaskRow }) {
  const t = useT();
  if (row.status !== "open" || row.status_name === null) return null;
  return (
    <span className="chip chip--status">
      <span aria-hidden="true">{row.status_name}</span>
      <span className="visually-hidden">{t("task.status", { status: row.status_name })}</span>
    </span>
  );
}
