// SPDX-License-Identifier: AGPL-3.0-or-later
import { useState } from "react";
import { useCore } from "../../core/CoreProvider";
import type { CaptureDefaults, CaptureProject, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { createdProjectName, unknownProject } from "../CaptureField";
import { answerFields, CreateProjectDialog, type ProjectAnswer } from "../notes/ProjectFolder";
import { GLYPHS } from "../format";
import { useToast } from "../Toast";
import { CaptureRowForm, useCaptureRow } from "./CaptureRowForm";

/**
 * 06 "Add task": an inline capture field in a task list. It reads the text as quick capture does
 * (chips, `>`/`@`/`#` pickers) and saves it with the list's defaults (a typed date, priority or
 * `#Name` wins over them). Enter saves and keeps the row open for the next task; Escape closes it.
 * A project that doesn't exist asks "Create project “Name”?" first (R-3.7.15): Create project makes it
 * (Top level selected) and files the task there; Don't add a project saves the task without it,
 * in the list's own project when the list has one (product owner, 2026-12-26).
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
  /** The project that doesn't exist the save asks about (R-3.7.15). */
  const [asking, setAsking] = useState<CaptureProject | null>(null);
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

  /** Saves; `answer` is the project question's, null before it was asked. */
  const save = async (answer: { readonly to: ProjectAnswer; readonly asked: string } | null) => {
    setAsking(null);
    if (vault === null || !row.ready) return;
    if (answer === null) {
      const unknown = unknownProject(row.state);
      if (unknown !== null) {
        setAsking(unknown);
        return;
      }
    }
    await row.send(answer === null ? {} : answerFields(answer.to, answer.asked), async (result) => {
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
        <CreateProjectDialog
          vault={vault.id}
          name={asking.name}
          onAnswer={(to) => void save({ to, asked: asking.name })}
          onCancel={() => {
            setAsking(null);
          }}
        />
      )}
    </>
  );
}
