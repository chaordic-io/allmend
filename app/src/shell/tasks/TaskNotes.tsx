// SPDX-License-Identifier: AGPL-3.0-or-later
// A task's notes (R-3.6.159, R-3.6.160; docs/proposals/task-comments-and-notes.md step 3): "Link a
// note…" picks a note and adds it to the task's `Context:` list (R-3.1.72), and "New note for this
// task" makes one titled after the task and links it the same way. The core writes both: the
// link's text comes from `linkFor`, the list from `set_context`, the new note from
// `new_note_for_task`; the UI never writes markdown.
import { useCallback, useId, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useCore } from "../../core/CoreProvider";
import type { NotePath, SearchHit, TaskRow, VaultId } from "../../core/types";
import { useT } from "../../i18n/useT";
import { arrowStep } from "../commands";
import { useReportError } from "../CoreErrorMessage";
import { Dialog } from "../Dialog";
import { useLoad } from "../useLoad";
import { SuggestionOption } from "./SuggestionOption";
import { refOf, useTaskActions, useUndoToast } from "./useTaskActions";

/** How many notes the picker lists at once, as the link suggestions do. */
export const NOTE_PICKS = 8;

/** Links a note into a task's `Context:` list, and makes a new note for a task. */
export function useTaskNotes(): {
  /** Adds `[[note]]` (as the core writes a link from the task's note) to the list; whether it was written. */
  readonly linkNote: (row: TaskRow, note: { readonly path: NotePath; readonly title: string }) => Promise<boolean>;
  /** Makes the task's note and links it (one change, with Undo); the note's path, or null when it failed. */
  readonly newNote: (row: TaskRow) => Promise<NotePath | null>;
} {
  const t = useT();
  const core = useCore();
  const { apply } = useTaskActions();
  const undoToast = useUndoToast();
  const report = useReportError();
  const linkNote = useCallback(
    async (row: TaskRow, note: { readonly path: NotePath; readonly title: string }) => {
      let link: string;
      try {
        link = await core.linkFor(row.vault, row.path, { kind: "note", path: note.path }, null, false);
      } catch (raw: unknown) {
        report(raw);
        return false;
      }
      const result = await apply(row, [{ kind: "set_context", task: refOf(row), add: [link], remove: [] }]);
      if (result === null) return false;
      undoToast(row.vault, result, t("taskNotes.linked", { note: note.title }));
      return true;
    },
    [core, apply, undoToast, report, t],
  );
  const newNote = useCallback(
    async (row: TaskRow) => {
      const result = await apply(row, [{ kind: "new_note_for_task", task: refOf(row) }]);
      return result?.created ?? null;
    },
    [apply],
  );
  return { linkNote, newNote };
}

/**
 * "Link a note…" (R-3.6.159), and the Attach menu's "Note…" (R-3.6.39): a pick links the note to
 * the task and closes the dialog.
 */
export function LinkNoteDialog({ row, onClose }: { readonly row: TaskRow; readonly onClose: () => void }) {
  const t = useT();
  const { linkNote } = useTaskNotes();
  return (
    <NotePickerDialog
      vault={row.vault}
      title={t("taskNotes.linkTitle", { title: row.title })}
      onPick={(note) => linkNote(row, note)}
      onClose={onClose}
    />
  );
}

/**
 * A dialog with one search field over the vault `vault`'s notes (by title, as `[[` suggests them;
 * with nothing typed, its first notes in path order), arrows and Enter or a click to pick, Escape
 * to close. A pick goes to `onPick`; the dialog closes when it says it was taken, and otherwise
 * keeps the field to try another.
 */
export function NotePickerDialog({
  vault,
  title,
  onPick,
  onClose,
}: {
  readonly vault: VaultId;
  readonly title: string;
  readonly onPick: (note: { readonly path: NotePath; readonly title: string }) => Promise<boolean>;
  readonly onClose: () => void;
}) {
  const t = useT();
  const intl = useIntl();
  const core = useCore();
  const titleId = useId();
  const inputId = useId();
  const listId = useId();
  const [text, setText] = useState("");
  const [active, setActive] = useState(0);
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const query = text.trim();
  // Links resolve in the task's vault only (R-3.2.22), so only its notes are offered.
  const hits = useLoad<readonly SearchHit[]>(
    () =>
      query === ""
        ? core.listNotes({ kind: "vault", vault }, NOTE_PICKS).then((notes) => notes.map((n) => ({ kind: "notes", vault: n.vault, path: n.path, label: n.title, insert: "" })))
        : core.suggest({ kind: "vault", vault }, query, ["notes"]).then((list) => list.slice(0, NOTE_PICKS)),
    [core, vault, query, intl.locale],
  );
  const shown = hits.status === "ready" ? hits.value : [];
  const selected = Math.min(active, Math.max(shown.length - 1, 0));
  const optionId = (i: number) => `${listId}-${String(i)}`;
  const pick = (hit: SearchHit | undefined) => {
    if (hit === undefined || busy) return;
    setBusy(true);
    void onPick({ path: hit.path, title: hit.label }).then((done) => {
      setBusy(false);
      if (done) onClose();
      else input.current?.focus();
    });
  };
  return (
    <Dialog labelledBy={titleId} onClose={onClose} className="dialog--link-note" initialFocus=".outcome__input">
      <h2 id={titleId} className="dialog__title">
        {title}
      </h2>
      <label htmlFor={inputId} className="outcome__label">
        {t("taskNotes.search")}
      </label>
      <input
        id={inputId}
        ref={input}
        type="text"
        className="outcome__input"
        autoComplete="off"
        role="combobox"
        aria-expanded={shown.length > 0}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={shown.length > 0 ? optionId(selected) : undefined}
        value={text}
        // Read-only, not disabled, while the link is written: a disabled field loses the focus,
        // and a failed link leaves it in the field to try another (R-3.6.159).
        readOnly={busy}
        aria-disabled={busy}
        onChange={(event) => {
          setText(event.target.value);
          setActive(0);
        }}
        onKeyDown={(event) => {
          const next = arrowStep(event.key, selected, shown.length);
          if (next !== null) {
            event.preventDefault();
            setActive(next);
          } else if (event.key === "Enter") {
            event.preventDefault();
            pick(shown[selected]);
          }
        }}
      />
      <ul id={listId} role="listbox" aria-label={t("taskNotes.suggestions")} className="outcome__list" hidden={shown.length === 0}>
        {shown.map((hit, i) => (
          <SuggestionOption key={`${hit.vault}:${hit.path}`} hit={hit} id={optionId(i)} selected={i === selected} onPick={pick} />
        ))}
      </ul>
      {hits.status === "ready" && shown.length === 0 && <p className="dialog__note">{t("taskNotes.none")}</p>}
      <div className="dialog__actions">
        <button type="button" className="button" onClick={onClose}>
          {t("give.cancel")}
        </button>
      </div>
    </Dialog>
  );
}
