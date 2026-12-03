// SPDX-License-Identifier: AGPL-3.0-or-later
import { useId } from "react";
import type { StatusChoice } from "../../core/types";
import type { MessageKey } from "../../i18n/messages";
import { useT } from "../../i18n/useT";

/** Each status choice's label, in the toggle's order (also a printed list's header, R-3.6.52). */
export const STATUS_LABELS = { open: "tasks.status.open", done: "tasks.status.done", all: "tasks.status.all" } as const satisfies Record<StatusChoice, MessageKey>;

const CHOICES: readonly (readonly [StatusChoice, MessageKey])[] = (["open", "done", "all"] as const).map((choice) => [choice, STATUS_LABELS[choice]] as const);

/**
 * R-3.6.45: "To do · Done · All" above a task list, a radio group of native radio inputs (as the
 * theme setting is), so the browser gives the arrow keys and focus of a segmented control.
 */
export function StatusToggle({ value, onChange }: { readonly value: StatusChoice; readonly onChange: (status: StatusChoice) => void }) {
  const t = useT();
  // One group per list: several lists (query blocks) can be on one page.
  const name = useId();
  return (
    <div className="segmented segmented--bare" role="radiogroup" aria-label={t("tasks.status.label")}>
      {CHOICES.map(([choice, key]) => (
        <label key={choice} className="segmented__option">
          <input
            type="radio"
            name={name}
            value={choice}
            checked={value === choice}
            onChange={() => {
              onChange(choice);
            }}
          />
          <span>{t(key)}</span>
        </label>
      ))}
    </div>
  );
}
