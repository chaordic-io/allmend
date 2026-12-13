// SPDX-License-Identifier: AGPL-3.0-or-later
// What the box adding a task (R-3.6.167) and the box editing one in place (R-3.6.14; decision
// 2026-12-13-editing-a-task-in-a-list-opens-the-same-box-as-adding-one-fi) share under the title:
// the chips of what is picked with "Attach", "Description" while the box is not shown, and
// "Attach" (R-3.6.39) with its note picker; and the ops that put picked notes on a task.
import { useState } from "react";
import type { CoreApi } from "../../core/api";
import type { Op, TaskRef, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { AttachMenu, PendingChips } from "./TaskFileControls";
import type { Picked } from "./taskFiles";
import { NotePickerDialog } from "./TaskNotes";

/**
 * The ops that attach the picked notes and the new note to `task` (R-3.6.39): the notes' links into
 * its `Context:` list (one `set_context`), then `new_note_for_task`. Files are attached apart
 * (`attachToTask`), after these are written.
 */
export async function pickedNoteOps(core: CoreApi, vault: VaultId, task: TaskRef, picked: Picked): Promise<Op[]> {
  const links = await Promise.all(picked.notes.map((n) => core.linkFor(vault, task.path, { kind: "note", path: n.path }, null, false)));
  return [...(links.length === 0 ? [] : [{ kind: "set_context" as const, task, add: links, remove: [] }]), ...(picked.newNote ? [{ kind: "new_note_for_task" as const, task }] : [])];
}

/** The chips, "Description" (offered when `onDescribe` is given) and "Attach" with its note picker. */
export function TaskBoxExtras({
  vault,
  picked,
  onPicked,
  onDescribe,
}: {
  readonly vault: VaultId | null;
  readonly picked: Picked;
  readonly onPicked: (picked: Picked) => void;
  /** Shows the description box; absent while it is shown, or while it can't be offered. */
  readonly onDescribe?: (() => void) | undefined;
}) {
  const t = useT();
  const [pickingNote, setPickingNote] = useState(false);
  return (
    <>
      <PendingChips
        files={picked.files}
        notes={picked.notes}
        newNote={picked.newNote}
        onRemoveFile={(file) => {
          onPicked({ ...picked, files: picked.files.filter((f) => f !== file) });
        }}
        onRemoveNote={(note) => {
          onPicked({ ...picked, notes: picked.notes.filter((n) => n.path !== note.path) });
        }}
        onRemoveNewNote={() => {
          onPicked({ ...picked, newNote: false });
        }}
      />
      <div className="add-task__extras">
        {onDescribe !== undefined && (
          <button type="button" className="add-task__extra" onClick={onDescribe}>
            {t("detail.description")}
          </button>
        )}
        <AttachMenu
          className="add-task__extra"
          disabled={vault === null}
          onFiles={(files) => {
            onPicked({ ...picked, files: [...picked.files, ...files] });
          }}
          onNote={() => {
            setPickingNote(true);
          }}
          onNewNote={() => {
            onPicked({ ...picked, newNote: true });
          }}
        />
      </div>
      {pickingNote && vault !== null && (
        <NotePickerDialog
          vault={vault}
          title={t("attach.noteDialog")}
          onPick={(note) => {
            if (!picked.notes.some((n) => n.path === note.path)) onPicked({ ...picked, notes: [...picked.notes, note] });
            return Promise.resolve(true);
          }}
          onClose={() => {
            setPickingNote(false);
          }}
        />
      )}
    </>
  );
}
