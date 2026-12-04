// SPDX-License-Identifier: AGPL-3.0-or-later
import { useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { CaptureDefaults, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { createdProjectName, newProjectName } from "../CaptureField";
import { ProjectFolderDialog } from "../notes/ProjectFolder";
import { GLYPHS } from "../format";
import { useToast } from "../Toast";
import { CaptureRowForm, useCaptureRow } from "./CaptureRowForm";

/**
 * 06 "Add task": an inline capture field in a task list. It reads the text as quick capture does
 * (chips, `>`/`@`/`#` pickers) and saves it with the list's defaults (a typed date, priority or
 * `#Name` wins over them). Enter saves and keeps the row open for the next task; Escape closes it.
 * A new `#Name` project asks for its folder first, the vault's root selected (R-3.7.15).
 */
export function AddTaskRow({
  vault,
  defaults,
  group,
  open: startOpen = false,
  onClose,
}: {
  /** The vault the task is written to. */
  readonly vault: VaultSummary | null;
  readonly defaults: CaptureDefaults | null;
  /** The heading the row is under (Upcoming's day, By project's project), for its label. */
  readonly group?: string;
  /** Opened already (a heading's "+" was clicked). */
  readonly open?: boolean;
  readonly onClose?: () => void;
}) {
  const t = useT();
  const core = useCore();
  const toast = useToast();
  const [open, setOpen] = useState(startOpen);
  /** The new project the save asks a folder for (R-3.7.15). */
  const [asking, setAsking] = useState<string | null>(null);
  const row = useCaptureRow(vault, defaults);
  const close = () => {
    setOpen(false);
    row.reset();
    onClose?.();
  };

  if (!open)
    return (
      <button
        type="button"
        className="add-task__open"
        disabled={vault === null}
        onClick={() => {
          setOpen(true);
        }}
      >
        <span aria-hidden="true">{GLYPHS.add}</span> {group === undefined ? t("addTask.open") : t("addTask.openIn", { group })}
      </button>
    );

  const save = async (folder: string | null) => {
    setAsking(null);
    if (vault === null || !row.ready) return;
    if (folder === null) {
      const made = newProjectName(row.state);
      if (made !== null) {
        setAsking(made);
        return;
      }
    }
    await row.send(folder === null || folder === "" ? {} : { project_folder: folder }, async (result) => {
      const made = result.created_project;
      if (made !== null) toast({ text: t("addTask.projectCreated", { name: await createdProjectName(core, vault.id, made) }) });
    });
  };

  return (
    <>
      <CaptureRowForm
        row={row}
        label={group === undefined ? t("addTask.label") : t("addTask.openIn", { group })}
        onSubmit={() => void save(null)}
        onCancel={close}
        onFieldKey={(event) => {
          if (event.key === "Escape") {
            event.preventDefault();
            close();
          }
        }}
      />
      {/* Outside the row's form: the question is a form of its own. */}
      {asking !== null && vault !== null && (
        <ProjectFolderDialog
          vault={vault.id}
          name={asking}
          onPick={(folder) => void save(folder)}
          onCancel={() => {
            setAsking(null);
          }}
        />
      )}
    </>
  );
}
