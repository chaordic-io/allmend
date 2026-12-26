// SPDX-License-Identifier: AGPL-3.0-or-later
import { useEffect, useRef, useState } from "react";
import type { CaptureDefaults, CaptureProject, TaskRef, VaultSummary } from "../../core/types";
import { useT } from "../../i18n/useT";
import { unknownProject } from "../CaptureField";
import { answerFields, CreateProjectDialog } from "../notes/ProjectFolder";
import { CaptureRowForm, useCaptureRow } from "./CaptureRowForm";
import { anyPicked } from "./taskFiles";

/** A list's defaults for a subtask (R-3.6.158): all but the project, since it goes under its parent. */
export function subtaskDefaults(defaults: CaptureDefaults | null | undefined): CaptureDefaults | null {
  if (defaults === null || defaults === undefined) return null;
  const rest: CaptureDefaults = Object.fromEntries(Object.entries(defaults).filter(([key]) => key !== "project"));
  return Object.keys(rest).length === 0 ? null : rest;
}

/**
 * "Add subtask" (R-3.6.158): an inline capture field under a task in a list, indented as its
 * subtasks are. It reads the text as an "Add task" row does (dates, priority, recurrence,
 * assignees), but `>Name` and `#Name` stay text: the task goes under `parent`, as its last
 * subtask. Enter saves and keeps the field open and empty for the next one; Escape, or Enter on an
 * empty field, closes it (`onClose`, which gives the parent's row the focus back). A typed
 * `@project(key)` naming no project asks "Create project “key”?" first, as every route does (R-3.7.15).
 */
export function AddSubtaskRow({
  vault,
  parent,
  parentTitle,
  defaults,
  onAdded,
  closed,
  onTyped,
  onClose,
}: {
  /** The parent's vault, which the subtask is written to. */
  readonly vault: VaultSummary | null;
  readonly parent: TaskRef;
  readonly parentTitle: string;
  /** What the list gives a new task there, its project left out ({@link subtaskDefaults}). */
  readonly defaults: CaptureDefaults | null;
  /** A subtask was saved (the list shows the parent's subtasks, should they be folded away). */
  readonly onAdded?: () => void;
  /**
   * While text was typed here, the task was seen completed or cancelled ("closed"), or left the
   * list ("gone": rescheduled out of the view, folded away, completed elsewhere): nothing is
   * added, the text stays, and the note says which, never claiming a task closed that only left.
   */
  readonly closed?: "closed" | "gone" | undefined;
  /** Whether the field holds typed text (the list closes an empty field whose task closed). */
  readonly onTyped?: (typed: boolean) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const row = useCaptureRow(vault, defaults, { placement: false });
  /** The typed `@project(key)` naming no project the save asks about (R-3.7.15). */
  const [asking, setAsking] = useState<CaptureProject | null>(null);
  // Text in the description box, and anything picked with Attach, count as typed too (R-3.6.158, R-3.6.167,
  // R-3.6.39): Enter on an empty title, or the parent closing, never drops them.
  const typed = row.state.text.trim() !== "" || row.description.trim() !== "" || anyPicked(row.picked);
  const told = useRef<boolean | null>(null);
  useEffect(() => {
    if (told.current === typed) return;
    told.current = typed;
    onTyped?.(typed);
  }, [typed, onTyped]);
  return (
    <>
      <CaptureRowForm
        row={row}
        className="add-subtask"
        label={t("addSubtask.label", { title: parentTitle })}
        note={closed === undefined ? undefined : t(closed === "closed" ? "addSubtask.closed" : "addSubtask.gone", { title: parentTitle })}
        onSubmit={() => {
          // A closed task takes no subtask; the text stays in the field (R-3.6.158).
          if (closed !== undefined) return;
          const unknown = unknownProject(row.state, true);
          if (unknown !== null) setAsking(unknown);
          else void row.send({ parent }, onAdded);
        }}
        onCancel={onClose}
        onFieldKey={(event) => {
          // Escape, or Enter with nothing typed (the form, its Add button disabled, would not be
          // sent), closes it.
          const empty = event.key === "Enter" && !event.nativeEvent.isComposing && !typed;
          if (event.key === "Escape" || empty) {
            event.preventDefault();
            onClose();
          }
        }}
      />
      {asking !== null && vault !== null && (
        <CreateProjectDialog
          vault={vault.id}
          name={asking.name}
          onAnswer={(to) => {
            setAsking(null);
            void row.send({ parent, ...answerFields(to, asking.name) }, onAdded);
          }}
          onCancel={() => {
            setAsking(null);
          }}
        />
      )}
    </>
  );
}
