// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's title edited in place (R-3.6.14): Enter saves, Escape or focus leaving cancels. The
// title alone: the description is read and edited in the opened task (R-3.6.167; decision
// 2026-12-12-a-task-s-description-is-added-on-request-and-edited-in-the-o), so nothing typed
// under the title can be lost by clicking elsewhere.
import { useId, useState } from "react";
import type { TaskRow } from "../../core/types";
import { useT } from "../../i18n/useT";
import { TitleInput } from "./TitleInput";

export function InlineTaskEdit({
  row,
  onSave,
  onCancel,
}: {
  readonly row: TaskRow;
  readonly onSave: (title: string) => void;
  readonly onCancel: () => void;
}) {
  const t = useT();
  const missingId = useId();
  // A task needs a title (decision 2026-12-11-a-task-needs-a-title-saving-with-only-a-description-marks-th):
  // saving it emptied marks it instead, until something is typed.
  const [missing, setMissing] = useState(false);
  return (
    <div
      className="task__edit-group"
      onInput={(event) => {
        const field = event.target;
        if (missing && field instanceof HTMLInputElement && field.classList.contains("task__edit") && field.value.trim() !== "") setMissing(false);
      }}
    >
      <TitleInput
        row={row}
        invalid={missing ? missingId : undefined}
        onEnter={(title) => {
          if (title.trim() === "") {
            setMissing(true);
            return;
          }
          onSave(title);
        }}
        onEscape={onCancel}
        onBlur={onCancel}
      />
      {missing && (
        <p id={missingId} className="dialog__note dialog__note--error" role="alert">
          {t("addTask.titleNeeded")}
        </p>
      )}
    </div>
  );
}
